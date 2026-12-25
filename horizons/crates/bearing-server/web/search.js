// Finding any task. The query language is that of service/search.rs.
import { all, doneOn, overdue, project, scheduledOn } from "./model.js";
import { period } from "./boards.js";
import { state } from "./store.js";
import { $, button, element, replace, row } from "./ui.js";

const LIMIT = 100;

const isDate = (text) => {
  const date = new Date(`${text}T00:00:00Z`);
  return !Number.isNaN(date.getTime()) && date.toISOString().startsWith(text);
};

/** Filters::parse. Words that are not filters are searched for. */
export function parseQuery(raw) {
  const filters = { text: "", done: null, starred: false, date: "", boards: [] };
  const words = [];
  for (const term of raw.toLowerCase().split(/\s+/).filter(Boolean)) {
    if (term === "is:open") filters.done = false;
    else if (term === "is:done") filters.done = true;
    else if (term === "is:starred") filters.starred = true;
    else if (term.startsWith("board:") && term.length > 6) filters.boards.push(term.slice(6));
    else if (term.startsWith("when:") && term.length > 5) filters.date = term.slice(5);
    else words.push(term);
  }
  filters.text = words.join(" ");
  // chrono also reads a month or day of one digit.
  const parts = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(filters.date);
  if (parts) filters.date = [parts[1], parts[2].padStart(2, "0"), parts[3].padStart(2, "0")].join("-");
  return filters;
}

function matchesDate(task, date, today) {
  if (!date) return true;
  const next = [task.scheduled_start, task.deadline].filter(Boolean).sort()[0] ?? null;
  if (date === "overdue") return overdue(task, today);
  if (date === "upcoming") return next !== null && next > today;
  // Like the desktop, "today" includes open work from earlier days.
  if (date === "today") return task.completed ? doneOn(task, today) : next !== null && next <= today;
  return isDate(date) && (task.deadline === date || scheduledOn(task, date));
}

const TAG_START = /[\p{Alphabetic}\p{N}_-]$/u;
const TAG_END = /^[\p{Alphabetic}\p{N}_-]/u;

/** Whether a text holds a "#tag" that is not part of a longer one. */
function holdsTag(text, tag) {
  for (let at = text.indexOf(tag); at !== -1; at = text.indexOf(tag, at + tag.length)) {
    if (!TAG_START.test(text.slice(Math.max(0, at - 2), at)) && !TAG_END.test(text.slice(at + tag.length, at + tag.length + 2))) return true;
  }
  return false;
}

// A changed task is a new object, so its lower-case text can be kept with it.
const lowered = new WeakMap();
function lower(task) {
  let text = lowered.get(task);
  if (!text) {
    const tags = task.tags.map((tag) => tag.toLowerCase());
    text = { title: task.title.toLowerCase(), notes: task.notes.toLowerCase(), tags, joined: tags.join(", ") };
    lowered.set(task, text);
  }
  return text;
}

/**
 * Filters::accepts. Each word may match a different field, and "#work" needs a
 * whole tag. Unlike the desktop, a plain word also matches the board's name.
 */
export function accepts(filters, task, today, board = "") {
  if (filters.done !== null && filters.done !== task.completed) return false;
  if (filters.starred && !task.priority) return false;
  const name = board.toLowerCase();
  if (!filters.boards.every((part) => name.includes(part))) return false;
  if (!matchesDate(task, filters.date, today)) return false;
  if (!filters.text) return true;
  const { title, notes, tags, joined } = lower(task);
  // A tag may have several words.
  if (filters.text.startsWith("#") && tags.includes(filters.text.slice(1))) return true;
  return filters.text.split(" ").every((term) => {
    if (term.startsWith("#") && term.length > 1) {
      return tags.includes(term.slice(1)) || holdsTag(title, term) || holdsTag(notes, term);
    }
    return title.includes(term) || notes.includes(term) || joined.includes(term) || name.includes(term);
  });
}

/** All matches, open tasks first, each part in board order. */
export function find(raw, tasks, projects, today) {
  const filters = parseQuery(raw);
  const names = new Map(projects.map((board) => [board.id, board.name]));
  const found = tasks.filter((task) => accepts(filters, task, today, names.get(task.project_id)));
  return [...found.filter((task) => !task.completed), ...found.filter((task) => task.completed)];
}

export const FILTERS = [
  ["Open", "is:open"],
  ["Done", "is:done"],
  ["Starred", "is:starred"],
  ["Today", "when:today"],
  ["Overdue", "when:overdue"],
  ["Upcoming", "when:upcoming"],
];

