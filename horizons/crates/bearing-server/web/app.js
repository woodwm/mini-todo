"use strict";
// The planner on a phone: one day, the backlog, capture, complete and move.
// Everything shown comes from the server, and text only ever goes in as text.

const $ = (id) => document.getElementById(id);
const REFRESH = 30_000;
const DRAFT = "bearing-draft";
const DAY = 86_400_000;

let plan = null;
let view = "day";
let day = null; // null follows today, also past midnight
let busy = false;
let latest = 0;
let undoable = null;
let toastTimer = 0;
let moving = null;
// A new task whose reply was lost. Sending the same request again is safe.
let unsent = null;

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

// Dates are plain days. Reading them as UTC keeps arithmetic free of clock changes.
const parse = (text) => new Date(text + "T00:00:00Z");
const shift = (text, days) => new Date(parse(text).getTime() + days * DAY).toISOString().slice(0, 10);
const between = (from, to) => Math.round((parse(to) - parse(from)) / DAY);
const format = (text, options) => parse(text).toLocaleDateString(undefined, { ...options, timeZone: "UTC" });
const short = (text) => format(text, { weekday: "short", day: "numeric", month: "short" });

function named(text) {
  const names = { "-1": "Yesterday", 0: "Today", 1: "Tomorrow" };
  return names[between(plan.today, text)] || short(text);
}

/** The same name inside a sentence. */
function inline(text) {
  const near = Math.abs(between(plan.today, text)) <= 1;
  return near ? named(text).toLowerCase() : named(text);
}

async function refresh() {
  const request = ++latest;
  const query = new URLSearchParams({ offset: offset() });
  if (day) query.set("day", day);
  try {
    const next = await call(`/api/plan?${query}`);
    // A slow answer must not replace a newer one.
    if (request !== latest) return;
    plan = next;
    notice("");
    show();
  } catch (error) {
    if (request === latest) report(error);
  }
}

function report(error) {
  if (error.status === 401) {
    plan = null;
    $("planner").hidden = true;
    $("sheet").close();
    $("sign-in").hidden = false;
    $("key").focus();
  } else if (plan) {
    notice(error.status ? "The server had a problem. Trying again soon." : "Cannot reach the server. Showing what was loaded last.");
  } else {
    $("planner").hidden = false;
    notice("Cannot reach the server. Trying again soon.");
  }
}

function notice(text) {
  $("notice").textContent = text;
  $("notice").hidden = !text;
}

function show() {
  $("sign-in").hidden = true;
  $("planner").hidden = false;
  const isDay = view === "day";
  const today = plan.day === plan.today;
  $("show-day").setAttribute("aria-pressed", String(isDay));
  $("show-backlog").setAttribute("aria-pressed", String(!isDay));
  $("backlog-count").textContent = plan.backlog.length || "";
  $("title").textContent = isDay ? named(plan.day) : "Backlog";
  $("subtitle").textContent = isDay
    ? format(plan.day, { weekday: "long", day: "numeric", month: "short" })
    : "No date, or a day that has passed";
  $("day-moves").hidden = !isDay;
  $("go-today").hidden = today;
  $("new-task").placeholder = `Add to ${isDay ? inline(plan.day) : "Backlog"}…`;

  // Every row is new, so put a keyboard or screen reader back where it was.
  const focused = document.activeElement.dataset.key;
  const open = isDay ? plan.open : plan.backlog;
  $("open").replaceChildren(...open.map(row));
  $("open").hidden = !open.length;
  $("empty").hidden = open.length > 0;
  $("empty").textContent = isDay ? "Nothing planned." : "The backlog is empty.";
  $("done-section").hidden = !isDay || !plan.done.length;
  $("done-title").textContent = `Completed (${plan.done.length})`;
  $("done").replaceChildren(...plan.done.map(row));
  if (focused) {
    const rows = [...document.querySelectorAll("main [data-key]")];
    const again = rows.find((node) => node.dataset.key === focused && node.checkVisibility());
    (again || $("title")).focus({ preventScroll: true });
  }
}

function element(name, className, text) {
  const node = document.createElement(name);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function drawing(path, className) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  if (className) svg.setAttribute("class", className);
  const line = document.createElementNS("http://www.w3.org/2000/svg", "path");
  line.setAttribute("d", path);
  svg.append(line);
  return svg;
}

