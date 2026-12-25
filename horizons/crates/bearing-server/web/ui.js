// Parts that the views share. Text only ever goes in as text, never as markup.
import { between, inline, named, progress, project, shift, short, startOf } from "./model.js";
import { destinations, inSentence, schedule } from "./periods.js";
import { markEnds, movers, placed, slotted, sortable } from "./drag.js";
import { edit, state, undo } from "./store.js";

export const $ = (id) => document.getElementById(id);

/** element("p", "muted", "Hello") or element("ul", "", child, child). */
export function element(name, className, ...content) {
  const node = document.createElement(name);
  if (className) node.className = className;
  node.append(...content.filter((part) => part !== null && part !== undefined && part !== ""));
  return node;
}

/** A state such as aria-current, which an empty value leaves off. A false `value` removes it. */
export function mark(node, name, value) {
  if (value) node.setAttribute(name, value);
  else node.removeAttribute(name);
}

/** A ul that stays a list in Safari, which forgets it where list-style is none. */
export function unmarked(className, ...items) {
  const node = element("ul", className, ...items);
  node.setAttribute("role", "list");
  return node;
}

export function button(className, label, action) {
  const node = element("button", className, label);
  node.type = "button";
  node.addEventListener("click", action);
  return node;
}

const ICONS = {
  back: "M15 5l-7 7 7 7",
  forward: "M9 5l7 7-7 7",
  check: "M5 12l5 5 9-10",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6L6 18",
  star: "M12 3l2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z",
  grip: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
  edit: "M4 20l1-4L16.5 4.5l3 3L8 19z",
  column: "M5 5v14M9 12h11M15 7l5 5-5 5",
  move: "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4",
};

export function icon(name, className = "") {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  if (className) svg.setAttribute("class", className);
  const line = document.createElementNS("http://www.w3.org/2000/svg", "path");
  line.setAttribute("d", ICONS[name]);
  svg.append(line);
  return svg;
}

export function iconButton(name, label, action, className = "square") {
  const node = button(className, icon(name), action);
  node.setAttribute("aria-label", label);
  node.title = label;
  return node;
}

/**
 * Where focus goes after a redraw. A key is "kind id". `before` are the keys of
 * the focused item's list and `after` all keys that are left. When the item has
 * gone it is the same control of the next one, else of the previous one.
 */
export function nextFocus(before, focused, after) {
  const left = new Set(after);
  if (left.has(focused)) return focused;
  const kind = `${focused.split(" ")[0]} `;
  const same = before.filter((key) => key.startsWith(kind));
  const at = same.indexOf(focused);
  if (at < 0) return null;
  return [...same.slice(at + 1), ...same.slice(0, at).reverse()].find((key) => left.has(key)) ?? null;
}

const keyed = (node) => [...node.querySelectorAll("[data-key]:not([hidden])")];

/** Call it before a redraw, and what it returns afterwards. */
export function keepFocus(container) {
  const active = document.activeElement;
  const focused = container.contains(active) ? active.dataset.key : undefined;
  if (focused === undefined) return () => {};
  const before = keyed(active.closest("ul") ?? container).map((node) => node.dataset.key);
  return () => {
    if (container.contains(document.activeElement) && document.activeElement.dataset.key === focused) return;
    const nodes = keyed(container);
    const key = nextFocus(before, focused, nodes.map((node) => node.dataset.key));
    (nodes.find((node) => node.dataset.key === key) ?? $("title")).focus({ preventScroll: true });
  };
}

const opened = new Map(); // Task ID to the keys of the list that it was opened from.
let deleted = null;

/** Open a task from `node`, its place in a list. */
export function openTask(id, node) {
  opened.set(id, keyed(node.closest("ul")).map((each) => each.dataset.key));
  go(`task/${id}`);
}

/** The page of this task is being left because the task was deleted. */
export const leaveDeleted = (id) => { deleted = id; };

/** Focus on a new page: its title, or after a deletion what was next to the task. */
export function focusArrival() {
  const nodes = keyed($("main"));
  const key = nextFocus(opened.get(deleted) ?? [], `body ${deleted}`, nodes.map((node) => node.dataset.key));
  deleted = null;
  $("title").focus({ preventScroll: true });
  // The title keeps the focus if the neighbour is folded away.
  nodes.find((node) => node.dataset.key === key)?.focus({ preventScroll: true });
}

/** Replace a container's content and put a keyboard or screen reader back where it was. */
export function replace(container, ...nodes) {
  const restore = keepFocus(container);
  container.replaceChildren(...nodes);
  restore();
}

