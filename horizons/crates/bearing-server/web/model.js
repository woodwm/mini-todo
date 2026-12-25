// The planner as plain data, and the rules for what belongs where. Nothing
// here touches the page or the network. The rules follow bearing-core.

const DAY = 86_400_000;

export const empty = () => ({ generation: "", counter: "", today: "", tasks: new Map(), order: [], projects: [] });

/** Add an answer of /api/planner. Returns null if the copy has a gap and needs everything again. */
export function merge(state, answer) {
  const { generation, counter, today, changes } = answer;
  if (!changes) return { ...state, generation, counter, today };
  const held = new Map(changes.full ? [] : state.tasks);
  for (const task of changes.tasks) held.set(task.id, task);
  const tasks = new Map();
  for (const id of changes.order) {
    if (!held.has(id)) return null;
    tasks.set(id, held.get(id));
  }
  return { generation, counter, today, tasks, order: changes.order, projects: changes.projects };
}

// Dates are plain days. Reading them as UTC keeps arithmetic free of clock changes.
export const parse = (text) => new Date(text + "T00:00:00Z");
const text = (date) => date.toISOString().slice(0, 10);
export const shift = (day, days) => text(new Date(parse(day).getTime() + days * DAY));
export const between = (from, to) => Math.round((parse(to) - parse(from)) / DAY);

/** The first day of the week, month or year that holds a day. Weeks begin on Monday. */
export function startOf(horizon, day) {
  if (horizon === "day") return day;
  if (horizon === "week") return shift(day, -((parse(day).getUTCDay() + 6) % 7));
  if (horizon === "month") return day.slice(0, 8) + "01";
  if (horizon === "year") return day.slice(0, 5) + "01-01";
  return null;
}

export const all = (state) => state.order.map((id) => state.tasks.get(id));
export const project = (state, id) => state.projects.find((board) => board.id === id);

// Every row counts its subtasks, so find them all once for each version of the planner.
const families = new WeakMap();
export function children(state, id) {
  let family = families.get(state.tasks);
  if (!family) {
    family = new Map();
    for (const task of all(state)) {
      const siblings = family.get(task.parent_id);
      if (siblings) siblings.push(task);
      else family.set(task.parent_id, [task]);
    }
    families.set(state.tasks, family);
  }
  return family.get(id) ?? [];
}
export function progress(state, id) {
  const steps = children(state, id);
  return { completed: steps.filter((task) => task.completed).length, total: steps.length };
}

/** Lane "day" only: whether the plan, with any extra days, covers the day. */
export const scheduledOn = (task, day) =>
  task.scheduled_start !== null && task.scheduled_start <= day && day <= task.scheduled_end;

export const overdue = (task, today) =>
  !task.completed && ((task.deadline !== null && task.deadline < today) || (task.scheduled_end !== null && task.scheduled_end < today));

/** Item::in_backlog: open work with no current plan. */
export function inBacklog(task, today) {
  if (task.completed) return false;
  const missed = task.deadline !== null && task.deadline < today;
  switch (task.horizon) {
    case "inbox": return task.project_id === null || missed;
    case "day": return task.scheduled_end !== null && task.scheduled_end < today;
    case "lifetime": return missed;
    default: return missed && task.period_start < startOf(task.horizon, today);
  }
}

/**
 * The open tasks of a list that `task` can change places with. A list by time
 * keeps timed and starred tasks together, so there it is only those like it.
 */
export const peers = (tasks, task, timed = true) => tasks.filter((other) => !other.completed
  && (!timed || (other.block?.start === task.block?.start && other.priority === task.priority)));

const nextDate = (task) => [task.scheduled_start, task.deadline].filter(Boolean).sort()[0] ?? null;

/** agenda::counts_today for a completed task. */
export function doneOn(task, day) {
  if (!task.completed) return false;
  const next = nextDate(task);
  return task.completed_on ? task.completed_on === day && next !== null && next <= day : next === day;
}

/** Timed tasks first, then starred ones, each otherwise in board order. */
export const byTime = (tasks) =>
  [...tasks].sort((a, b) => (a.block?.start ?? "99").localeCompare(b.block?.start ?? "99") || b.priority - a.priority);

export const planned = (state, day) =>
  byTime(all(state).filter((task) => !task.completed && (scheduledOn(task, day) || task.deadline === day)));
export const finished = (state, day) => all(state).filter((task) => doneOn(task, day));
export const backlog = (state) => all(state).filter((task) => inBacklog(task, state.today));

const format = (day, options) => parse(day).toLocaleDateString(undefined, { ...options, timeZone: "UTC" });
export const short = (day) => format(day, { weekday: "short", day: "numeric", month: "short" });
export const long = (day) => format(day, { weekday: "long", day: "numeric", month: "short" });

/** "Today", "Tomorrow", or a short date. */
export function named(day, today) {
  const names = { "-1": "Yesterday", 0: "Today", 1: "Tomorrow" };
  return names[between(today, day)] ?? short(day);
}
/** The same name inside a sentence. */
export const inline = (day, today) => (Math.abs(between(today, day)) <= 1 ? named(day, today).toLowerCase() : named(day, today));
