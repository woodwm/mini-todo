import assert from "node:assert/strict";
import { test } from "node:test";
import { dayFor, describe, finished, summary, weeksOf } from "../calendar.js";
import { isDay, shiftMonths } from "../periods.js";

test("only real days are accepted from the address", () => {
  assert.ok(isDay("2028-02-29"));
  for (const text of [undefined, "", "today", "2027-02-29", "2026-13-01", "2026-1-1", "+010000-01-01"]) {
    assert.ok(!isDay(text), String(text));
  }
});

test("months keep the day, or stop at their last one", () => {
  assert.equal(shiftMonths("2026-12-25", 1), "2027-01-25");
  assert.equal(shiftMonths("2027-01-25", -1), "2026-12-25");
  assert.equal(shiftMonths("2027-01-31", 1), "2027-02-28");
  assert.equal(shiftMonths("2028-01-31", 1), "2028-02-29");
  assert.equal(shiftMonths("2028-02-29", 12), "2029-02-28");
  assert.equal(shiftMonths("2026-03-31", -13), "2025-02-28");
});

test("a month is whole weeks from Monday", () => {
  const january = weeksOf("2027-01-19");
  assert.equal(january[0][0], "2026-12-28");
  assert.equal(january.at(-1)[6], "2027-01-31");
  assert.equal(january.length, 5);
  assert.ok(january.every((week) => week.length === 7));
  // February 2027 begins on a Monday and ends on a Sunday.
  assert.deepEqual([weeksOf("2027-02-10").length, weeksOf("2027-02-10")[0][0]], [4, "2027-02-01"]);
  assert.ok(weeksOf("2028-02-01").flat().includes("2028-02-29"));
  // August 2026 needs six weeks.
  assert.deepEqual([weeksOf("2026-08-31").length, weeksOf("2026-08-31").at(-1)[6]], [6, "2026-09-06"]);
});

test("keys cross weeks, months and years", () => {
  assert.equal(dayFor("ArrowRight", "2026-12-31"), "2027-01-01");
  assert.equal(dayFor("ArrowLeft", "2028-03-01"), "2028-02-29");
  assert.equal(dayFor("ArrowUp", "2027-01-05"), "2026-12-29");
  assert.equal(dayFor("ArrowDown", "2026-12-28"), "2027-01-04");
  assert.equal(dayFor("Home", "2027-01-01"), "2026-12-28");
  assert.equal(dayFor("End", "2026-12-28"), "2027-01-03");
  assert.equal(dayFor("PageDown", "2026-12-31"), "2027-01-31");
  assert.equal(dayFor("PageUp", "2027-03-31"), "2027-02-28");
  assert.equal(dayFor("Enter", "2026-12-31"), null);
});

const task = (id, fields) => ({
  id, completed: false, priority: false, horizon: "inbox", period_start: null, scheduled_start: null, scheduled_end: null,
  block: null, deadline: null, completed_on: null, ...fields,
});
const planner = (...tasks) => ({ today: "2026-12-25", order: tasks.map(({ id }) => id), tasks: new Map(tasks.map((each) => [each.id, each])), projects: [] });

test("a day counts every day of a span, deadlines and finished work", () => {
  const state = planner(
    task("span", { horizon: "day", scheduled_start: "2026-12-30", scheduled_end: "2027-01-02" }),
    task("due", { deadline: "2026-12-31" }),
    task("both", { horizon: "day", scheduled_start: "2026-12-31", scheduled_end: "2026-12-31", deadline: "2026-12-31" }),
    task("done", { horizon: "day", scheduled_start: "2026-12-24", scheduled_end: "2026-12-24", completed: true, completed_on: "2026-12-24" }),
    task("week", { horizon: "week", period_start: "2026-12-28" }),
  );
  assert.deepEqual(summary(state, "2026-12-31"), { open: 3, due: 2, done: 0 });
  assert.deepEqual(summary(state, "2027-01-02"), { open: 1, due: 0, done: 0 });
  assert.deepEqual(summary(state, "2027-01-03"), { open: 0, due: 0, done: 0 });
  assert.deepEqual(summary(state, "2026-12-24"), { open: 0, due: 0, done: 1 });
});

test("a day is described in words", () => {
  assert.equal(describe({ open: 0, due: 0, done: 0 }), "nothing planned");
  assert.equal(describe({ open: 3, due: 1, done: 2 }), "3 open, 1 due, 2 completed");
});

test("a task finished early stays on its planned day", () => {
  const task = { id: "1", completed: true, completed_on: "2026-12-25", scheduled_start: "2026-12-28", scheduled_end: "2026-12-28", deadline: null };
  const state = { today: "2026-12-25", tasks: new Map([["1", task]]), order: ["1"], projects: [] };
  assert.deepEqual(finished(state, "2026-12-28"), [task]);
  assert.deepEqual(finished(state, "2026-12-25"), []);
});
