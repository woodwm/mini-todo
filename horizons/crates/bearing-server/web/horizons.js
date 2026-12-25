// The five levels of the plan: a day, a week, a month, a year and a lifetime.
// A phone shows one level at a time and a wide window shows all of them.
// The level marked under the lists is the one the capture bar adds to.
import { isDay, shiftMonths } from "./calendar.js";
import { all, backlog, overdue, parse, scheduledOn, shift, short, startOf } from "./model.js";
import { state } from "./store.js";
import { $, act, button, element, icon, iconButton, list, replace } from "./ui.js";

export const LEVELS = ["day", "week", "month", "year", "lifetime"];
const NAMES = { day: "Day", week: "Week", month: "Month", year: "Year", lifetime: "Lifetime" };
// The titles that the desktop gives to the last, the current and the next period.
const NEAR = {
  day: ["Yesterday", "Today", "Tomorrow"],
  week: ["Last week", "This week", "Next week"],
  month: ["Last month", "This month", "Next month"],
  year: ["Last year", "This year", "Next year"],
};

/** The start of a later or earlier period. */
export function step(level, start, count) {
  switch (level) {
    case "day": return shift(start, count);
    case "week": return shift(start, 7 * count);
    case "month": return shiftMonths(start, count);
    case "year": return shiftMonths(start, 12 * count);
    default: return null;
  }
}

/** "This week", "Next week", or only "Week" for one further away. */
export function heading(level, start, today) {
  if (level === "lifetime") return NAMES.lifetime;
  const current = startOf(level, today);
  const near = [-1, 0, 1].findIndex((count) => step(level, current, count) === start);
  return near < 0 ? NAMES[level] : NEAR[level][near];
}

/** The dates of a period, with the year unless it is this year. */
export function dates(level, start, today) {
  if (level === "lifetime") return "Any time";
  if (level === "year") return start.slice(0, 4);
  const last = level === "week" ? shift(start, 6) : start;
  const year = start.slice(0, 4) !== today.slice(0, 4) || last.slice(0, 4) !== today.slice(0, 4);
  if (level === "day" && !year) return short(start);
  const options = { timeZone: "UTC", month: "short", ...(level !== "month" && { day: "numeric" }), ...(year && { year: "numeric" }) };
  if (level === "day") options.weekday = "short";
  if (level === "month") options.month = "long";
  const format = new Intl.DateTimeFormat(undefined, options);
  return level === "week" ? format.formatRange(parse(start), parse(last)) : format.format(parse(start));
}

/** The period inside a sentence: "this week", or its dates. */
export function inSentence(level, start, today) {
  const name = heading(level, start, today);
  return name === NAMES[level] && level !== "lifetime" ? dates(level, start, today) : name.toLowerCase();
}

/** Placement::shows: what a column of the desktop's overview holds, finished
 *  tasks included. A deadline alone does not put a task in a column. */
export function tasksOf(state, level, start) {
  if (level !== "day") return all(state).filter((task) => task.horizon === level && task.period_start === start);
  // Timed tasks follow the clock. The others keep their order.
  const time = (task) => (task.block ? task.block.start + task.block.end : "99");
  return all(state).filter((task) => scheduledOn(task, start)).sort((a, b) => time(a).localeCompare(time(b)));
}

/** Unfinished goals of earlier weeks, months or years. Days that passed are in Backlog. */
export function earlier(state, level) {
  if (level === "day" || level === "lifetime") return [];
  const current = startOf(level, state.today);
  return all(state).filter((task) => task.horizon === level && !task.completed && task.period_start < current);
}

/** The other periods a task can move to: the current ones, and those on show. */
export function destinations(task, today, shown = {}) {
  return LEVELS.slice(1).flatMap((level) => {
    const current = startOf(level, today);
    return [...new Set([current, shown[level] ?? current])]
      .filter((start) => task.horizon !== level || task.period_start !== start)
      .map((start) => ({ level, start }));
  });
}

let chosen = "day";
// Periods other than the current one, by level. A level that is missing follows today.
let shown = {};

const startAt = (level) => shown[level] ?? startOf(level, state().today);
const schedule = (level, start) => (start ? { horizon: level, date: start } : { horizon: level });

function read([level, date]) {
  chosen = LEVELS.includes(level) ? level : "day";
  if (!level) shown = {};
  delete shown[chosen];
  if (isDay(date) && chosen !== "lifetime") shown[chosen] = startOf(chosen, date);
  for (const each of Object.keys(shown)) {
    if (shown[each] === startOf(each, state().today)) delete shown[each];
  }
}

async function move(task, { level, start }) {
  $("sheet").close();
  const where = inSentence(level, start, state().today);
  await act({ op: "set_schedule", task: task.id, schedule: schedule(level, start) }, `Moved “${task.title}” to ${where}`);
}

/** Add the longer periods to the sheet that the row has just opened. */
function offerLevels(task) {
  const { today } = state();
  $("sheet-moves").append(...destinations(task, today, shown).map((place) => {
    const name = inSentence(place.level, place.start, today);
    const label = name[0].toUpperCase() + name.slice(1);
    return button("", task.repeat === "off" ? label : `${label}, stop repeating`, () => move(task, place));
  }));
}