function details(task) {
  const parts = [];
  if (task.block) parts.push(`${task.block.start}–${task.block.end}`);
  if (task.scheduled_end && (view === "backlog" || task.scheduled_end !== task.scheduled_start)) {
    const same = task.scheduled_end === task.scheduled_start;
    parts.push(same ? named(task.scheduled_start) : `${short(task.scheduled_start)} – ${short(task.scheduled_end)}`);
  }
  if (task.repeat !== "off") parts.push(`Repeats ${task.repeat}`);
  if (task.project_name) parts.push(task.project_name);
  if (task.progress.total) parts.push(`${task.progress.completed} of ${task.progress.total} steps`);
  return parts.join(" · ");
}

function row(task) {
  const item = element("li", task.completed ? "task finished" : "task");
  const check = element("button", "check");
  check.type = "button";
  check.dataset.key = `check ${task.id}`;
  check.setAttribute("role", "checkbox");
  check.setAttribute("aria-checked", String(task.completed));
  check.setAttribute("aria-label", `Complete ${task.title}`);
  const circle = element("span");
  circle.append(drawing("M5 12l5 5 9-10"));
  check.append(circle);
  check.addEventListener("click", () => complete(task));

  const body = element("button", "body");
  body.type = "button";
  body.dataset.key = `body ${task.id}`;
  body.append(element("span", "name", task.title));
  const about = details(task);
  if (about) body.append(element("span", "detail", about));
  if (task.deadline) {
    const late = !task.completed && task.deadline < plan.today;
    body.append(element("span", late ? "detail late" : "detail", `Due ${inline(task.deadline)}`));
  }
  item.append(check, body);
  if (task.priority) item.append(drawing("M12 3l2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z", "star"));
  if (task.completed) body.disabled = true;
  else body.addEventListener("click", () => openSheet(task));
  return item;
}

function build(operation) {
  // The server's time starts the ID, because a phone's clock can be wrong.
  const random = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0"));
  return {
    api_version: 1,
    request_id: `${plan.now}-${random.join("")}`,
    generation: plan.generation,
    operations: [operation],
  };
}

const target = (task) => ({ id: task.id, expected_revision: task.revision });

const REFUSED = {
  revision_conflict: "This task was just changed elsewhere. Look again, then retry.",
  undo_conflict: "This was changed elsewhere since, so it cannot be undone here.",
  profile_generation_changed: "The planner was reloaded. Try again.",
  task_not_found: "This task is gone.",
};

/** Send one edit at a time. Without a result, the reason has been shown and status is set. */
async function send(path, body) {
  if (busy) return {};
  busy = true;
  let result = null;
  let status = 200;
  let problem = "";
  try {
    result = await call(path, body);
  } catch (error) {
    if (error.status === 401) report(error);
    else if (error.status === 0) problem = "No answer from the server. Check whether it was saved, then try again.";
    else problem = REFUSED[error.code] || "That could not be saved. Try again.";
    status = error.status;
  }
  busy = false;
  if (plan) await refresh();
  if (problem) notice(problem);
  return { result, status };
}

function toast(text, result) {
  clearTimeout(toastTimer);
  undoable = result.status === "applied" ? result.change_set.id : null;
  $("toast-text").textContent = text;
  $("toast-undo").hidden = !undoable;
  $("toast").hidden = false;
  toastTimer = setTimeout(() => { $("toast").hidden = true; }, 8000);
}

async function complete(task) {
  const completed = !task.completed;
  const request = build({ op: "set_completion", target: target(task), completed });
  const { result } = await send("/api/apply", { offset: offset(), request });
  if (result) toast(`${completed ? "Completed" : "Reopened"} “${task.title}”`, result);
}

function openSheet(task) {
  moving = task;
  $("sheet-title").textContent = task.title;
  $("sheet-detail").textContent = details(task);
  const today = plan.today;
  const monday = shift(today, 7 - ((parse(today).getUTCDay() + 6) % 7));
  const choices = [
    ["Today", today],
    ["Tomorrow", shift(today, 1)],
    ["Next Monday", monday],
  ].filter(([, date], index, all) =>
    date !== task.scheduled_start && all.findIndex(([, other]) => other === date) === index);
  const buttons = choices.map(([label, date]) => {
    const button = element("button", "", label);
    button.type = "button";
    button.addEventListener("click", () => move(date));
    return button;
  });
  if (task.horizon !== "inbox") {
    const button = element("button", "", task.repeat === "off" ? "Backlog" : "Backlog, stop repeating");
    button.type = "button";
    button.addEventListener("click", () => move(null));
    buttons.push(button);
  }
  $("sheet-moves").replaceChildren(...buttons);
  $("pick-date").value = task.scheduled_start || "";
  $("sheet").showModal();
}

