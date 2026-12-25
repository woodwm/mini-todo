// Days, weeks, months and years, and what they are called.
import { parse, shift, short, startOf } from "./model.js";

export const LEVELS = ["day", "week", "month", "year", "lifetime"];
export const NAMES = { day: "Day", week: "Week", month: "Month", year: "Year", lifetime: "Lifetime" };
// The titles that the desktop gives to the last, the current and the next period.
export const NEAR = {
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

/** The other periods a task can move to: the current ones, the next of its own kind, and those on show. */
export function destinations(task, today, shown = {}) {
  return LEVELS.slice(1).flatMap((level) => {
    const current = startOf(level, today);
    const next = task.horizon === level ? step(level, current, 1) : current;
    return [...new Set([current, next, shown[level] ?? current])]
      .filter((start) => task.horizon !== level || task.period_start !== start)
      .map((start) => ({ level, start }));
  });
}

/** A plan for a whole period, without a time or a repeat rule. */
export const schedule = (level, start) => (start ? { horizon: level, date: start } : { horizon: level });

/** The longer period a task is planned for. "" for a day or no plan. */
export function period(task, today) {
  if (task.horizon === "lifetime") return NAMES.lifetime;
  return task.horizon === "day" || !task.period_start ? "" : dates(task.horizon, task.period_start, today);
}
