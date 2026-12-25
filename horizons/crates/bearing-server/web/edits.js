// What an edit does to the planner, as plain data. The page applies its unsent
// edits on top of the server's copy with these rules, and the server follows
// the same ones in bearing-core. tests/edits.json checks both of them.
//
// An edit is { id, board, change, base, at, day, next, title }:
//   id      the task or board it changes or creates. The page chooses the ID of
//           a new one, so an edit made offline refers to it like to any other.
//   board   true if it is about a board
//   change  an operation of the mutation API without revisions. See `edit` in outbox.js.
//   base    what the person saw in the fields that it changes
//   at, day when it was made, in milliseconds and as a local day
//   next    the ID of the next occurrence, if it completes a repeating task
//   title   the title of the task, board or column at the time, to talk about it
//
// A few operations exist only here. They say what the person meant, so that they
// still fit when the planner has changed, and `prepare` turns them into others:
//   place_task     { order, project }  put the task where `order` has it, a list
//                  of tasks that includes it, after moving it to that column if any
//   add_column     { column, name, color }
//   rename_column  { column, name }
//   color_column   { column, color }
//   move_column    { column, order }  put it where `order` has it
//   remove_column  { column }
import { all, parse, project, shift, startOf } from "./model.js";

/** The planner cannot take this edit. The code is one of bearing-core's. */
export class Refused extends Error {
  constructor(code) {
    super(code);
    this.code = code;
  }
}
const refuse = (code) => { throw new Refused(code); };

/** Between texts that were written apart, as in bearing-core's sync. */
export const DIVIDER = "\n\n---\n\n**Also edited on another device**\n\n";

function isDay(text) {
  if (!/^\d{4}-\d\d-\d\d$/.test(text) || text < "0001") return false;
  const date = parse(text);
  return !Number.isNaN(date.getTime()) && date.toISOString().startsWith(text);
}
const isTime = (text) => /^(([01]\d|2[0-3]):[0-5]\d|24:00)$/.test(text);

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** A schedule of the mutation API as the fields of a task. */
function planned(when, repeat) {
  const { horizon, date = null, end_date = null, start = null, end = null } = when;
  const invalid = () => refuse("invalid_schedule");
  const undated = horizon === "inbox" || horizon === "lifetime";
  if (undated ? date !== null : !isDay(date)) invalid();
  const plan = {
    horizon,
    period_start: undated ? null : startOf(horizon, date),
    scheduled_start: null,
    scheduled_end: null,
    block: null,
    repeat: "off",
  };
  if (horizon !== "day") {
    if (end_date !== null || start !== null || end !== null || (when.repeat ?? "off") !== "off") invalid();
    return plan;
  }
  const last = end_date ?? date;
  if (!isDay(last) || last < date || (start === null) !== (end === null)) invalid();
  if (start !== null && (last !== date || !isTime(start) || !isTime(end) || start >= end)) invalid();
  const repeats = when.repeat ?? (last === date ? repeat : "off");
  if (repeats !== "off" && last !== date) invalid();
  return {
    ...plan,
    scheduled_start: date,
    scheduled_end: last,
    block: start === null ? null : { start, end },
    repeat: repeats,
  };
}

/** Moving a repeating task to another day starts a new day of the month. */
function moved(task, plan) {
  const same = task.period_start === plan.period_start && task.repeat === plan.repeat;
  return { ...task, ...plan, anchor: same ? task.anchor : null };
}

/** Repeat::next. Null past the year 9999. */
export function following(day, repeat, anchor) {
  let next;
  if (repeat === "daily" || repeat === "weekly") {
    next = shift(day, repeat === "daily" ? 1 : 7);
  } else {
    const date = parse(day);
    const month = date.getUTCMonth() + (repeat === "monthly" ? 1 : 12);
    const last = shift(new Date(Date.UTC(date.getUTCFullYear(), month + 1, 1)).toISOString().slice(0, 10), -1);
    next = last.slice(0, 8) + String(Math.min(anchor, Number(last.slice(8)))).padStart(2, "0");
  }
  return /^\d{4}-/.test(next) ? next : null;
}