function rows(tasks, about = null) {
  const items = list(tasks);
  [...items.children].forEach((item, index) => {
    const task = tasks[index];
    item.querySelector(".square")?.addEventListener("click", () => offerLevels(task));
    if (about) item.querySelector(".body").append(element("span", "detail", about(task)));
  });
  return items;
}

/** One level: its period, its tasks and what waits from before. */
function column(level, { choose, add }) {
  const name = element("h2");
  name.id = `level-${level}`;
  const when = element("p", "muted when");
  const head = element("div", "head", element("div", "period", name, when));
  const now = button("quiet now", "", () => {
    choose(level, null);
    head.lastChild.focus();
  });
  if (level !== "lifetime") {
    const turn = (count) => {
      const start = step(level, startAt(level), count);
      if (isDay(start)) choose(level, start);
    };
    head.append(
      iconButton("back", `Previous ${level}`, () => turn(-1), "square plain"),
      iconButton("forward", `Next ${level}`, () => turn(1), "square plain"),
    );
  }
  const past = element("details", "", element("summary"), element("div"));
  const tasks = element("div");
  const more = button("quiet add", icon("plus"), () => add(level));
  more.append("Add");
  const waiting = element("a", "waiting");
  waiting.href = "#/backlog";
  const section = element("section", "level", head, now, element("div", "scroll", past, tasks, more, waiting));
  section.setAttribute("aria-labelledby", name.id);

  return {
    level,
    section,
    update() {
      const planner = state();
      const { today } = planner;
      const start = startAt(level);
      const current = start === startOf(level, today);
      name.textContent = heading(level, start, today);
      name.classList.toggle("today", level === "day" && current);
      when.textContent = dates(level, start, today);
      now.hidden = current;
      if (!current) now.textContent = `Back to ${NEAR[level][1].toLowerCase()}`;

      const old = current ? earlier(planner, level) : [];
      past.firstChild.textContent = `Review earlier (${old.length})`;
      replace(past.lastChild, rows(old, (task) => dates(level, task.period_start, today)));
      past.hidden = !old.length;

      const held = tasksOf(planner, level, start);
      replace(tasks, held.length ? rows(held) : element("p", "muted empty", "Nothing planned."));
      more.setAttribute("aria-label", `Add to ${inSentence(level, start, today)}`);

      const undone = level === "day" && current ? backlog(planner) : [];
      const late = undone.filter((task) => overdue(task, today)).length;
      waiting.hidden = !undone.length;
      waiting.textContent = late ? `${late} overdue in Backlog` : `Choose from Backlog (${undone.length})`;
    },
  };
}

const capture = () => ({
  label: inSentence(chosen, startAt(chosen), state().today),
  change: { schedule: schedule(chosen, startAt(chosen)) },
});

export const horizons = {
  title: () => "Horizons",
  capture(params) {
    read(params);
    return capture();
  },
  mount(container) {
    const board = element("div", "levels");
    const switcher = element("fieldset", "switch", element("legend", "", "Add to"));

    const update = () => {
      for (const each of columns) each.update();
      for (const option of switcher.querySelectorAll("input")) option.checked = option.value === chosen;
    };
    // At once, so that the levels passed on the way are never the chosen one.
    const reveal = () => {
      const { section } = columns.find((each) => each.level === chosen);
      board.scrollTo({ left: section.offsetLeft, behavior: "instant" });
    };
    // The address keeps the level for Back and for a reload. Changing it in
    // place leaves the focus alone and adds nothing to the history.
    const choose = (level, start = shown[level]) => {
      const params = start ? [level, start] : [level];
      history.replaceState(null, "", `#/horizons/${params.join("/")}`);
      read(params);
      $("new-task").placeholder = `Add to ${capture().label}…`;
      update();
    };
    const columns = LEVELS.map((level) => column(level, {
      choose,
      add(to) {
        choose(to);
        $("new-task").focus();
      },
    }));
    board.append(...columns.map((each) => each.section));

    for (const level of LEVELS) {
      const option = element("input");
      option.type = "radio";
      option.name = "level";
      option.value = level;
      option.addEventListener("change", () => {
        choose(level);
        reveal();
      });
      switcher.append(element("label", "", option, element("span", "", NAMES[level])));
    }
    container.append(board, switcher);

    // After a swipe, the level that came into view is the chosen one.
    let settling = 0;
    const settle = () => {
      const frame = board.getBoundingClientRect();
      const visible = ({ section }) => {
        const box = section.getBoundingClientRect();
        return box.left > frame.left - 2 && box.right < frame.right + 2;
      };
      if (visible(columns.find((each) => each.level === chosen))) return;
      const first = columns.find(visible);
      if (first) choose(first.level);
    };
    board.addEventListener("scroll", () => {
      clearTimeout(settling);
      settling = setTimeout(settle, 120);
    });
    let width = 0;
    const resized = new ResizeObserver(() => {
      if (board.clientWidth === width) return;
      width = board.clientWidth;
      reveal();
    });
    resized.observe(board);

    let last = null;
    return {
      update() {
        update();
        // A link can lead to another level.
        if (last !== null && location.hash !== last) reveal();
        last = location.hash;
      },
      unmount() {
        clearTimeout(settling);
        resized.disconnect();
      },
    };
  },
};
