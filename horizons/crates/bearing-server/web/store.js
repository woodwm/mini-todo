// The page's copy of the planner, and the only module that talks to the server.
//
// Views read `state()` and call `edit()`. They never see revisions, request IDs
// or connection problems.
import { empty, merge } from "./model.js";

let copy = empty();
let loaded = false;
let now = 0;
let status = "loading"; // "loading", "ready", "offline", "failed" or "signed-out"
let latest = 0;
const listeners = new Set();

export const state = () => copy;
export const isLoaded = () => loaded;
export const connection = () => status;
/** Called after every change to the state or the connection. Returns a way to stop. */
export function subscribe(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
const publish = () => listeners.forEach((listener) => listener());

class Failure extends Error {
  constructor(status, code) {
    super(code || String(status));
    this.status = status;
    this.code = code;
  }
}

const offset = () => -new Date().getTimezoneOffset();

async function call(path, body) {
  const options = { credentials: "same-origin", signal: AbortSignal.timeout(20_000) };
  if (body) {
    options.method = "POST";
    options.headers = { "Content-Type": "application/json" };
    options.body = JSON.stringify(body);
  }
  let response;
  try {
    response = await fetch(path, options);
  } catch {
    throw new Failure(0);
  }
  if (!response.ok) {
    const detail = await response.json().catch(() => ({}));
    throw new Failure(response.status, detail.code);
  }
  if (response.status === 204) return null;
  // A reply cut off halfway leaves the outcome as unknown as no reply.
  return response.json().catch(() => { throw new Failure(0); });
}

function troubled(error) {
  if (error.status === 401) {
    copy = empty();
    loaded = false;
    status = "signed-out";
  } else {
    status = error.status ? "failed" : "offline";
  }
  publish();
}

/** Fetch what changed since the last answer. */
export async function refresh() {
  const request = ++latest;
  try {
    let next = null;
    for (const whole of [!loaded, true]) {
      const query = new URLSearchParams({ offset: offset() });
      if (!whole) {
        query.set("generation", copy.generation);
        query.set("counter", copy.counter);
      }
      const answer = await call(`/api/planner?${query}`);
      // A slow answer must not replace a newer one.
      if (request !== latest) return;
      now = answer.now;
      next = merge(copy, answer);
      if (next) break;
    }
    copy = next;
    loaded = true;
    status = "ready";
    publish();
  } catch (error) {
    if (request === latest) troubled(error);
  }
}

function target(id) {
  const task = copy.tasks.get(id);
  if (!task) throw new Failure(410, "task_not_found");
  return { id, expected_revision: task.revision };
}

/** Turn a view's change into an operation of the mutation API. */
function operation({ task, parent, project, ...fields }) {
  if (task !== undefined) fields.target = target(task);
  if (parent !== undefined) fields.parent = parent && target(parent);
  if (project !== undefined) {
    const board = project && copy.projects.find((board) => board.id === project.id);
    fields.project = project && { id: project.id, expected_revision: board?.revision ?? "0", column_id: project.column ?? null };
  }
  return fields;
}

const REFUSED = {
  revision_conflict: "This was just changed elsewhere. Look again, then retry.",
  undo_conflict: "This was changed elsewhere since, so it cannot be undone here.",
  profile_generation_changed: "The planner was reloaded. Try again.",
  task_not_found: "This task is gone.",
};

function explain(error) {
  if (error.status === 401) troubled(error);
  if (error.status === 0) return "No answer from the server. Check whether it was saved, then try again.";
  return REFUSED[error.code] ?? "That could not be saved. Try again.";
}

/**
 * Save one change. `change` is an operation of the mutation API with these
 * shorthands, so that views never handle revisions:
 *   task: ID of the task to change
 *   parent: ID or null
 *   project: { id, column } or null
 * Returns { ok, id, undo, problem }. `id` is the changed or created task,
 * `undo` can be passed to `undo()`, and `problem` is a sentence to show.
 */
export async function edit(change) {
  try {
    const random = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0"));
    const request = {
      api_version: 1,
      // The server's time, because a phone's clock can be wrong.
      request_id: `${now}-${random.join("")}`,
      generation: copy.generation,
      operations: [operation(change)],
    };
    const result = await call("/api/apply", { offset: offset(), request });
    await refresh();
    const undo = result.status === "applied" ? result.change_set.id : null;
    return { ok: true, id: result.change_set.operations[0].task_id, undo };
  } catch (error) {
    const problem = explain(error);
    if (status !== "signed-out") await refresh();
    return { ok: false, problem };
  }
}

/** Reverse the latest change. Returns { ok, problem }. */
export async function undo(change) {
  try {
    await call("/api/undo", { offset: offset(), change });
    await refresh();
    return { ok: true };
  } catch (error) {
    const problem = explain(error);
    if (status !== "signed-out") await refresh();
    return { ok: false, problem };
  }
}

/** Returns "" or a sentence to show. */
export async function signIn(key) {
  // The key would travel unprotected, and the browser would refuse the cookie.
  if (!window.isSecureContext) return "Open this page at an https:// address to sign in.";
  try {
    await call("/api/sign-in", { key });
  } catch (error) {
    return error.status === 401 ? "That key is not right." : "Cannot reach the server.";
  }
  await refresh();
  return "";
}

/** Returns "" or a sentence to show. Nothing of the planner stays in the browser. */
export async function signOut() {
  try {
    await call("/api/sign-out", {});
  } catch {
    return "Cannot reach the server, so you are still signed in.";
  }
  localStorage.clear();
  return "";
}
