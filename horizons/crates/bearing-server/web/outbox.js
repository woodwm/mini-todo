// The page's own planner: the server's last copy with the unsent edits on top.
// Views never wait for the server. Edits are stored first and sent in order
// when it answers, so the page works for as long as it takes without it.
//
// Why no edit is lost or made twice:
// - An edit leaves the storage only once a copy that includes it has arrived.
// - Its request is stored before it is sent and repeated unchanged until the
//   server answers. The server recognises a repeated request for 30 days.
// - After that, or after the server was restored, the edit is compared with a
//   new copy. The page chose the ID of a new task or board, so it can tell
//   whether it is there, and every other edit sets a value that can be compared.
// - Two tabs may send the same edit at once. They share the stored request.
//
// The environment is replaceable, for tests. See store.js for the real one.
//   openStorage()     see storage.js
//   request(path, body)  Resolves to { status, body }, or rejects without an answer.
//   clock()           milliseconds since 1970, by this device
//   day(ms), offset()  the local day, and minutes ahead of UTC
//   random(), digest(text)  32 hex characters, and SHA-256 as bytes
//   exclusive(work)   runs in one tab at a time if it can
//   announce(), listen(call)  tell the other tabs that the storage changed
//   later(work, ms)   setTimeout
import { draft, occurrenceId, overlay, prepare, Refused, refersTo, touches } from "./edits.js";
import { empty, merge } from "./model.js";
import { isHeld } from "./storage.js";
import { explain, report, UNKNOWN } from "./words.js";

/** While the last answer is this recent, an edit is sent without asking for news first. */
const RECENT = 30_000;
const RETRY = [2_000, 5_000, 15_000, 60_000];

class Failure extends Error {
  /** A status of 0 means no answer, so the outcome is unknown. */
  constructor(status, code) {
    super(code ?? String(status));
    this.status = status;
    this.code = code;
  }
  /** Whether the server looked at the edit and did not make it. Anything else may be a proxy. */
  get refused() {
    return this.status !== 401 && (this.code !== undefined || [400, 413, 415, 422].includes(this.status));
  }
}

const CREATES = ["create_task", "create_project"];
const isWaiting = (edit) => !edit.problem && !edit.cancelled;

