// One task, with everything that can be seen and changed about it.
//
// Buttons and lists save at once. Anything typed is a draft until the server
// has it. Drafts outlive this page, a lost connection and a reload.
import { between, children, inline, parse, peers, project, shift, startOf } from "./model.js";
import { step } from "./periods.js";
import { connection, edit, state, subscribe } from "./store.js";
import { act, ask, button, details, element, go, icon, iconButton, leaveDeleted, list, movedTo, replace, toast, unmarked } from "./ui.js";

// ---- Rules, following bearing-core ----

const HORIZONS = { day: "Day", week: "Week", month: "Month", year: "Year", lifetime: "Lifetime" };
const REPEATS = { off: "Off", daily: "Daily", weekly: "Weekly", monthly: "Monthly", yearly: "Yearly" };
const MIDNIGHT = 24 * 60;

const minutes = (time) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3));
const clock = (total) => [Math.floor(total / 60), total % 60].map((part) => String(part).padStart(2, "0")).join(":");

const spans = (task) => task.horizon === "day" && task.scheduled_end !== task.scheduled_start;
/** Only a single day can have a time or repeat. */
export const single = (task) => task.horizon === "day" && !spans(task);
/** An end date excludes both. */
export const canSpan = (task) => task.horizon === "day" && !task.block && task.repeat === "off";

export function periodName(horizon, start, today) {
  const now = startOf(horizon, today);
  if (start === now) return `This ${horizon}`;
  if (start === step(horizon, now, 1)) return `Next ${horizon}`;
  if (horizon === "year") return String(parse(start).getUTCFullYear());
  const format = (options) => new Intl.DateTimeFormat(undefined, { ...options, timeZone: "UTC" });
  // Within a year the month alone is clear.
  const year = Math.abs(between(today, start)) > 300 ? { year: "numeric" } : {};
  if (horizon === "month") return format({ month: "long", ...year }).format(parse(start));
  return format({ day: "numeric", month: "short", ...year }).formatRange(parse(start), parse(shift(start, 6)));
}

/** The same name inside a sentence. */
const inlinePeriod = (...period) => periodName(...period).replace(/^(This|Next) /, (word) => word.toLowerCase());

/** The periods to choose from. The saved one is always among them. */
export function periods(horizon, saved, today) {
  const now = startOf(horizon, today);
  const count = { week: 27, month: 24, year: 10 }[horizon];
  const starts = new Set(Array.from({ length: count }, (_, index) => step(horizon, now, index)));
  starts.add(saved);
  return [...starts].sort().map((start) => [start, periodName(horizon, start, today)]);
}

/** The schedule for another kind of period: the one that holds the planned day, or the current one if that has passed. */
export function placed(horizon, task, today) {
  if (horizon === "inbox" || horizon === "lifetime") return { horizon };
  const from = task.scheduled_start ?? task.period_start;
  return { horizon, date: startOf(horizon, from && from > today ? from : today) };
}

const extras = (task) =>
  [task.block && "time", task.repeat !== "off" && "repeat", spans(task) && "end date"].filter(Boolean);

/** What a task loses when it leaves its day. */
export function lost(task) {
  const parts = extras(task);
  return parts.length ? `. Removed its ${parts.join(" and ")}` : "";
}

/** As on the desktop, a subtask starts one horizon below its parent. */
export function childSchedule(task, today) {
  if (task.horizon === "inbox") return { horizon: "inbox" };
  const names = Object.keys(HORIZONS);
  const horizon = names[Math.max(0, names.indexOf(task.horizon) - 1)];
  const current = task.period_start === null || task.period_start === startOf(task.horizon, today);
  return { horizon, date: current ? today : task.period_start };
}