async function move(date) {
  const task = moving;
  $("sheet").close();
  let schedule = { horizon: "inbox" };
  if (date) {
    schedule = { horizon: "day", date };
    // Keep the time and the length. The server keeps the repetition.
    if (task.block) Object.assign(schedule, { start: task.block.start, end: task.block.end });
    if (task.scheduled_start && task.scheduled_end !== task.scheduled_start) {
      schedule.end_date = shift(date, between(task.scheduled_start, task.scheduled_end));
    }
  }
  const request = build({ op: "set_schedule", target: target(task), schedule });
  const { result } = await send("/api/apply", { offset: offset(), request });
  if (result) toast(`Moved “${task.title}” to ${date ? inline(date) : "Backlog"}`, result);
}

async function capture(event) {
  event.preventDefault();
  const field = $("new-task");
  const title = field.value.trim();
  if (!title || !plan || busy) return;
  const where = view === "day" ? plan.day : null;
  if (!unsent || unsent.title !== title || unsent.where !== where) {
    const operation = { op: "create_task", title };
    if (where) operation.schedule = { horizon: "day", date: where };
    unsent = { title, where, body: { offset: offset(), request: build(operation) } };
  }
  const { result, status } = await send("/api/apply", unsent.body);
  if (result) {
    unsent = null;
    if (field.value.trim() === title) field.value = "";
    saveDraft();
    toast(`Added “${title}”`, result);
  } else if (status) {
    // The server said no, so the next try is a new request.
    unsent = null;
  } else if (plan) {
    notice("No answer from the server. Your text is still here. Press Add to try again. It will not be added twice.");
  }
}

function saveDraft() {
  try {
    localStorage.setItem(DRAFT, $("new-task").value);
  } catch { /* Private windows may refuse. The text is still in the field. */ }
}

function choose(next, date = day) {
  view = next;
  day = date;
  if (plan && plan.day === (day || plan.today)) show();
  refresh();
}

function step(days) {
  const date = shift(plan.day, days);
  choose("day", date === plan.today ? null : date);
}

$("sign-in").addEventListener("submit", async (event) => {
  event.preventDefault();
  $("sign-in-error").textContent = "";
  // The key would travel unprotected, and the browser would refuse the cookie.
  if (!window.isSecureContext) {
    $("sign-in-error").textContent = "Open this page at an https:// address to sign in.";
    return;
  }
  try {
    await call("/api/sign-in", { key: $("key").value });
    $("key").value = "";
    await refresh();
  } catch (error) {
    $("sign-in-error").textContent = error.status === 401 ? "That key is not right." : "Cannot reach the server.";
  }
});
$("sign-out").addEventListener("click", async () => {
  try {
    await call("/api/sign-out", {});
  } catch {
    notice("Cannot reach the server, so you are still signed in.");
    return;
  }
  localStorage.removeItem(DRAFT);
  location.reload();
});
$("show-day").addEventListener("click", () => choose("day"));
$("show-backlog").addEventListener("click", () => choose("backlog"));
$("previous").addEventListener("click", () => plan && step(-1));
$("next").addEventListener("click", () => plan && step(1));
$("go-today").addEventListener("click", () => choose("day", null));
$("capture").addEventListener("submit", capture);
$("new-task").addEventListener("input", saveDraft);
$("sheet-close").addEventListener("click", () => $("sheet").close());
// Some phones report a change for every turn of the wheel, so wait for the button.
$("pick").addEventListener("submit", (event) => {
  event.preventDefault();
  move($("pick-date").value);
});
$("toast-undo").addEventListener("click", async () => {
  if (!undoable) return;
  const { result } = await send("/api/undo", { offset: offset(), change: undoable });
  if (result) toast("Undone", result);
});

const visible = () => document.visibilityState === "visible";
// Leave the page alone while a task is being moved or saved.
const settled = () => visible() && !busy && !$("sheet").open && $("sign-in").hidden;
document.addEventListener("visibilitychange", () => { if (settled()) refresh(); });
setInterval(() => { if (settled()) refresh(); }, REFRESH);

try {
  $("new-task").value = localStorage.getItem(DRAFT) || "";
} catch { /* As above. */ }
refresh();