export function createOutbox(environment) {
  let storage;
  let meta;
  let edits = [];
  let copy = null;
  let shown = empty();
  let status = "loading"; // "loading", "ready", "offline", "failed" or "signed-out"
  let contact = -Infinity; // When the server last answered, by this device's clock.
  let lastTime = 0;
  let failures = 0; // Rounds in a row without an answer.
  let seen = {}; // What the listeners were last told.
  const listeners = new Set();

  /** The server's time. A phone's clock can be wrong, but it cannot be before the last answer. */
  const now = () => Math.max(environment.clock() + meta.skew, meta.now * 1000);

  /** Tell the listeners, if there is anything new to see. Views compare `state()` to see if it changed. */
  function publish() {
    const today = environment.day(now());
    // The same edit only changes when a part of it is given up.
    const signs = edits.map(({ seq, change, cancelled, problem }) => [seq, Object.keys(change).length, cancelled, problem]);
    const next = { copy, today, edits: JSON.stringify(signs), status };
    const differs = (...fields) => fields.some((field) => seen[field] !== next[field]);
    const planner = differs("copy", "today", "edits");
    if (!planner && !differs("status")) return false;
    seen = next;
    if (planner) shown = copy ? overlay({ ...copy, today }, edits.filter(isWaiting)) : empty();
    listeners.forEach((listener) => listener());
    return true;
  }

  function become(next) {
    status = next;
    publish();
  }

  /** Change the storage and show the result. */
  async function save(work) {
    let written;
    ({ meta, edits } = await storage.update((stored) => {
      written = work(stored) ?? {};
      return written;
    }));
    if (written.copy !== undefined) copy = written.copy;
    // Another tab has a newer copy, which these edits may depend on.
    if (!isHeld(meta, copy)) await load();
    if (publish()) environment.announce();
  }

  /** Views may remember task objects, so keep those that another tab did not change. */
  function recognised(stored) {
    if (!stored || stored.generation !== copy?.generation) return stored;
    const tasks = new Map();
    for (const [id, task] of stored.tasks) {
      const known = copy.tasks.get(id);
      tasks.set(id, known?.revision === task.revision ? known : task);
    }
    return { ...stored, tasks };
  }

  /** Read what another tab stored. */
  async function load() {
    const stored = await storage.load(copy);
    ({ meta, edits } = stored);
    if (stored.copy !== undefined) copy = recognised(stored.copy);
    if (copy && status === "loading") status = "ready";
    if (meta.signedOut) status = "signed-out";
    publish();
  }

  let opening = null;
  const opened = () => (opening ??= (async () => {
    storage = await environment.openStorage();
    await load();
    environment.listen(async () => {
      const had = copy !== null;
      await load();
      // Signed out or in from another tab.
      if (had !== (copy !== null)) refresh();
    });
  })());

  // ---- Talking to the server ----

  async function call(path, body) {
    const answer = await environment.request(path, body).catch(() => { throw new Failure(0); });
    if (answer.status < 200 || answer.status > 299) {
      const code = answer.body?.code;
      throw new Failure(answer.status, typeof code === "string" ? code : undefined);
    }
    contact = environment.clock();
    return answer.body;
  }

  /** Get what changed since the last answer. Edits it is known to include are done. */
  async function fetchCopy() {
    const included = edits.filter((edit) => edit.sent && isWaiting(edit)).map((edit) => edit.seq);
    let answer;
    let next = null;
    for (const held of copy ? [copy, null] : [null]) {
      const query = new URLSearchParams({ offset: environment.offset() });
      if (held) {
        query.set("generation", held.generation);
        query.set("counter", held.counter);
      }
      answer = await call(`/api/planner?${query}`);
      // Something else answered, such as the sign-in page of a public network.
      if (typeof answer?.counter !== "string" || !Number.isInteger(answer.now)) throw new Failure(0);
      next = merge(held ?? empty(), answer);
      if (next) break;
    }
    if (!next) throw new Failure(0);
    const ahead = answer.now * 1000 - environment.clock();
    const skew = Math.abs(ahead) < 60_000 ? 0 : ahead;
    const held = { generation: next.generation, counter: next.counter };
    if (copy && !answer.changes && !included.length) {
      meta = (await storage.update((stored) => ({ meta: { ...stored.meta, now: answer.now, skew } }))).meta;
    } else {
      await save((stored) => {
        // Someone may have taken one back in the meantime.
        const remove = stored.edits.filter((edit) => included.includes(edit.seq) && !edit.cancelled).map((edit) => edit.seq);
        const newer = stored.meta.held?.generation === held.generation && BigInt(stored.meta.held.counter) > BigInt(held.counter);
        // Another tab was faster. Its copy includes these edits too.
        if (newer) return { remove };
        return { copy: next, remove, meta: { ...stored.meta, now: answer.now, skew, held, signedOut: false } };
      });
    }
    become("ready");
  }

  const find = (stored, { seq }) => stored.edits.find((edit) => edit.seq === seq);

  /** Change one stored edit, unless another tab is done with it. */
  const alter = (edit, fields, more = {}) => save((stored) => {
    const current = find(stored, edit);
    return current && { ...more, put: [{ ...current, ...fields }] };
  });
  const drop = (edit) => save(() => ({ remove: [edit.seq] }));
  /** A record of its own for something that will not be sent, so that the rest of the edit can go. */
  const notice = ({ seq, ...edit }, problem) => ({ ...edit, key: environment.random(), problem });
  /** Keep an edit that cannot be sent, until the person has seen it. */
  const setAside = (edit, problem) => save((stored) => {
    const current = find(stored, edit);
    if (!current) return {};
    // Nobody misses an edit that they took back.
    if (current.cancelled && problem !== "undo_conflict") return { remove: [edit.seq] };
    return { put: [{ ...current, problem, cancelled: false }] };
  });

  /** Store the request of an edit, before anything is sent. */
  async function address(edit) {
    let prepared;
    try {
      prepared = prepare(copy, edit);
    } catch (error) {
      if (!(error instanceof Refused)) throw error;
      return setAside(edit, error.code);
    }
    if (!prepared) return drop(edit);
    const { operations, contested, lost } = prepared;
    if (contested) {
      const times = await call(`/api/edited?${new URLSearchParams({ [edit.board ? "project" : "task"]: edit.id })}`);
      if (contested.some((field) => (times?.[field] ?? 0) > edit.at)) return yieldTo(edit);
    }
    const { at, day } = edit;
    const id = CREATES.includes(edit.change.op) ? edit.id : null;
    const request = {
      offset: environment.offset(),
      origin: { at, day, id },
      request: {
        api_version: 1,
        // The server's time, because the server refuses one that is ahead.
        request_id: `${meta.now}-${environment.random()}`,
        generation: copy.generation,
        operations,
      },
    };
    return save((stored) => {
      const current = find(stored, edit);
      if (!current || current.request || current.problem) return {};
      return { put: [{ ...current, request }], ...(lost && { add: notice(edit, `lost_${lost}`) }) };
    });
  }

  /** Someone changed the same field later, so theirs stays. Notes and tags in the same edit still go. */
  function yieldTo(edit) {
    const { title, ...change } = edit.change;
    const rest = ["notes", "add_tags", "remove_tags"].some((field) => change[field] !== undefined);
    if (edit.change.op !== "update_task" || !rest) return setAside(edit, "superseded");
    return alter(edit, { change }, { add: notice({ ...edit, change: { op: change.op, title } }, "superseded") });
  }

  /** Take one edit a step further. */
  async function advance(edit, attempts) {
    if (edit.sent) return edit.cancelled ? takeBack(edit) : fetchCopy();
    if (!edit.request) return edit.cancelled ? drop(edit) : address(edit);
    let result;
    try {
      result = await call("/api/apply", edit.request);
    } catch (error) {
      if (!(error instanceof Failure) || !error.refused) throw error;
      return answerRefusal(edit, error, attempts);
    }
    const done = result?.change_set?.operations ?? [];
    if (!done.length) throw new Failure(0);
    const undoable = done.some(({ changed }) => changed) && result.status !== "undone";
    const sent = { change: undoable ? result.change_set.id : null, offset: edit.request.offset };
    return save((stored) => {
      const current = find(stored, edit);
      if (!current) return {};
      const { key, id, board, next } = edit;
      // Undo is only possible for the latest edits.
      const kept = [...stored.meta.sent.filter((other) => other.key !== key), { ...sent, key, id, board, next }].slice(-20);
      return { put: [{ ...current, sent }], meta: { ...stored.meta, sent: kept } };
    });
  }

  async function answerRefusal(edit, error, attempts) {
    const tries = (attempts.get(edit.seq) ?? 0) + 1;
    attempts.set(edit.seq, tries);
    switch (error.code) {
      case "profile_busy": throw error;
      case "storage_error": {
        // Perhaps the server's disk is full. If only this edit fails, let the others pass.
        const failures = (edit.failures ?? 0) + 1;
        if (failures >= 5) return setAside(edit, error.code);
        await alter(edit, { failures });
        throw error;
      }
      // The edit was not made because the server has something newer. Compare again.
      case "revision_conflict":
      case "profile_generation_changed":
      case "request_expired":
      case "idempotency_conflict":
        if (tries > 5) throw error;
        break;
      case "task_not_found":
      case "project_not_found":
      case "invalid_id":
        if (tries > 2) return setAside(edit, error.code);
        break;
      default: return setAside(edit, error.code ?? "invalid_operation");
    }
    await alter(edit, { request: null });
    await fetchCopy();
  }

  /** Undo an edit that was cancelled while the server was already making it. */
  async function takeBack(edit) {
    const { change, offset } = edit.sent;
    let undone = change === null;
    if (!undone) {
      try {
        await call("/api/undo", { offset, change });
        undone = true;
      } catch (error) {
        if (!(error instanceof Failure) || !error.refused || error.code === "profile_busy") throw error;
        // Perhaps it was undone before and only the answer was lost.
        const result = await call("/api/apply", edit.request).catch((again) => {
          if (!again.refused) throw again;
        });
        undone = result?.status === "undone";
      }
    }
    await (undone ? drop(edit) : setAside(edit, "undo_conflict"));
    await fetchCopy();
  }

  const following = () => edits.find((edit) => !edit.problem);

  let asked = false; // Whether someone wants to know what is new on the server.
  async function deliver() {
    await load();
    try {
      const recent = Math.abs(environment.clock() - contact) < RECENT;
      if (!copy || !recent || (asked && !following())) await fetchCopy();
      asked = false;
      const attempts = new Map();
      for (let edit = following(); edit; edit = following()) await advance(edit, attempts);
      failures = 0;
      become("ready");
    } catch (error) {
      if (!(error instanceof Failure)) throw error;
      if (error.status === 401) {
        // Keep the edits for the next time, but nothing to look at.
        await save((stored) => ({ copy: null, meta: { ...stored.meta, held: null, signedOut: true } }));
        become("signed-out");
      } else {
        if (!meta.signedOut) become(error.status ? "failed" : "offline");
        retryLater();
      }
    }
  }

  let retrying = false;
  function retryLater() {
    if (retrying || !following()) return;
    retrying = true;
    environment.later(() => {
      retrying = false;
      send();
    }, RETRY[Math.min(failures++, RETRY.length - 1)]);
  }

  let running = null;
  let queued = null;
  /** Send what is unsent. Resolves when a round that began after this call ends. */
  function send() {
    if (running) {
      queued ??= running.then(() => {
        queued = null;
        return send();
      });
      return queued;
    }
    running = opened()
      .then(() => environment.exclusive(deliver))
      // A failing database must not stop the page for good.
      .catch((error) => { console.error(error); become("failed"); })
      .finally(() => { running = null; });
    return running;
  }

  /** Send what is unsent and get what changed. */
  function refresh() {
    asked = true;
    return send();
  }

  // ---- What the views use ----

  /** The time of an edit. No two edits of a tab share one. */
  function stamp() {
    lastTime = Math.max(now(), lastTime + 1);
    return lastTime;
  }

  /** Bearing's IDs are the time in microseconds, with random digits at the end. */
  function newId(at) {
    let id = at * 1000 + (parseInt(environment.random().slice(0, 8), 16) % 1000);
    while (shown.tasks.has(String(id))) id += 1;
    return String(id);
  }

  async function record(change) {
    await opened();
    if (!copy) return { ok: false, problem: explain("signed_out") };
    let edit;
    try {
      const at = stamp();
      const made = { at, day: environment.day(at), key: environment.random() };
      if (CREATES.includes(change.op)) made.id = newId(at);
      if (change.op === "add_column") change = { ...change, column: newId(at) };
      if (change.op === "set_completion" && change.completed) made.next = await occurrenceId(change.task, environment.digest);
      edit = draft(shown, change, made);
      if (!edit) return { ok: true, id: change.task ?? change.board, undo: null };
    } catch (error) {
      if (!(error instanceof Refused)) throw error;
      return { ok: false, problem: explain(error.code) };
    }
    let signedOut = false;
    try {
      await save((stored) => {
        signedOut = !stored.meta.held;
        return signedOut ? {} : { add: edit };
      });
    } catch (error) {
      console.error(error);
      return { ok: false, problem: explain("no_room") };
    }
    if (signedOut) return { ok: false, problem: explain("signed_out") };
    send();
    return { ok: true, id: edit.id, undo: edit.key };
  }

  let recording = Promise.resolve();
  /**
   * Make one change. It is stored and visible at once, and sent when possible.
   * `change` is an operation of the mutation API with these shorthands, so that
   * views never handle revisions:
   *   task: ID of the task to change
   *   parent: ID or null
   *   project: { id, column } or null
   *   board: ID of the board to change, instead of `task`
   *   base: { title, notes } when an editor was opened, if it stayed open for a
   *         while. Without it, text that arrived in the meantime is replaced.
   * Returns { ok, id, undo, problem }. `id` is the changed or created task or board,
   * `undo` can be passed to `undo()`, and `problem` is a sentence to show.
   */
  function edit(change) {
    // One at a time, so that each sees the one before.
    const result = recording.then(() => record(change));
    recording = result.catch(() => {});
    return result;
  }

  /** Reverse a change. Returns { ok, problem }. */
  async function undo(key) {
    await opened();
    await recording;
    let sent = null;
    let refused = false;
    await save((stored) => {
      const edit = stored.edits.find((edit) => edit.key === key);
      sent = edit ? null : stored.meta.sent.find((edit) => edit.key === key);
      const own = edit ?? sent;
      const ids = own ? touches(own) : [];
      const later = (other) => isWaiting(other) && other.key !== key && (!edit || other.seq > edit.seq);
      refused = !own || (sent && !sent.change) || stored.edits.some((other) => later(other) && refersTo(other).some((id) => ids.includes(id)));
      if (refused || !edit) return {};
      return edit.request && !edit.problem ? { put: [{ ...edit, cancelled: true }] } : { remove: [edit.seq] };
    });
    if (refused) return { ok: false, problem: explain("undo_conflict") };
    if (!sent) {
      send();
      return { ok: true };
    }
    try {
      await environment.exclusive(() => call("/api/undo", { offset: sent.offset, change: sent.change }));
      await refresh();
      return { ok: true };
    } catch (error) {
      if (!(error instanceof Failure)) throw error;
      await refresh();
      if (error.status === 0) return { ok: false, problem: UNKNOWN };
      return { ok: false, problem: explain(error.refused ? error.code : "failed") };
    }
  }

  /** Returns "" or a sentence to show. */
  async function signIn(key) {
    await opened();
    try {
      await call("/api/sign-in", { key });
    } catch (error) {
      return error.status === 401 ? "That key is not right." : "Cannot reach the server.";
    }
    await save((stored) => ({ meta: { ...stored.meta, signedOut: false } }));
    status = "loading";
    await refresh();
    return "";
  }

  /** Returns "" or a sentence to show. Nothing of the planner stays in the browser, not even unsent edits. */
  async function signOut() {
    await opened();
    // No round may store anything after this.
    return environment.exclusive(async () => {
      try {
        await call("/api/sign-out", {});
      } catch {
        return "Cannot reach the server, so you are still signed in.";
      }
      await storage.clear();
      copy = null;
      await load();
      environment.announce();
      return "";
    });
  }

  return {
    state: () => shown,
    isLoaded: () => copy !== null,
    connection: () => status,
    /** Called after every change to the state or the connection. Returns a way to stop. */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    refresh,
    edit,
    undo,
    signIn,
    signOut,
    /**
     * The edits the server does not have yet:
     *   waiting   how many will be sent
     *   lasting   whether they survive closing the page
     *   problems  [{ key, sentence, text }] for those that will not
     */
    unsent: () => ({
      waiting: edits.filter((edit) => !edit.problem && !edit.sent).length,
      lasting: storage?.lasting ?? true,
      problems: edits.filter((edit) => edit.problem).map(report),
    }),
    /** Forget an edit that could not be sent. */
    dismiss: (key) => save((stored) => ({
      remove: stored.edits.filter((edit) => edit.key === key && edit.problem).map((edit) => edit.seq),
    })),
    /** Call it now and then, because a new day begins without any edit. */
    tick() {
      if (copy && environment.day(now()) !== shown.today) publish();
    },
  };
}