const words = (raw) => raw.split(/\s+/).filter(Boolean);
export const uses = (raw, token) => words(raw).some((word) => word.toLowerCase() === token);

/** Add or remove a filter. Only one date, and one of open and done, can apply. */
export function toggled(raw, token) {
  const kept = words(raw).filter((word) => {
    const term = word.toLowerCase();
    return !(term === token
      || (token.startsWith("when:") && term.startsWith("when:"))
      || (/^is:(open|done)$/.test(token) && /^is:(open|done)$/.test(term)));
  });
  return (uses(raw, token) ? kept : [...kept, token]).join(" ");
}

/** Every tag once, in the spelling that comes first. */
export function tagsOf(tasks) {
  const tags = new Map();
  for (const task of tasks) {
    for (const tag of task.tags) if (!tags.has(tag.toLowerCase())) tags.set(tag.toLowerCase(), tag);
  }
  return [...tags.keys()].sort().map((key) => tags.get(key));
}

export function summary(count) {
  if (!count) return "No matching tasks. Try a shorter search or remove a filter.";
  if (count > LIMIT) return `Showing ${LIMIT} of ${count}. Refine your search.`;
  return count === 1 ? "1 match" : `${count} matches`;
}

/** A row that also says what else can have matched. */
function result(task) {
  const { tasks, today } = state();
  const more = [period(task, today)];
  const parent = tasks.get(task.parent_id);
  if (parent) more.push(`Under ${parent.title}`);
  more.push(...task.tags.map((tag) => `#${tag}`));
  const text = more.filter(Boolean).join(" · ");
  const item = row(task, { dated: true });
  if (text) item.querySelector(".body").append(element("span", "detail", text));
  return item;
}

// Kept while a result is open.
let query = "";
let scrolled = 0;

export const search = {
  title: () => "Search",
  capture: () => null,
  mount(container) {
    const field = element("input");
    field.type = "search";
    field.id = "search-text";
    field.value = query;
    field.autocomplete = "off";
    field.enterKeyHint = "search";
    field.spellcheck = false;
    field.setAttribute("autocapitalize", "off");
    field.setAttribute("aria-describedby", "search-hint");
    const label = element("label", "hidden-label", "Search all tasks");
    label.htmlFor = field.id;
    const form = element("form", "", label, field);
    form.setAttribute("role", "search");
    const filters = element("div", "chips", ...FILTERS.map(([name, token]) => {
      const chip = button("", name, () => set(toggled(field.value, token)));
      chip.dataset.token = token;
      return chip;
    }));
    filters.setAttribute("role", "group");
    filters.setAttribute("aria-label", "Filters");
    const hint = element("p", "muted hint", "Try #work, board:design or when:2027-01-15");
    hint.id = "search-hint";
    const tags = element("div", "chips tags");
    tags.setAttribute("role", "group");
    tags.setAttribute("aria-label", "Tags");
    const count = element("p", "muted count");
    count.setAttribute("role", "status");
    const results = element("ul", "tasks");
    container.append(form, filters, hint, tags, count, results,
      button("quiet leave", "Sign out", () => $("sign-out").click()));

    let shown = null;
    function render() {
      const { tasks, projects, today } = state();
      const text = query.trim();
      if (shown?.tasks === tasks && shown.projects === projects && shown.today === today && shown.text === text) return;
      shown = { tasks, projects, today, text };
      for (const chip of filters.children) chip.setAttribute("aria-pressed", String(uses(text, chip.dataset.token)));
      const found = text ? find(text, all(state()), projects, today) : [];
      count.textContent = text ? summary(found.length) : "";
      results.hidden = !found.length;
      replace(results, ...found.slice(0, LIMIT).map(result));
      const names = text ? [] : tagsOf(tasks.values());
      tags.hidden = !names.length;
      replace(tags, ...names.map((name) => {
        const chip = button("", `#${name}`, () => set(`#${name}`));
        chip.dataset.key = `tag ${name}`;
        return chip;
      }));
    }

    function set(text) {
      field.value = query = text; // Without focus, which would open a phone's keyboard.
      render();
    }
    field.addEventListener("input", () => {
      query = field.value;
      render();
    });
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      field.blur(); // Puts a phone's keyboard away.
    });

    let first = true;
    return {
      update() {
        render();
        if (first) window.scrollTo(0, scrolled);
        first = false;
      },
      unmount() { scrolled = window.scrollY; },
    };
  },
};
