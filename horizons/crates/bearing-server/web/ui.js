// Parts that the views share. Text only ever goes in as text, never as markup.
import { between, inline, named, progress, project, shift, short, startOf } from "./model.js";
import { destinations, inSentence, schedule } from "./periods.js";
import { edit, state, undo } from "./store.js";

export const $ = (id) => document.getElementById(id);

/** element("p", "muted", "Hello") or element("ul", "", child, child). */
export function element(name, className, ...content) {
  const node = document.createElement(name);
  if (className) node.className = className;
  node.append(...content.filter((part) => part !== null && part !== undefined && part !== ""));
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
  up: "M5 15l7-7 7 7",
  down: "M5 9l7 7 7-7",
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

/** Replace a container's content and put a keyboard or screen reader back where it was. */
export function replace(container, ...nodes) {
  const focused = container.contains(document.activeElement) ? document.activeElement.dataset.key : undefined;
  container.replaceChildren(...nodes);
  if (focused === undefined) return;
  const again = [...container.querySelectorAll("[data-key]")].find((node) => node.dataset.key === focused);
  (again ?? $("title")).focus({ preventScroll: true });
}

let toastTimer = 0;
export function toast(text, undoable = null) {
  clearTimeout(toastTimer);
  $("toast-text").textContent = text;
  $("toast-undo").hidden = !undoable;
  $("toast-undo").onclick = async () => {
    const { ok, problem } = await undo(undoable);
    toast(ok ? "Undone" : problem);
  };
  $("toast").hidden = false;
  toastTimer = setTimeout(() => { $("toast").hidden = true; }, 8000);
}

/** Save a change and say what happened. `message` may be a function of the saved ID. */
export async function act(change, message) {
  const result = await edit(change);
  toast(result.ok ? message : result.problem, result.undo);
  return result;
}

/** Say where the bar at the bottom adds a task, or hide it. */
export function showCapture(capture) {
  $("capture").hidden = !capture;
  if (capture) $("new-task").placeholder = `Add to ${capture.label}…`;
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

/**
 * Buttons that change a task's place among others. They stay in the sheet, so
 * that several steps are easy. `among` returns the tasks as they are now.
 */
export function positions(id, among) {
  const where = element("p", "muted");
  where.setAttribute("role", "status");
  let queue = Promise.resolve();
  const place = () => {
    const order = among().map((task) => task.id);
    return { order, at: order.indexOf(id) };
  };
  const move = (to) => {
    queue = queue.then(async () => {
      const { order, at } = place();
      const next = Math.min(Math.max(to(at, order.length - 1), 0), order.length - 1);
      if (at < 0 || next === at) return;
      order.splice(next, 0, ...order.splice(at, 1));
      const { title } = state().tasks.get(id);
      await act({ op: "place_task", task: id, order }, `Moved “${title}” to position ${next + 1}`);
      show();
    });
  };
  const steps = [
    ["Top", "Move to the top", () => 0], ["Up", "Move up", (at) => at - 1],
    ["Down", "Move down", (at) => at + 1], ["Bottom", "Move to the bottom", (at, last) => last],
  ].map(([label, name, to]) => {
    const step = button("", label, () => move(to));
    step.setAttribute("aria-label", name);
    return step;
  });
  const node = element("div", "order", where, element("div", "steps", ...steps));
  function show() {
    const { order, at } = place();
    node.hidden = at < 0 || order.length < 2;
    where.textContent = `Position ${at + 1} of ${order.length}`;
    // Disabling them for real would drop the keyboard's focus.
    steps.forEach((step, index) => step.setAttribute("aria-disabled", String(index < 2 ? at === 0 : at === order.length - 1)));
  }
  show();
  return node;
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

/**
 * A task in a list. Pressing it opens the task. `periods` are more places to
 * offer for moving it, and `among` returns the tasks it can change places with.
 */
export function row(task, options = {}) {
  const body = button("body", element("span", "name", task.title), () => go(`task/${task.id}`));
  body.dataset.key = `body ${task.id}`;
  const about = details(task, options);
  if (about) body.append(element("span", "detail", about));
  if (task.deadline) {
    const { today } = state();
    const late = !task.completed && task.deadline < today;
    body.append(element("span", late ? "detail late" : "detail", `Due ${inline(task.deadline, today)}`));
  }
  const item = element("li", task.completed ? "task finished" : "task", checkbox(task), body);
  if (task.priority) item.append(icon("star", "star"));
  if (!task.completed) {
    const move = iconButton("move", `Move ${task.title}`, () => openMove(task, options), "square plain");
    move.dataset.key = `move ${task.id}`;
    item.append(move);
  }
  return item;
}

export const list = (tasks, options) => element("ul", "tasks", ...tasks.map((task) => row(task, options)));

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

/** Ask for another day, week, month or year. The options are those of `row`. */
export function openMove(task, { periods = {}, among } = {}) {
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
  $("sheet-order").replaceChildren(...(among ? [positions(task.id, () => among(state().tasks.get(task.id) ?? task))] : []));
  $("pick-date").value = task.scheduled_start ?? "";
  // Some phones report a change for every turn of the wheel, so wait for the button.
  $("pick").onsubmit = (event) => {
    event.preventDefault();
    toDay($("pick-date").value);
  };
  $("sheet-close").onclick = () => $("sheet").close();
  $("sheet").showModal();
}