/** The count of waiting edits changes with every edit, which is no news. */
export const gist = (text) => text.replace(/ \d+ edits? will be sent later\./, "");

let saying = 0;
let clearing = 0;
let queued = [];
/**
 * Have a screen reader say `text`. The region is emptied first, so that the same
 * words are said again, and emptied later, so that they are not found there.
 */
export function say(text) {
  clearTimeout(saying);
  clearTimeout(clearing);
  if (queued.at(-1) !== text) queued.push(text);
  $("said").replaceChildren();
  saying = setTimeout(() => {
    $("said").replaceChildren(...queued.map((each) => element("p", "", each)));
    queued = [];
    clearing = setTimeout(() => $("said").replaceChildren(), 7000);
  }, 100);
}

let toastTimer = 0;
let cameFrom; // The key of what had focus before the toast did.

/** Give focus back when Undo goes away from under it. */
function leaveToast() {
  const nodes = [...document.querySelectorAll("#tools [data-key], #main [data-key]")];
  (nodes.find((node) => node.dataset.key === cameFrom) ?? $("title")).focus({ preventScroll: true });
}

function hideToast() {
  // Undo stays for as long as it has focus.
  if ($("toast").contains(document.activeElement)) toastTimer = setTimeout(hideToast, 2000);
  else $("toast").hidden = true;
}

export function toast(text, undoable = null) {
  clearTimeout(toastTimer);
  say(text);
  const held = document.activeElement === $("toast-undo");
  $("toast-undo").onfocus = (event) => { cameFrom = event.relatedTarget?.dataset.key; };
  $("toast-text").textContent = text;
  $("toast-undo").hidden = !undoable;
  $("toast-undo").onclick = async () => {
    const { ok, problem } = await undo(undoable);
    toast(ok ? "Undone" : problem);
  };
  $("toast").hidden = false;
  if (held && !undoable) leaveToast();
  toastTimer = setTimeout(hideToast, 8000);
}

/** Save a change and say what happened. `message` may be a function of the saved ID. */
export async function act(change, message) {
  const result = await edit(change);
  const said = () => (typeof message === "function" ? message(result.id) : message);
  toast(result.ok ? said() : result.problem, result.undo);
  return result;
}

/** Say where the bar at the bottom adds a task, or hide it. */
export function showCapture(capture) {
  $("capture").hidden = !capture;
  if (!capture) return;
  $("new-task").placeholder = `Add to ${capture.label}…`;
  // A placeholder is not part of the name.
  $("new-task").setAttribute("aria-label", `Add to ${capture.label}`);
}

export const go = (path) => { location.hash = `#/${path}`; };

export function checkbox(task) {
  const node = button("check", element("span", "", icon("check")), () =>
    act({ op: "set_completion", task: task.id, completed: !task.completed }, `${task.completed ? "Reopened" : "Completed"} “${task.title}”`));
  node.dataset.key = `check ${task.id}`;
  node.setAttribute("role", "checkbox");
  node.setAttribute("aria-checked", String(task.completed));
  node.setAttribute("aria-label", `Complete ${task.title}`);
  return node;
}

/** The muted line under a title. `dated` adds the planned day, for lists that are not about one day. */
export function details(task, { dated = false, board = true } = {}) {
  const { today } = state();
  const parts = [];
  if (task.scheduled_end && (dated || task.scheduled_end !== task.scheduled_start)) {
    const same = task.scheduled_end === task.scheduled_start;
    parts.push(same ? named(task.scheduled_start, today) : `${short(task.scheduled_start)} – ${short(task.scheduled_end)}`);
  }
  if (task.block) parts.push(`${task.block.start}–${task.block.end}`);
  if (task.repeat !== "off") parts.push(`Repeats ${task.repeat}`);
  const on = board && project(state(), task.project_id);
  if (on) parts.push(on.name);
  const steps = progress(state(), task.id);
  if (steps.total) parts.push(`${steps.completed} of ${steps.total} steps`);
  return parts.join(" · ");
}