export const splitTags = (text) => {
  const tags = new Map();
  for (const part of text.split(",")) {
    const tag = part.trim().replace(/^[#\s]+/, "");
    if (tag && !tags.has(tag.toLowerCase())) tags.set(tag.toLowerCase(), tag);
  }
  return [...tags.values()];
};

const checkDate = (text) => (text && text < "1900-01-01" ? "Check the year." : "");

/**
 * What can be typed:
 *   fits(task)          whether the task can have it now
 *   read(task)          the saved text
 *   clean(text, task)   the text as it will be saved
 *   refuse(text, task)  a sentence if it cannot be saved
 *   change(text, task)  the operation that saves it
 *   done(text)          what to say afterwards
 */
export const FIELDS = {
  title: {
    fits: () => true,
    read: (task) => task.title,
    clean: (text) => text.replace(/[\s\0]+/g, " ").trim(),
    refuse: (text) => (!text ? "Enter a title to save." : [...text].length > 1000 ? "The title is too long to save." : ""),
    change: (text) => ({ op: "update_task", title: text }),
    done: () => "Title saved",
  },
  notes: {
    fits: () => true,
    // A text area turns every line break into this one.
    read: (task) => task.notes.replace(/\r\n?/g, "\n"),
    clean: (text) => text.replaceAll("\0", ""),
    refuse: (text) => (new TextEncoder().encode(text).length > 64 * 1024 ? "The notes are too long to save." : ""),
    change: (text) => ({ op: "update_task", notes: text }),
    done: () => "Notes saved",
  },
  date: {
    fits: (task) => task.horizon === "day",
    read: (task) => task.scheduled_start,
    clean: (text, task) => text || task.scheduled_start,
    refuse: checkDate,
    change: (text, task) => ({ op: "set_schedule", schedule: movedTo(task, text) }),
    done: (text) => `Moved to ${inline(text, state().today)}`,
  },
  // "09:00 10:30", or nothing
  time: {
    fits: single,
    read: (task) => (task.block ? `${task.block.start} ${task.block.end}` : ""),
    clean: (text) => text,
    refuse(text) {
      if (!text) return "";
      const [start, end] = text.split(" ");
      if (!start || !end) return "Enter a start and an end.";
      return start < end ? "" : "Choose an end after the start, on the same day.";
    },
    change(text, task) {
      const [start, end] = text.split(" ");
      return { op: "set_schedule", schedule: { horizon: "day", date: task.scheduled_start, ...(text && { start, end }) } };
    },
    done: (text) => (text ? "Time saved" : "Time removed"),
  },
  end: {
    fits: canSpan,
    read: (task) => (spans(task) ? task.scheduled_end : ""),
    clean: (text, task) => (text === task.scheduled_start ? "" : text),
    refuse: (text, task) => (text && text < task.scheduled_start ? "Choose an end date on or after the start." : ""),
    change: (text, task) => ({
      op: "set_schedule",
      schedule: { horizon: "day", date: task.scheduled_start, ...(text && { end_date: text }) },
    }),
    done: (text) => (text ? `Ends ${inline(text, state().today)}` : "End date removed"),
  },
  deadline: {
    fits: () => true,
    read: (task) => task.deadline ?? "",
    clean: (text) => text,
    refuse: checkDate,
    change: (text) => ({ op: "set_deadline", deadline: text || null }),
    done: (text) => (text ? `Due ${inline(text, state().today)}` : "Deadline removed"),
  },
};

// ---- Drafts ----

const STORED = "bearing-task ";
const PAUSE = 2000;
const AGAIN = 20_000;

// "id field" → { base, text, trouble, sent, tried }. `base` is the saved text
// that the draft replaces, so that a change made elsewhere is noticed.
// `trouble` is "failed", "conflict" or a sentence that says what is wrong.
const drafts = new Map();
const replaced = new Map(); // What an Undo would bring back.
const slot = (id, name) => `${id} ${name}`;

function keep(key, draft) {
  drafts.set(key, draft);
  try {
    localStorage.setItem(STORED + key, JSON.stringify({ base: draft.base, text: draft.text }));
  } catch { /* Private windows may refuse. The draft is still in this page. */ }
}

function drop(key) {
  drafts.delete(key);
  try {
    localStorage.removeItem(STORED + key);
  } catch { /* As above. */ }
}

/** The draft, or null once there is nothing left to save. */
function pending(id, name) {
  const key = slot(id, name);
  const draft = drafts.get(key);
  const task = state().tasks.get(id);
  if (!draft || !task) return draft ?? null;
  const field = FIELDS[name];
  const saved = field.fits(task) ? field.read(task) : null;
  if (saved === null || field.clean(draft.text, task) === field.clean(saved, task)) {
    drop(key);
    return null;
  }
  if (draft.sent === saved) draft.base = saved;
  return draft;
}

// One change at a time, because each needs the revision that the last one made.
let queue = Promise.resolve();
const enqueue = (work) => (queue = queue.then(work, work));
let redraw = () => {};

function send(id, name, quiet = false) {
  return enqueue(async () => {
    const field = FIELDS[name];
    // Another field may have changed elsewhere, so a refusal deserves a second try.
    for (const last of [false, true]) {
      const draft = pending(id, name);
      if (!draft) break;
      const task = state().tasks.get(id);
      if (!task) {
        draft.trouble = "failed";
        break;
      }
      const text = field.clean(draft.text, task);
      const before = field.read(task);
      draft.trouble = field.refuse(text, task) || (draft.base === before ? "" : "conflict");
      if (draft.trouble) break;
      draft.sent = text;
      draft.tried = Date.now();
      // Whatever arrives from now on is merged by the outbox, not asked about here.
      const base = { title: task.title, notes: task.notes };
      const result = await edit({ ...field.change(text, task), task: id, base });
      if (result.ok) {
        replaced.set(slot(id, name), before);
        pending(id, name);
        toast(field.done(text), result.undo);
        break;
      }
      if (last || connection() !== "ready") {
        draft.trouble = "failed";
        // Without a connection, the next answer is the time to try again.
        if (connection() !== "ready") draft.tried = 0;
        if (!quiet) toast(`Not saved yet: “${task.title}”`);
        break;
      }
    }
    redraw();
  });
}

try {
  for (const key of Object.keys(localStorage).filter((key) => key.startsWith(STORED))) {
    drafts.set(key.slice(STORED.length), { ...JSON.parse(localStorage.getItem(key)), trouble: "failed" });
  }
} catch { /* As above. */ }

subscribe(() => {
  if (connection() !== "ready") return;
  for (const [key, draft] of drafts) {
    const [id, name] = key.split(" ");
    const due = Date.now() - (draft.tried ?? 0) > AGAIN;
    if (draft.trouble === "failed" && due && name in FIELDS && state().tasks.has(id)) {
      draft.tried = Date.now();
      send(id, name, true);
    }
  }
});

// ---- Going back ----

// Each history entry remembers how many pages of this visit came before it.
let depth = 0;
function arrive(next) {
  depth = history.state?.depth ?? next;
  history.replaceState({ depth }, "");
}
if (globalThis.history) {
  arrive(0);
  window.addEventListener("hashchange", () => arrive(depth + 1));
}
const back = () => (depth ? history.back() : go("day"));

// ---- Parts of the page ----

function labelled(name, text, ...nodes) {
  const label = element("label", "", text);
  label.htmlFor = nodes[0].id = `task-${name}`;
  return element("div", "field", label, ...nodes);
}

/** A text area that is as tall as its text. */
function growing(rows) {
  const area = element("textarea");
  area.rows = rows;
  const box = element("div", "growing", area);
  const fit = () => { box.dataset.text = area.value; };
  area.addEventListener("input", fit);
  return { area, box, fit };
}

function dateInput() {
  const input = element("input");
  input.type = "date";
  input.max = "9999-12-31";
  return input;
}

/** A list that saves when something is chosen. */
function chooser(pick) {
  const select = element("select");
  let choosing = false;
  let drawn = "";
  for (const type of ["pointerdown", "keydown"]) select.addEventListener(type, () => { choosing = true; });
  select.addEventListener("blur", () => { choosing = false; });
  select.addEventListener("change", () => {
    choosing = false;
    pick(select.value);
  });
  return {
    select,
    update(options, value) {
      if (choosing) return;
      if (drawn !== JSON.stringify(options)) {
        drawn = JSON.stringify(options);
        select.replaceChildren(...options.map(([value, label]) => new Option(label, value)));
      }
      select.value = value;
    },
  };
}

/**
 * Connect inputs to a draft. `box` holds the inputs, `get` and `set` turn them
 * into one text and back.
 */
function typed(id, name, box, inputs, get, set) {
  const field = FIELDS[name];
  const key = slot(id, name);
  const trouble = element("div", "trouble");
  trouble.setAttribute("role", "status");
  let shown = null; // The saved text that the inputs were filled from.
  let timer = 0;
  let drawn = "";

  const flush = () => {
    clearTimeout(timer);
    timer = 0;
    if (drafts.has(key)) send(id, name);
  };
  const fill = (saved) => {
    set(saved);
    shown = saved;
  };
  const discard = () => {
    clearTimeout(timer);
    drop(key);
    fill(field.read(state().tasks.get(id)));
    redraw();
  };
  const change = () => {
    const draft = drafts.get(key) ?? { base: shown };
    draft.text = get();
    draft.trouble = "";
    keep(key, draft);
    explain(null);
    clearTimeout(timer);
    timer = setTimeout(flush, PAUSE);
  };
  box.addEventListener("input", change);
  box.addEventListener("focusout", (event) => {
    if (inputs.includes(event.relatedTarget)) return;
    flush();
    redraw();
  });

  function explain(draft, saved) {
    const about = draft?.trouble ? `${draft.trouble} ${saved}` : "";
    if (about === drawn) return;
    drawn = about;
    if (!about) return trouble.replaceChildren();
    if (draft.trouble === "conflict") {
      const mine = () => {
        draft.base = field.read(state().tasks.get(id));
        send(id, name);
      };
      const other = element("details", "", element("summary", "", "Show the other version"), element("p", "other", saved || "Empty"));
      trouble.replaceChildren(element("p", "error", "This was changed elsewhere while you were editing."), other,
        element("div", "answers", button("", "Keep mine", mine), button("", "Use the other", discard)));
    } else {
      const failed = draft.trouble === "failed";
      trouble.replaceChildren(element("p", "error", failed ? "Not saved yet." : draft.trouble),
        element("div", "answers", failed ? button("", "Try again", () => send(id, name)) : null, button("", "Discard", discard)));
    }
  }

  return {
    trouble,
    flush,
    /** Empty the field as if its text was deleted. */
    clear() {
      set("");
      change();
      flush();
    },
    update(task) {
      if (!field.fits(task)) {
        drop(key);
        explain(null);
        return;
      }
      const draft = pending(id, name);
      const saved = field.read(task);
      explain(draft, saved);
      if (draft) {
        if (shown === null) set(draft.text);
        shown ??= draft.base;
        return;
      }
      const same = shown !== null && field.clean(get(), task) === field.clean(saved, task);
      if (same) shown = saved;
      const editing = inputs.includes(document.activeElement) && shown !== null;
      if (!editing || (!same && replaced.get(key) === saved)) {
        if (get() !== saved) set(saved);
        shown = saved;
      }
    },
  };
}

// A field that is being edited stays, even if the task no longer has it.
function display(node, visible) {
  const editing = node.contains(document.activeElement) && document.activeElement.matches("input, select, textarea");
  if (visible || !editing) node.hidden = !visible;
}

// ---- The page ----

const DAYS = [
  ["Today", (today) => today],
  ["Tomorrow", (today) => shift(today, 1)],
  ["Next Monday", (today) => shift(startOf("week", today), 7)],
];
const undated = (task) => (task.project_id === null ? "Backlog" : "No date");
const find = (params) => state().tasks.get(params[0]);

function mount(container, [id]) {
  const typing = {};
  const flush = () => Object.values(typing).forEach((field) => field.flush());

  // Save what was typed first, since the change may be based on it.
  function save(build, message) {
    flush();
    return enqueue(() => {
      const task = find([id]);
      return task ? act({ ...build(task), task: id }, message(task)) : toast("This task is gone.");
    });
  }
  function plan(build, message) {
    // This choice replaces a day that is still being typed.
    drop(slot(id, "date"));
    save((task) => ({ op: "set_schedule", schedule: build(task) }), message);
  }

  async function remove() {
    const { title } = find([id]);
    const steps = children(state(), id).length;
    const sure = await ask({
      title: `Delete “${title}”?`,
      text: `It moves to the Trash of the desktop app.${steps ? " Linked steps will keep their dates and become independent." : ""}`,
      action: "Delete task",
    });
    if (!sure) return;
    // Save what was typed first, so that bringing the task back brings it too.
    flush();
    await enqueue(async () => {
      if (!find([id])) return;
      const result = await act({ op: "delete_task", task: id }, `Deleted “${title}”`);
      if (!result.ok) return;
      for (const name of [...Object.keys(FIELDS), "tag"]) drop(slot(id, name));
      if (redraw !== update) return;
      leaveDeleted(id);
      back();
    });
  }

  const parent = element("a", "parent");

  // Title, completion and star
  const check = button("check", element("span", "", icon("check")), () => {
    const completed = check.getAttribute("aria-checked") !== "true";
    save(() => ({ op: "set_completion", completed }), (task) => `${completed ? "Completed" : "Reopened"} “${task.title}”`);
  });
  check.setAttribute("role", "checkbox");
  check.setAttribute("aria-label", "Completed");
  const star = iconButton("star", "Priority", () => {
    const priority = star.getAttribute("aria-pressed") !== "true";
    save(() => ({ op: "set_priority", priority }), () => (priority ? "Marked as priority" : "Removed priority"));
  }, "square plain");
  const title = growing(1);
  title.area.id = "task-title";
  title.area.setAttribute("aria-label", "Title");
  title.area.placeholder = "Task title";
  title.area.enterKeyHint = "done";
  title.area.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    title.area.blur();
  });
  typing.title = typed(id, "title", title.box, [title.area], () => title.area.value, (text) => {
    title.area.value = text;
    title.fit();
  });

  // When
  const days = DAYS.map(([label, on]) => {
    const choice = button("", label, () => {
      const date = on(state().today);
      if (choice.getAttribute("aria-pressed") !== "true") {
        plan((task) => movedTo(task, date), () => `Moved to ${inline(date, state().today)}`);
      }
    });
    return choice;
  });
  const setHorizon = (horizon) =>
    plan((task) => placed(horizon, task, state().today), (task) => {
      const { today } = state();
      const { date } = placed(horizon, task, today);
      if (horizon === "day") return `Moved to ${inline(date, today)}`;
      if (horizon === "inbox" && task.project_id !== null) return `Removed its ${["date", ...extras(task)].join(", ")}`;
      const name = { inbox: "Backlog", lifetime: "Lifetime" }[horizon] ?? inlinePeriod(horizon, date, today);
      return `Moved to ${name}${lost(task)}`;
    });
  const later = button("", "Backlog", () => {
    if (later.getAttribute("aria-pressed") !== "true") setHorizon("inbox");
  });
  const horizon = chooser(setHorizon);
  const period = chooser((date) =>
    plan((task) => ({ horizon: task.horizon, date }), (task) =>
      `Moved to ${inlinePeriod(task.horizon, date, state().today)}`));
  const periodField = labelled("period", "Week", period.select);

  const single = (name, label) => {
    const input = dateInput();
    const field = labelled(name, label, input);
    typing[name] = typed(id, name, field, [input], () => input.value, (text) => { input.value = text; });
    return { input, field };
  };
  // The button works with the keyboard too, but only then should the field get
  // the focus, because a phone would open its picker.
  const remover = (name, label, input) => iconButton("close", label, (event) => {
    typing[name].clear();
    if (event.detail === 0) input.focus();
  }, "square plain");

  const date = single("date", "Day");
  const end = single("end", "End date");
  const noEnd = remover("end", "Remove end date", end.input);

  // A time field cannot hold 24:00, so an end at midnight shows as 00:00.
  const [starts, ends] = [element("input"), element("input")];
  starts.type = ends.type = "time";
  let length = 60;
  const time = element("div", "line", labelled("starts", "Starts", starts), labelled("ends", "Ends", ends));
  const readTime = () => {
    const until = ends.value === "00:00" ? "24:00" : ends.value;
    return starts.value || until ? `${starts.value} ${until}` : "";
  };
  starts.addEventListener("input", () => {
    if (starts.value) ends.value = clock(Math.min(MIDNIGHT, minutes(starts.value) + length)).replace("24:00", "00:00");
  });
  ends.addEventListener("input", () => {
    const [from, to] = readTime().split(" ");
    if (from && to && from < to) length = minutes(to) - minutes(from);
  });
  typing.time = typed(id, "time", time, [starts, ends], readTime, (text) => {
    const [from = "", to = ""] = text.split(" ");
    starts.value = from;
    ends.value = to.replace("24:00", "00:00");
    length = to ? minutes(to) - minutes(from) : 60;
  });
  const noTime = remover("time", "Remove time", starts);
  time.append(noTime);

  const repeat = chooser((value) =>
    save(() => ({ op: "set_recurrence", repeat: value }), () => (value === "off" ? "No longer repeats" : `Repeats ${value}`)));
  const repeatField = labelled("repeat", "Repeat", repeat.select);
  const more = element("div", "line", repeatField, end.field, noEnd);
  const hint = element("p", "muted hint");

  const deadline = single("deadline", "Deadline");
  const noDeadline = remover("deadline", "Remove deadline", deadline.input);

  // Board and column
  const board = chooser((value) =>
    save(() => ({ op: "assign_task", project: value ? { id: value, column: null } : null }), () =>
      (value ? `Moved to ${project(state(), value)?.name}` : "Removed from its board")));
  const column = chooser((value) =>
    save((task) => ({ op: "assign_task", project: { id: task.project_id, column: value } }), (task) =>
      `Moved to ${project(state(), task.project_id)?.columns.find((one) => one.id === value)?.name}`));
  const columnField = labelled("column", "Column", column.select);

  // Tags
  const tags = unmarked("tags");
  const tag = element("input");
  const known = element("datalist");
  known.id = "task-known-tags";
  tag.setAttribute("list", known.id);
  tag.placeholder = "Add a tag";
  tag.autocapitalize = "off";
  tag.enterKeyHint = "done";
  const tagKey = slot(id, "tag");
  tag.value = drafts.get(tagKey)?.text ?? "";
  tag.addEventListener("input", () => (tag.value.trim() ? keep(tagKey, { text: tag.value }) : drop(tagKey)));
  async function addTags() {
    const text = tag.value;
    const add_tags = splitTags(text);
    tag.value = "";
    if (!add_tags.length) return drop(tagKey);
    const result = await save(() => ({ op: "update_task", add_tags }), () => `Added ${add_tags.map((one) => `#${one}`).join(", ")}`);
    if (result?.ok) {
      if (!tag.value) drop(tagKey);
    } else if (!tag.value) {
      tag.value = text;
      keep(tagKey, { text });
    }
  }
  tag.addEventListener("blur", addTags);
  tag.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    addTags();
  });

  // Subtasks and notes
  const count = element("span", "muted");
  const steps = element("div");
  const notes = growing(5);
  notes.area.placeholder = "Add context, links or next steps…";
  typing.notes = typed(id, "notes", notes.box, [notes.area], () => notes.area.value, (text) => {
    notes.area.value = text;
    notes.fit();
  });
  const notesLabel = element("label", "", "Notes");
  notesLabel.htmlFor = notes.area.id = "task-notes";

  const page = element("div", "page",
    parent,
    element("div", "heading", check, title.box, star),
    typing.title.trouble,
    element("section", "",
      element("div", "choices", ...days, later),
      element("div", "line", labelled("horizon", "When", horizon.select), date.field, periodField),
      typing.date.trouble, time, typing.time.trouble, more, typing.end.trouble, hint),
    element("section", "",
      element("div", "line", deadline.field, noDeadline), typing.deadline.trouble,
      element("div", "line", labelled("board", "Board", board.select), columnField)),
    element("section", "", labelled("tag", "Tags", tag), known, tags),
    element("section", "", element("h2", "", "Subtasks ", count), steps),
    element("section", "", element("h2", "", notesLabel), notes.box, typing.notes.trouble),
    button("danger", "Delete task", remove));
  const gone = element("div", "gone");
  container.append(page, gone);

  function showGone() {
    const texts = ["title", "notes"].filter((name) => drafts.get(slot(id, name))?.text);
    const rest = texts.flatMap((name) => {
      const text = element("textarea");
      text.value = drafts.get(slot(id, name)).text;
      text.readOnly = true;
      text.rows = name === "title" ? 2 : 8;
      return labelled(`unsaved-${name}`, `Unsaved ${name}`, text);
    });
    const discard = button("", "Discard", () => {
      for (const name of [...Object.keys(FIELDS), "tag"]) drop(slot(id, name));
      showGone();
    });
    gone.replaceChildren(element("p", "muted empty", "This task is gone. It may have been deleted, or its board archived."),
      ...rest, texts.length ? discard : "");
  }

  function update() {
    const task = find([id]);
    if (!task !== page.hidden || (!task && !gone.hasChildNodes())) {
      page.hidden = !task;
      gone.replaceChildren();
      if (!task) showGone();
    }
    if (!task) return;
    const { today, projects } = state();
    const inDay = task.horizon === "day";
    const inPeriod = task.horizon in HORIZONS && !inDay && task.horizon !== "lifetime";

    const above = task.parent_id && find([task.parent_id]);
    parent.hidden = !above;
    if (above) {
      parent.href = `#/task/${above.id}`;
      parent.replaceChildren(element("span", "muted", "Parent goal"), element("span", "name", above.title));
    }
    check.setAttribute("aria-checked", String(task.completed));
    title.box.classList.toggle("done", task.completed);
    star.setAttribute("aria-pressed", String(task.priority));

    for (const [index, [, on]] of DAYS.entries()) {
      const day = on(today);
      days[index].setAttribute("aria-pressed", String(task.scheduled_start === day));
      // On a Sunday, tomorrow is the next Monday.
      days[index].hidden = DAYS.findIndex(([, other]) => other(today) === day) < index;
    }
    later.textContent = undated(task);
    later.setAttribute("aria-pressed", String(task.horizon === "inbox"));
    horizon.update([...Object.entries(HORIZONS), ["inbox", undated(task)]], task.horizon);
    display(date.field, inDay);
    display(periodField, inPeriod);
    if (inPeriod) {
      periodField.firstChild.textContent = HORIZONS[task.horizon];
      period.update(periods(task.horizon, task.period_start, today), task.period_start);
    }

    const alone = FIELDS.time.fits(task);
    display(time, alone);
    noTime.hidden = !task.block;
    display(repeatField, alone);
    repeat.update(Object.entries(REPEATS), task.repeat);
    display(end.field, canSpan(task));
    end.input.min = task.scheduled_start ?? "";
    noEnd.hidden = !spans(task);
    more.hidden = [...more.children].every((node) => node.hidden);
    hint.textContent = !inDay ? "" : !alone ? "Remove the end date to add a time or repeat."
      : canSpan(task) ? "" : `Remove the ${extras(task).join(" and ")} to add an end date.`;
    noDeadline.hidden = !task.deadline;
    const late = !task.completed && task.deadline !== null && task.deadline < today;
    deadline.field.firstChild.textContent = late ? "Deadline, overdue" : "Deadline";
    deadline.field.classList.toggle("late", late);

    const on = project(state(), task.project_id);
    board.update([["", "No board"], ...projects.map((one) => [one.id, one.name])], on?.id ?? "");
    display(columnField, Boolean(on?.columns.length));
    if (on) column.update(on.columns.map((one) => [one.id, one.name]), task.column_id ?? on.columns[0]?.id);

    replace(tags, ...task.tags.map((name) => {
      const remove = button("", element("span", "", `#${name}`), () =>
        save(() => ({ op: "update_task", remove_tags: [name] }), () => `Removed #${name}`));
      remove.append(icon("close"));
      remove.setAttribute("aria-label", `Remove tag ${name}`);
      remove.dataset.key = `tag ${name}`;
      return element("li", "", remove);
    }));
    const others = [...new Set([...state().tasks.values()].flatMap((one) => one.tags))].filter((name) => !task.tags.includes(name)).sort();
    if (known.dataset.tags !== others.join()) {
      known.dataset.tags = others.join();
      known.replaceChildren(...others.map((name) => new Option(name, name)));
    }

    const below = children(state(), id);
    count.textContent = below.length ? `${below.filter((one) => one.completed).length} of ${below.length}` : "";
    replace(steps, below.length ? list(below, { dated: true, board: false, among: (task) => peers(children(state(), id), task, false) }) : element("p", "muted", "No subtasks yet."));

    for (const field of Object.values(typing)) field.update(task);
  }

  // A phone may close a page that is in the background.
  const hide = () => { if (document.visibilityState === "hidden") flush(); };
  document.addEventListener("visibilitychange", hide);
  redraw = update;
  return {
    update,
    unmount() {
      document.removeEventListener("visibilitychange", hide);
      redraw = () => {};
      flush();
      if (tag.value && find([id])) addTags();
    },
  };
}

export const task = {
  pages: true,
  title: () => "Task",
  subtitle(params) {
    const task = find(params);
    if (!task) return "";
    const { today } = state();
    if (task.completed) return task.completed_on ? `Completed ${inline(task.completed_on, today)}` : "Completed";
    const when = task.horizon === "day" ? "" : task.horizon === "inbox" ? undated(task)
      : task.horizon === "lifetime" ? "Lifetime" : periodName(task.horizon, task.period_start, today);
    return [when, details(task, { dated: true, board: false })].filter(Boolean).join(" · ");
  },
  tools: () => [button("quiet", "Back", back)],
  capture(params) {
    const task = find(params);
    return task ? { label: "subtasks", change: { parent: task.id, schedule: childSchedule(task, state().today) } } : null;
  },
  mount,
};