const clean = (tag) => tag.trim().replace(/^[# \t]+/, "");

function tagged(tags, add = [], remove = []) {
  const key = (tag) => tag.toLowerCase();
  const read = (tag) => {
    if (/[,\u0000-\u001f\u007f-\u009f]/.test(tag) || !clean(tag)) refuse("invalid_patch");
    return clean(tag);
  };
  const removed = new Set(remove.map((tag) => key(read(tag))));
  const result = new Map();
  for (const tag of tags.map(clean)) {
    if (tag && !removed.has(key(tag)) && !result.has(key(tag))) result.set(key(tag), tag);
  }
  for (const tag of add.map(read)) {
    if (removed.has(key(tag))) refuse("invalid_patch");
    if (!result.has(key(tag))) result.set(key(tag), tag);
  }
  if (result.size > 100) refuse("invalid_patch");
  return [...result.values()];
}

/** Notes edited apart keep both texts. */
function merged(mine, base, theirs) {
  if (theirs === base || !theirs.trim()) return mine;
  const texts = theirs.split(DIVIDER);
  if (texts.includes(mine)) return theirs;
  // Someone else's text was added to the one that this edit replaces.
  if (texts.includes(base)) {
    return texts.map((text) => (text === base ? mine : text)).filter((text) => text.trim()).join(DIVIDER);
  }
  if (!mine.trim()) return theirs;
  return mine.split(DIVIDER).includes(theirs) ? mine : [mine, theirs].join(DIVIDER);
}

/** The board and column for { id, column }. No column means the first one. */
function placed(state, wanted) {
  const board = wanted && project(state, wanted.id);
  if (!board) return { project_id: null, column_id: null };
  const column = board.columns.find(({ id }) => id === wanted.column) ?? board.columns[0];
  return { project_id: board.id, column_id: column.id };
}

/**
 * Put `id` where `wanted` has it, as far as its neighbours are still there. The
 * others keep the order they have now.
 */
export function rearranged(current, id, wanted) {
  const rest = current.filter((other) => other !== id);
  const at = wanted.indexOf(id);
  const next = wanted.slice(at + 1).find((other) => rest.includes(other));
  const last = wanted.slice(0, at).reverse().find((other) => rest.includes(other));
  let index = current.indexOf(id);
  if (next !== undefined) index = rest.indexOf(next);
  else if (last !== undefined) index = rest.indexOf(last) + 1;
  rest.splice(index, 0, id);
  return rest;
}

/** Change::Order: the tasks share the places that they have now. */
export function reordered(order, ids) {
  const places = new Set(ids);
  let index = 0;
  return order.map((id) => (places.has(id) ? ids[index++] : id));
}

/** The tasks around the edited one, in their new order. */
const around = (state, { id, change }) => {
  const wanted = new Set(change.order);
  return rearranged(state.order.filter((other) => wanted.has(other)), id, change.order);
};

function placeTask(state, edit) {
  const { id, change } = edit;
  const before = state.tasks.get(id);
  if (change.project && !project(state, change.project.id)) refuse("project_not_found");
  const next = change.project ? { ...before, ...placed(state, change.project) } : before;
  const order = reordered(state.order, around(state, edit));
  const moved = !same(next, before);
  if (!moved && same(order, state.order)) return state;
  // A new map, because views compare it to see whether anything changed.
  return { ...state, order, tasks: new Map(state.tasks).set(id, moved ? next : before) };
}

function deleteTask(state, id) {
  const { parent_id } = state.tasks.get(id);
  const tasks = new Map(state.tasks);
  tasks.delete(id);
  for (const [other, task] of tasks) {
    if (task.parent_id === id) tasks.set(other, { ...task, parent_id: null });
  }
  return counted({ ...state, tasks, order: state.order.filter((other) => other !== id) }, [parent_id]);
}

// ---- Boards ----

/** Change::Layout: cards of a missing column move to the first one. */
export function withColumns(state, id, columns) {
  const tasks = new Map(state.tasks);
  for (const [other, task] of tasks) {
    if (task.project_id === id && !columns.some((column) => column.id === task.column_id)) {
      tasks.set(other, { ...task, column_id: columns[0].id });
    }
  }
  return { ...state, tasks, projects: state.projects.map((board) => (board.id === id ? { ...board, columns } : board)) };
}

/** Favourites first, then by name, as bearing-core lists them. */
const sorted = (boards) => boards.sort((a, b) =>
  b.favourite - a.favourite || (a.name < b.name ? -1 : Number(a.name > b.name)) || Number(a.id) - Number(b.id));

const named = (board, name) => ({ ...board, name });

/** The columns after an edit, or null if it does not change any. */
function columnsAfter(board, change) {
  const { columns } = board;
  const known = columns.some(({ id }) => id === change.column);
  if (!known && change.op !== "add_column" && change.op !== "remove_column") refuse("column_not_found");
  const replace = (fields) => columns.map((column) => (column.id === change.column ? { ...column, ...fields } : column));
  switch (change.op) {
    case "add_column": return known ? null : [...columns, { id: change.column, name: change.name, color: change.color }];
    case "rename_column": return replace({ name: change.name });
    case "color_column": return replace({ color: change.color });
    case "move_column":
      return rearranged(columns.map(({ id }) => id), change.column, change.order)
        .map((id) => columns.find((column) => column.id === id));
    case "remove_column":
      if (!known) return null;
      if (columns.length === 1) refuse("last_column");
      return columns.filter(({ id }) => id !== change.column);
    default: return refuse("invalid_operation");
  }
}

function applyToBoard(state, { id, change }) {
  const before = project(state, id);
  if (change.op === "create_project") {
    if (before) return state;
    const board = { id, name: change.name, favourite: false, revision: "", columns: change.columns };
    return { ...state, projects: sorted([...state.projects, board]) };
  }
  if (change.op === "delete_project") {
    if (!before) return state;
    const tasks = new Map(state.tasks);
    for (const [other, task] of tasks) {
      if (task.project_id === id) tasks.set(other, { ...task, project_id: null, column_id: null });
    }
    return { ...state, tasks, projects: state.projects.filter((board) => board !== before) };
  }
  if (!before) refuse("project_not_found");
  if (change.op === "rename_project") {
    if (before.name === change.name) return state;
    return { ...state, projects: sorted(state.projects.map((board) => (board === before ? named(board, change.name) : board))) };
  }
  const columns = columnsAfter(before, change);
  return columns === null || same(columns, before.columns) ? state : withColumns(state, id, columns);
}

function changed(task, { change, base, day }, state) {
  switch (change.op) {
    case "update_task": {
      const next = { ...task };
      if (change.title !== undefined) next.title = change.title;
      if (change.notes !== undefined) next.notes = merged(change.notes, base.notes, task.notes);
      if (change.add_tags || change.remove_tags) next.tags = tagged(task.tags, change.add_tags, change.remove_tags);
      return next;
    }
    case "set_completion":
      if (task.completed === change.completed) return task;
      return { ...task, completed: change.completed, completed_on: change.completed ? day : null };
    case "set_priority": return { ...task, priority: change.priority };
    case "set_deadline":
      if (change.deadline !== null && !isDay(change.deadline)) refuse("invalid_schedule");
      return { ...task, deadline: change.deadline };
    case "set_schedule": return moved(task, planned(change.schedule, task.repeat));
    case "set_recurrence": {
      const { horizon, period_start, scheduled_start, scheduled_end, block } = task;
      const { repeat } = change;
      if (repeat !== "off" && (horizon !== "day" || scheduled_start !== scheduled_end)) refuse("invalid_schedule");
      return moved(task, { horizon, period_start, scheduled_start, scheduled_end, block, repeat });
    }
    case "assign_task":
      if (change.project && !project(state, change.project.id)) refuse("project_not_found");
      return { ...task, ...placed(state, change.project) };
    case "set_parent": {
      const seen = new Set();
      for (let above = change.parent; above !== null && !seen.has(above); above = state.tasks.get(above).parent_id) {
        if (above === task.id) refuse("invalid_parent");
        if (!state.tasks.has(above)) refuse("task_not_found");
        seen.add(above);
      }
      return { ...task, parent_id: change.parent };
    }
    default: return refuse("invalid_operation");
  }
}

function created(state, { id, change }) {
  return {
    id,
    title: change.title,
    completed: false,
    priority: false,
    ...planned(change.schedule ?? { horizon: "inbox" }, "off"),
    deadline: null,
    // Losing the parent or the board is no reason to lose the task.
    ...placed(state, change.project),
    parent_id: state.tasks.has(change.parent) ? change.parent : null,
    tags: [],
    progress: { completed: 0, total: 0 },
    revision: "",
    anchor: null,
    completed_on: null,
    notes: "",
  };
}

function occurrence(task, id) {
  const day = task.period_start;
  const anchor = task.anchor ?? parse(day).getUTCDate();
  const date = following(day, task.repeat, anchor);
  return date && {
    ...task,
    id,
    completed: false,
    completed_on: null,
    priority: false,
    deadline: null,
    period_start: date,
    scheduled_start: date,
    scheduled_end: date,
    progress: { completed: 0, total: 0 },
    revision: "",
    anchor,
  };
}

/** bearing-core's sync::occurrence_id. Every device gives the next occurrence the same ID. */
export async function occurrenceId(previous, digest) {
  const bytes = await digest(`bearing-occurrence/${previous}`);
  const number = bytes.slice(0, 8).reduce((sum, byte) => (sum << 8n) | BigInt(byte), 0n);
  const first = 1_000_000_000_000_000n;
  return String(first + (number % (BigInt(Number.MAX_SAFE_INTEGER) - first + 1n)));
}

/** The planner after an edit. Applying an edit twice is the same as once. */
export function apply(state, edit) {
  if (edit.board) return applyToBoard(state, edit);
  const { id, change, next } = edit;
  const before = state.tasks.get(id);
  // It is gone, as the person wanted.
  if (change.op === "delete_task" && !before) return state;
  let results;
  if (change.op === "create_task") {
    if (before) return state;
    results = [created(state, edit)];
  } else {
    if (!before) refuse("task_not_found");
    if (change.op === "delete_task") return deleteTask(state, id);
    if (change.op === "place_task") return placeTask(state, edit);
    const after = changed(before, edit, state);
    if (after === before) return state;
    results = [after];
    const repeats = change.op === "set_completion" && after.completed && after.horizon === "day" && after.repeat !== "off";
    const another = repeats && !state.tasks.has(next) && occurrence(after, next);
    if (another) results.push(another);
  }
  const tasks = new Map(state.tasks);
  for (const task of results) tasks.set(task.id, task);
  const added = results.filter((task) => !state.tasks.has(task.id)).map((task) => task.id);
  const result = { ...state, tasks, order: added.length ? [...state.order, ...added] : state.order };
  const counts = change.op === "create_task" || change.op === "set_completion" || change.op === "set_parent";
  return counts ? counted(result, [before?.parent_id, ...results.map((task) => task.parent_id)]) : result;
}

function counted(state, parents) {
  for (const id of new Set(parents)) {
    const parent = state.tasks.get(id);
    if (!parent) continue;
    const steps = all(state).filter((task) => task.parent_id === id);
    const completed = steps.filter((task) => task.completed).length;
    state.tasks.set(id, { ...parent, progress: { completed, total: steps.length } });
  }
  return state;
}

/** The server's copy with the edits on top. One that no longer fits is left out until it is sent. */
export function overlay(copy, edits) {
  return edits.reduce((state, edit) => {
    try {
      return apply(state, edit);
    } catch (error) {
      if (error instanceof Refused) return state;
      throw error;
    }
  }, copy);
}

/** The fields that an edit replaces, and what sync calls them. Booleans and texts need no comparison. */
function replaced(task, change) {
  const pick = (name, ...fields) => ({ name, values: fields.map((field) => task[field]) });
  switch (change.op) {
    case "update_task": return change.title === undefined ? null : pick("title", "title");
    case "set_schedule": {
      const repeat = change.schedule.repeat ? ["repeat"] : [];
      return pick("when", "horizon", "period_start", "scheduled_end", "block", ...repeat);
    }
    case "set_recurrence": return pick("when", "repeat");
    case "set_deadline": return pick("deadline", "deadline");
    case "assign_task": return pick("board", "project_id", "column_id");
    case "place_task": return change.project ? pick("board", "project_id", "column_id") : null;
    case "set_parent": return pick("parent", "parent_id");
    default: return null;
  }
}

function text(value, limit) {
  if (value.includes("\0") || !limit(value)) refuse("invalid_patch");
  return value;
}
const isTitle = (value) => value !== "" && [...value].length <= 1000;
const isName = (value) => value !== "" && [...value].length <= 200;
const isNote = (value) => new TextEncoder().encode(value).length <= 64 * 1024;

/**
 * Check a view's change and turn it into an edit. Returns null if it changes
 * nothing, so that an unchanged field never replaces an edit made elsewhere.
 */
export function draft(state, { task: id, board, base: seen = {}, ...change }, made) {
  if (board !== undefined || change.op === "create_project") return draftForBoard(state, board, change, made);
  if (change.op === "create_task") {
    change.title = text((change.title ?? "").trim(), isTitle);
    const edit = { ...made, change, base: {}, title: change.title };
    apply(state, edit);
    return edit;
  }
  const task = state.tasks.get(id) ?? refuse("task_not_found");
  const edit = { ...made, id, change, base: {}, title: task.title };
  if (change.op === "update_task") {
    if (change.title !== undefined) change.title = text(change.title.trim(), isTitle);
    if (change.notes !== undefined) change.notes = text(change.notes ?? "", isNote);
    for (const field of ["title", "notes"]) {
      const base = seen[field] ?? task[field];
      if (change[field] === base || change[field] === task[field]) delete change[field];
      else if (change[field] !== undefined) edit.base[field] = base;
    }
  } else {
    edit.base.values = replaced(task, change)?.values;
  }
  const after = apply(state, edit);
  return same(after.tasks.get(id), task) && same(after.order, state.order) ? null : edit;
}

/** The desktop does not take a name twice either, whatever its capitals. */
function free(name, others) {
  if (others.some((other) => other.name.toLowerCase() === name.toLowerCase())) refuse("name_taken");
  return name;
}

function draftForBoard(state, id, change, made) {
  const board = project(state, id);
  if (change.name !== undefined) {
    change.name = text(change.name.trim(), isName);
    const others = change.op.endsWith("_project") ? state.projects.filter((other) => other !== board)
      : board?.columns.filter((column) => column.id !== change.column) ?? [];
    free(change.name, others);
  }
  const creates = change.op === "create_project";
  if (!creates && !board) refuse("project_not_found");
  const column = board?.columns.find((column) => column.id === change.column);
  const edit = { ...made, id: creates ? made.id : id, board: true, change, title: (column ?? (change.op === "add_column" ? change : board) ?? change).name };
  edit.base = { values: replacedOnBoard(board, change)?.values };
  return apply(state, edit) === state ? null : edit;
}

/** The value that an edit of a board replaces, and what sync may call it. */
function replacedOnBoard(board, change) {
  const column = board?.columns.find(({ id }) => id === change.column);
  switch (change.op) {
    case "rename_project": return { names: ["name"], values: [board.name] };
    // Sync marks the columns together first and tells them apart later.
    case "rename_column": return { names: ["columns", `col.${change.column}.name`], values: [column?.name] };
    case "color_column": return { names: ["columns", `col.${change.column}.color`], values: [column?.color] };
    default: return null;
  }
}

function prepareForBoard(copy, { id, change, base }) {
  const before = project(copy, id);
  const after = applyToBoard(copy, { id, change });
  if (after === copy) return null;
  if (change.op === "create_project") return { operations: [change], contested: null, lost: null };
  const target = { id, expected_revision: before.revision };
  const now = replacedOnBoard(before, change);
  let contested = now && !same(now.values, base.values) ? now.names : null;
  // Only a later name keeps a board, like between two desktops.
  if (change.op === "delete_project") contested = ["name"];
  let operation = { ...change, project: target };
  if (!change.op.endsWith("_project")) {
    const columns = project(after, id).columns.map(({ id, name, color }) => ({ id, name, color }));
    operation = { op: "set_columns", project: target, columns };
  }
  return { operations: [operation], contested, lost: null };
}

/**
 * What to send for an edit, given the server's latest copy. Returns
 * { operations } with, where it applies,
 *   contested  what sync calls a field that was changed elsewhere since
 *   lost       "parent" or "board" if a new task has to do without it
 * or null if the server already has the edit. Throws `Refused`.
 */
export function prepare(copy, edit) {
  if (edit.board) return prepareForBoard(copy, edit);
  const { id, change, base } = edit;
  const target = (id) => ({ id, expected_revision: copy.tasks.get(id).revision });
  const board = ({ project_id, column_id }) =>
    ({ id: project_id, expected_revision: project(copy, project_id).revision, column_id });
  const result = apply(copy, edit);
  if (result === copy) return null;
  if (change.op === "delete_task") return { operations: [{ ...change, target: target(id) }], contested: CONTENT, lost: null };
  const after = result.tasks.get(id);
  if (change.op === "create_task") {
    const operation = { op: change.op, title: change.title };
    if (change.schedule) operation.schedule = change.schedule;
    if (after.parent_id) operation.parent = target(after.parent_id);
    if (after.project_id) operation.project = board(after);
    const lost = (change.parent && !after.parent_id && "parent") || (change.project && !after.project_id && "board");
    return { operations: [operation], contested: null, lost: lost || null };
  }
  const task = copy.tasks.get(id);
  if (same(after, task) && same(result.order, copy.order)) return null;
  const operation = { ...change, target: target(id) };
  if (change.notes !== undefined) operation.notes = after.notes;
  if (change.parent) operation.parent = target(change.parent);
  if (change.project) operation.project = board(after);
  const now = replaced(task, change);
  const before = change.op === "update_task" ? [base.title] : base.values;
  const contested = now && !same(now.values, before) && !same(now.values, replaced(after, change).values);
  let operations = [operation];
  if (change.op === "place_task") {
    operations = [];
    if (!same(after, task)) operations.push({ op: "assign_task", target: target(id), project: board(after) });
    if (!same(result.order, copy.order)) operations.push({ op: "order_tasks", target: target(id), tasks: around(copy, edit) });
  }
  return { operations, contested: contested ? [now.name] : null, lost: null };
}

// Deleting a task loses to a later edit of any of these elsewhere, so that work
// is kept. Bearing also changes the other fields by itself.
const CONTENT = ["title", "done", "when", "deadline", "notes", "tags", "priority"];

/** What an edit changes or creates. Tasks and boards may have the same ID. */
export const touches = ({ id, board, next }) => (board ? [`board ${id}`] : [id, next].filter(Boolean));

/** What an edit needs to exist. */
export const refersTo = (edit) =>
  [...touches(edit), edit.change.parent, edit.change.project && `board ${edit.change.project.id}`].filter(Boolean);