/** Ask before something is deleted. Resolves to whether to go on. */
export function ask({ title, text, action }) {
  return new Promise((resolve) => {
    const dialog = element("dialog", "ask");
    const heading = element("h2", "", title);
    heading.id = "ask-title";
    const about = element("p", "muted", text);
    about.id = "ask-text";
    dialog.setAttribute("aria-labelledby", heading.id);
    dialog.setAttribute("aria-describedby", about.id);
    const answer = (sure) => () => {
      resolve(sure);
      dialog.close();
    };
    dialog.append(heading, about, element("div", "answers",
      button("quiet", "Cancel", answer(false)), button("danger", action, answer(true))));
    dialog.addEventListener("close", () => {
      resolve(false);
      dialog.remove();
    });
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** The star is only a picture, so the part that opens the task says it too. */
export const priority = () => element("span", "hidden-label", "Priority");

/**
 * A task in a list. Pressing it opens the task. `periods` are more places to
 * offer for moving it, and `among` returns the tasks it can be dragged between.
 */
export function row(task, options = {}) {
  const body = button("body", element("span", "name", task.title), () => openTask(task.id, body));
  body.dataset.key = `body ${task.id}`;
  if (task.priority) body.append(priority());
  const about = details(task, options);
  if (about) body.append(element("span", "detail", about));
  if (task.deadline) {
    const { today } = state();
    const late = !task.completed && task.deadline < today;
    body.append(element("span", late ? "detail late" : "detail", `Due ${inline(task.deadline, today)}`));
  }
  const item = element("li", task.completed ? "task finished" : "task", checkbox(task), body);
  const movable = options.among && !task.completed;
  if (movable) item.dataset.drag = task.id;
  if (task.priority) item.append(icon("star", "star"));
  if (!task.completed) {
    const move = iconButton("move", `Move ${task.title}`, () => openMove(task, options.periods), "square plain");
    move.dataset.key = `move ${task.id}`;
    item.append(move);
  }
  if (movable) item.append(...movers(task.id, task.title));
  return item;
}

export function list(tasks, options = {}) {
  const node = unmarked("tasks", ...tasks.map((task) => row(task, options)));
  const { among } = options;
  if (!among) return node;
  sortable(node, {
    targets(id) {
      const task = state().tasks.get(id);
      return [{ key: null, zone: node, ids: task ? among(task).map((other) => other.id) : [] }];
    },
    drop: (id, _, order) => place(id, order, undefined, "", tasks.map((task) => task.id)),
  });
  markEnds(node);
  return node;
}

/**
 * Put a task where `order` has it, and in another column if `project` is given.
 * `shown` is the whole list, where `order` may hold only part of it.
 */
export const place = (id, order, project, where = "", shown = order) =>
  act({ op: "place_task", task: id, order, ...(project && { project }) },
    placed(state().tasks.get(id)?.title, slotted(shown, order), id, where));

/** The schedule for a new day that keeps the time and the length. The server keeps the repetition. */
export function movedTo(task, date) {
  const schedule = { horizon: "day", date };
  if (task.block) Object.assign(schedule, { start: task.block.start, end: task.block.end });
  if (task.scheduled_start && task.scheduled_end !== task.scheduled_start) {
    schedule.end_date = shift(date, between(task.scheduled_start, task.scheduled_end));
  }
  return schedule;
}

async function move(task, plan, where) {
  $("sheet").close();
  await act({ op: "set_schedule", task: task.id, schedule: plan }, `Moved “${task.title}” to ${where}`);
}

/** Ask for another day, week, month or year. `periods` adds others than the current ones, by level. */
export function openMove(task, periods = {}) {
  const { today } = state();
  $("sheet-title").textContent = task.title;
  $("sheet-detail").textContent = details(task, { dated: true });
  const toDay = (date) => move(task, movedTo(task, date), inline(date, today));
  // Only a day can have a repeat rule.
  const lasting = (label) => (task.repeat === "off" ? label : `${label}, stop repeating`);
  const monday = shift(startOf("week", today), 7);
  const choices = [["Today", today], ["Tomorrow", shift(today, 1)], ["Next Monday", monday]]
    .filter(([, date], index, every) =>
      date !== task.scheduled_start && every.findIndex(([, other]) => other === date) === index)
    .map(([label, date]) => button("", label, () => toDay(date)));
  for (const { level, start } of destinations(task, today, periods)) {
    const name = inSentence(level, start, today);
    const label = lasting(name[0].toUpperCase() + name.slice(1));
    choices.push(button("", label, () => move(task, schedule(level, start), name)));
  }
  if (task.horizon !== "inbox") {
    choices.push(button("", lasting("Backlog"), () => move(task, { horizon: "inbox" }, "Backlog")));
  }
  $("sheet-moves").replaceChildren(...choices);
  $("pick-date").value = task.scheduled_start ?? "";
  // Some phones report a change for every turn of the wheel, so wait for the button.
  $("pick").onsubmit = (event) => {
    event.preventDefault();
    toDay($("pick-date").value);
  };
  $("sheet-close").onclick = () => $("sheet").close();
  $("sheet").showModal();
}
