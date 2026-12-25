import assert from "node:assert/strict";
import { test } from "node:test";
import { earlier, tasksOf } from "../horizons.js";
import { dates, destinations, heading, inSentence, step } from "../periods.js";

const today = "2026-12-25"; // A Friday.

test("periods step across years and leap days", () => {
  assert.equal(step("day", "2028-02-28", 1), "2028-02-29");
  assert.equal(step("week", "2026-12-28", 1), "2027-01-04");
  assert.equal(step("month", "2026-12-01", 1), "2027-01-01");
  assert.equal(step("month", "2027-01-01", -1), "2026-12-01");
  assert.equal(step("year", "2028-01-01", 1), "2029-01-01");
  assert.equal(step("lifetime", null, 1), null);
});

test("nearby periods have names", () => {
  assert.equal(heading("day", "2026-12-25", today), "Today");
  assert.equal(heading("week", "2026-12-21", today), "This week");
  assert.equal(heading("week", "2026-12-28", today), "Next week");
  assert.equal(heading("month", "2027-01-01", today), "Next month");
  assert.equal(heading("year", "2025-01-01", today), "Last year");
  assert.equal(heading("week", "2027-01-04", today), "Week");
  assert.equal(heading("lifetime", null, today), "Lifetime");
});

test("dates show the year only when it is not this one", () => {
  assert.equal(dates("year", "2027-01-01", today), "2027");
  assert.equal(dates("lifetime", null, today), "Any time");
  assert.doesNotMatch(dates("week", "2026-12-21", today), /2026/);
  assert.match(dates("week", "2026-12-28", today), /2026.*2027/);
  assert.match(dates("month", "2027-01-01", today), /2027/);
  assert.match(dates("day", "2027-01-01", today), /2027/);
});

test("a period inside a sentence is a name or its dates", () => {
  assert.equal(inSentence("week", "2026-12-21", today), "this week");
  assert.equal(inSentence("lifetime", null, today), "lifetime");
  assert.equal(inSentence("year", "2030-01-01", today), "2030");
});

const task = (id, horizon, period_start, fields) => ({
  id, horizon, period_start, completed: false, priority: false, scheduled_start: null, scheduled_end: null, block: null, deadline: null, ...fields,
});
const on = (id, start, end = start, fields) => task(id, "day", start, { scheduled_start: start, scheduled_end: end, ...fields });
const planner = (...tasks) => ({ today, order: tasks.map(({ id }) => id), tasks: new Map(tasks.map((each) => [each.id, each])), projects: [] });
const ids = (tasks) => tasks.map(({ id }) => id);

test("today has its spans and finished tasks, timed ones first, without bare deadlines", () => {
  const state = planner(
    on("untimed", today),
    on("star", today, today, { priority: true }),
    on("late", today, today, { block: { start: "14:00", end: "15:00" } }),
    on("long", today, today, { block: { start: "09:00", end: "10:00" }, completed: true }),
    on("early", today, today, { block: { start: "09:00", end: "09:30" } }),
    on("span", "2026-12-20", "2027-01-02"),
    on("missed", "2026-12-24"),
    task("due", "inbox", null, { deadline: today }),
  );
  assert.deepEqual(ids(tasksOf(state, "day", today)), ["early", "long", "late", "untimed", "star", "span"]);
});

test("longer levels hold their own period, finished goals included", () => {
  const state = planner(
    task("now", "week", "2026-12-21"),
    task("done", "week", "2026-12-21", { completed: true }),
    task("next", "week", "2026-12-28"),
    task("before", "week", "2026-12-14"),
    task("before, done", "week", "2026-12-14", { completed: true }),
    task("month", "month", "2026-12-01"),
    task("life", "lifetime", null),
    on("day", "2026-12-21"),
  );
  assert.deepEqual(ids(tasksOf(state, "week", "2026-12-21")), ["now", "done"]);
  assert.deepEqual(ids(tasksOf(state, "week", "2026-12-28")), ["next"]);
  assert.deepEqual(ids(tasksOf(state, "lifetime", null)), ["life"]);
  assert.deepEqual(ids(earlier(state, "week")), ["before"]);
  assert.deepEqual([earlier(state, "day"), earlier(state, "month"), earlier(state, "lifetime")], [[], [], []]);
});

test("a task is not offered the period it is in", () => {
  const levels = (places) => places.map(({ level, start }) => `${level} ${start}`);
  assert.deepEqual(levels(destinations(task("a", "week", "2026-12-21"), today)), ["week 2026-12-28", "month 2026-12-01", "year 2026-01-01", "lifetime null"]);
  assert.equal(levels(destinations(task("a", "day", today), today))[0], "week 2026-12-21");
  // An earlier week can be brought forward, also to a week that is on show.
  assert.deepEqual(
    levels(destinations(task("a", "week", "2026-12-14"), today, { week: "2026-12-28" })).slice(0, 2),
    ["week 2026-12-21", "week 2026-12-28"],
  );
  assert.equal(destinations(task("a", "lifetime", null), today).length, 3);
});
