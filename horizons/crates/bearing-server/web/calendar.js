// A month of days, and the tasks of the chosen day.
import { between, finished, inline, long, named, parse, planned, shift, startOf } from "./model.js";
import { state } from "./store.js";
import { button, element, iconButton, list, replace } from "./ui.js";

/** Whether text from an address is a real day, such as 2028-02-29. */
export function isDay(text) {
  if (!/^\d{4}-\d\d-\d\d$/.test(text ?? "")) return false;
  const date = parse(text);
  return !Number.isNaN(date.getTime()) && date.toISOString().startsWith(text);
}

/** The same day in another month, or that month's last day if it is shorter. */
export function shiftMonths(day, months) {
  const date = parse(startOf("month", day));
  date.setUTCMonth(date.getUTCMonth() + months);
  const first = date.toISOString().slice(0, 10);
  const length = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0)).getUTCDate();
  return shift(first, Math.min(Number(day.slice(8)), length) - 1);
}

/** Every day of the Monday-based weeks that a month touches, as rows of seven. */
export function weeksOf(day) {
  const next = shiftMonths(startOf("month", day), 1);
  const weeks = [];
  for (let monday = startOf("week", startOf("month", day)); monday < next; monday = shift(monday, 7)) {
    weeks.push(Array.from({ length: 7 }, (_, index) => shift(monday, index)));
  }
  return weeks;
}

/** The day that a key leads to from another day, or null for other keys. */
export function dayFor(key, day) {
  const monday = startOf("week", day);
  switch (key) {
    case "ArrowLeft": return shift(day, -1);
    case "ArrowRight": return shift(day, 1);
    case "ArrowUp": return shift(day, -7);
    case "ArrowDown": return shift(day, 7);
    case "Home": return monday;
    case "End": return shift(monday, 6);
    case "PageUp": return shiftMonths(day, -1);
    case "PageDown": return shiftMonths(day, 1);
    default: return null;
  }
}

/** What a day holds. It counts the tasks that the list beside the month shows. */
export function summary(state, day) {
  const open = planned(state, day);
  const due = open.filter((task) => task.deadline === day).length;
  return { open: open.length, due, done: finished(state, day).length };
}

/** The label of a day for a screen reader. */
export function describe({ open, due, done }) {
  const counts = [];
  if (open) counts.push(`${open} open`);
  if (due) counts.push(`${due} due`);
  if (done) counts.push(`${done} completed`);
  return counts.join(", ") || "nothing planned";
}

const format = (day, options) => parse(day).toLocaleDateString(undefined, { ...options, timeZone: "UTC" });
const chosen = (params) => (isDay(params[0]) ? params[0] : state().today);
// Without a date the page follows today, also past midnight.
const path = (day) => (day === state().today ? "calendar" : `calendar/${day}`);

/** Browsing days replaces the address, so that Back leaves the calendar. */
const choose = (day) => location.replace(`#/${path(day)}`);

function marks({ open, due, done }) {
  const line = element("span", "marks");
  for (let dot = 0; dot < Math.min(open, 3); dot += 1) line.append(element("span", "dot"));
  if (!open && done) line.append(element("span", "dot done"));
  if (due) line.append(element("span", "due"));
  return line;
}

function cell(day, date) {
  const { today } = state();
  const holds = summary(state(), day);
  const node = element("button", "date", element("span", "number", String(Number(day.slice(8)))), marks(holds));
  node.type = "button";
  node.classList.toggle("outside", day.slice(0, 7) !== date.slice(0, 7));
  node.dataset.key = `day ${day}`;
  node.dataset.day = day;
  // Tab reaches the chosen day only. The arrow keys reach the others.
  node.tabIndex = day === date ? 0 : -1;
  if (day === today) node.setAttribute("aria-current", "date");
  const name = format(day, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  node.setAttribute("aria-label", `${name}, ${describe(holds)}`);
  const box = element("td", "", node);
  box.setAttribute("role", "gridcell");
  box.setAttribute("aria-selected", String(day === date));
  return box;
}

function month(date) {
  const weeks = weeksOf(date);
  const head = element("tr", "", ...weeks[0].map((day) => {
    const name = element("th", "", format(day, { weekday: "short" }));
    name.scope = "col";
    return name;
  }));
  const rows = weeks.map((week) => element("tr", "", ...week.map((day) => cell(day, date))));
  return [element("thead", "", head), element("tbody", "", ...rows)];
}

export const calendar = {
  title: (params) => format(chosen(params), { month: "short", year: "numeric" }),
  tools(params) {
    const date = chosen(params);
    return [
      iconButton("back", "Previous month", () => choose(shiftMonths(date, -1))),
      iconButton("forward", "Next month", () => choose(shiftMonths(date, 1))),
    ];
  },
  capture: (params) => ({
    label: inline(chosen(params), state().today),
    change: { schedule: { horizon: "day", date: chosen(params) } },
  }),
  mount(container) {
    const grid = element("table", "month");
    grid.setAttribute("role", "grid");
    const heading = element("h2");
    const near = element("p", "muted");
    const open = element("div");
    const done = element("details", "", element("summary"), element("div"));
    // Here rather than in the heading, where it would move the month on a small phone.
    const back = button("quiet", "Today", () => choose(state().today));
    back.setAttribute("aria-label", "Back to today");
    const tasks = element("section", "chosen", element("div", "about", heading, near, back), open, done);
    tasks.setAttribute("aria-label", "Chosen day");
    container.append(grid, tasks);

    // The day last chosen in the month itself. The page follows a moment
    // later, and a held key may ask for the next day before that.
    let ahead = null;
    const browse = (day) => {
      ahead = day;
      choose(day);
    };
    grid.addEventListener("click", (event) => {
      const pressed = event.target.closest("[data-day]");
      if (pressed) browse(pressed.dataset.day);
    });
    grid.addEventListener("keydown", (event) => {
      const from = ahead ?? event.target.dataset.day;
      if (!from || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      const day = dayFor(event.key, from);
      if (!day) return;
      event.preventDefault();
      if (isDay(day)) browse(day);
    });
    // A new address moves the focus to the title. Someone who moves
    // through the month has to stay in it.
    const moved = () => {
      if (ahead && location.hash === `#/${path(ahead)}`) {
        grid.querySelector('[tabindex="0"]').focus({ preventScroll: true });
      } else {
        ahead = null;
      }
    };
    window.addEventListener("hashchange", moved);

    return {
      update(params) {
        const date = chosen(params);
        const { today } = state();
        grid.setAttribute("aria-label", format(date, { month: "long", year: "numeric" }));
        replace(grid, ...month(date));
        heading.textContent = long(date);
        near.textContent = Math.abs(between(today, date)) <= 1 ? named(date, today) : "";
        back.hidden = date === today;
        const planning = planned(state(), date);
        replace(open, planning.length ? list(planning) : element("p", "muted empty", "Nothing planned."));
        const completed = finished(state(), date);
        done.hidden = !completed.length;
        done.firstChild.textContent = `Completed (${completed.length})`;
        replace(done.lastChild, list(completed));
      },
      unmount() {
        window.removeEventListener("hashchange", moved);
      },
    };
  },
};
