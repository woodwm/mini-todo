// Run with: node --test horizons/crates/bearing-server/web/tests/*.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { FIELDS, canSpan, childSchedule, lost, periodName, periods, placed, single, splitTags } from "../task.js";
import { step } from "../periods.js";

const TODAY = "2026-12-25"; // A Friday
const task = (fields = {}) => ({
  title: "Task", notes: "", horizon: "day", period_start: TODAY, scheduled_start: TODAY, scheduled_end: TODAY,
  block: null, repeat: "off", deadline: null, project_id: null, tags: [], ...fields,
});
const period = (horizon, start) => task({ horizon, period_start: start, scheduled_start: null, scheduled_end: null });
const timed = task({ block: { start: "09:00", end: "10:30" }, repeat: "weekly" });
const trip = task({ scheduled_end: "2026-12-28" });

/** The schedule that a typed text is saved as, or the sentence that refuses it. */
const typed = (name, text, on) => {
  const field = FIELDS[name];
  const clean = field.clean(text, on);
  return field.refuse(clean, on) || field.change(clean, on).schedule;
};

test("only a single day has a time or repeat, and an end date excludes both", () => {
  assert.deepEqual([task(), timed, trip, period("week", "2026-12-21")].map(single), [true, true, false, false]);
  assert.deepEqual([task(), timed, trip, period("week", "2026-12-21")].map(canSpan), [true, false, true, false]);
  assert.equal(lost(timed), ". Removed its time and repeat");
  assert.equal(lost(trip), ". Removed its end date");
  assert.equal(lost(task()), "");
});

test("another day keeps the time and the length", () => {
  assert.deepEqual(typed("date", "2026-12-30", timed), { horizon: "day", date: "2026-12-30", start: "09:00", end: "10:30" });
  assert.deepEqual(typed("date", "2026-12-30", trip), { horizon: "day", date: "2026-12-30", end_date: "2027-01-02" });
  assert.equal(typed("date", "0002-12-30", timed), "Check the year.");
  assert.equal(FIELDS.date.clean("", timed), TODAY);
});

test("a time needs a start and a later end", () => {
  assert.deepEqual(typed("time", "23:00 24:00", timed), { horizon: "day", date: TODAY, start: "23:00", end: "24:00" });
  assert.deepEqual(typed("time", "", timed), { horizon: "day", date: TODAY });
  for (const text of ["09:00 ", " 10:00"]) assert.equal(typed("time", text, timed), "Enter a start and an end.");
  assert.match(typed("time", "10:00 10:00", timed), /after the start/);
});

test("an end date is on or after the start", () => {
  assert.deepEqual(typed("end", "2026-12-27", task()), { horizon: "day", date: TODAY, end_date: "2026-12-27" });
  assert.deepEqual(typed("end", TODAY, trip), { horizon: "day", date: TODAY });
  assert.match(typed("end", "2026-12-24", task()), /on or after/);
});

test("titles and notes follow the server's limits", () => {
  const { title, notes } = FIELDS;
  assert.equal(title.clean("  Two\nlines  "), "Two lines");
  assert.notEqual(title.refuse(""), "");
  assert.equal(title.refuse("世".repeat(1000)), "");
  assert.notEqual(title.refuse("世".repeat(1001)), "");
  assert.equal(notes.read(task({ notes: "a\r\nb" })), "a\nb");
  assert.equal(notes.refuse("é".repeat(32768)), "");
  assert.notEqual(notes.refuse("é".repeat(32769)), "");
});

test("periods start with the current one and include the saved one", () => {
  assert.equal(step("month", "2026-12-01", 1), "2027-01-01");
  assert.equal(step("year", "2026-01-01", -1), "2025-01-01");
  assert.equal(periodName("week", "2026-12-21", TODAY), "This week");
  assert.equal(periodName("year", "2027-01-01", TODAY), "Next year");
  assert.equal(periodName("year", "2030-01-01", TODAY), "2030");
  assert.deepEqual(periods("week", "2026-12-21", TODAY).slice(0, 2).map(([start]) => start), ["2026-12-21", "2026-12-28"]);
  assert.equal(periods("month", "2025-03-01", TODAY)[0][0], "2025-03-01");
});

test("another kind of period holds the planned day unless it has passed", () => {
  assert.deepEqual(placed("week", task({ scheduled_start: "2027-01-06" }), TODAY), { horizon: "week", date: "2027-01-04" });
  assert.deepEqual(placed("month", task({ scheduled_start: "2026-10-06" }), TODAY), { horizon: "month", date: "2026-12-01" });
  assert.deepEqual(placed("day", period("month", "2027-02-01"), TODAY), { horizon: "day", date: "2027-02-01" });
  assert.deepEqual(placed("day", period("inbox", null), TODAY), { horizon: "day", date: TODAY });
  assert.deepEqual(placed("inbox", timed, TODAY), { horizon: "inbox" });
});

test("a subtask starts one horizon below its parent", () => {
  assert.deepEqual(childSchedule(period("inbox", null), TODAY), { horizon: "inbox" });
  assert.deepEqual(childSchedule(period("lifetime", null), TODAY), { horizon: "year", date: TODAY });
  assert.deepEqual(childSchedule(period("week", "2026-12-21"), TODAY), { horizon: "day", date: TODAY });
  assert.deepEqual(childSchedule(period("month", "2027-02-01"), TODAY), { horizon: "week", date: "2027-02-01" });
  assert.deepEqual(childSchedule(timed, TODAY), { horizon: "day", date: TODAY });
});

test("tags are separated by commas and never repeat", () => {
  assert.deepEqual(splitTags(" #Work, work, , ## 资料 "), ["Work", "资料"]);
});
