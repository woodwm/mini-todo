import assert from "node:assert/strict";
import { test } from "node:test";
import { accepts, find, parseQuery, summary, tagsOf, toggled, uses } from "../search.js";
import { shift } from "../model.js";

const task = (fields) => ({
  id: "1", title: "Review", notes: "Follow up", tags: ["work"], priority: true, completed: false, completed_on: null,
  horizon: "day", period_start: null, scheduled_start: null, scheduled_end: null, deadline: null,
  project_id: null, column_id: null, parent_id: null, ...fields,
});
const today = "2027-01-15";
const matches = (query, item, day = today, board = "") => accepts(parseQuery(query), item, day, board);

// The first three repeat the tests of service/search.rs.
test("search combines fields and matches whole tags", () => {
  const item = task({ title: "Report #Team-A", notes: "Review (#项目) #Workshop", tags: ["Work", "Travel"] });
  for (const query of ["report review #work #项目", "  #team-a  travel ", ""]) assert.ok(matches(query, item), query);
  for (const query of ["#team", "#wor", "report missing #work"]) assert.ok(!matches(query, item), query);
  assert.ok(!matches("#work", task({ title: "report", notes: "x#work #work_item #workshop", tags: [] })));
});

test("active ranges are searchable until their last day", () => {
  const day = "2028-02-29";
  const item = task({ scheduled_start: shift(day, -1), scheduled_end: shift(day, 1) });
  for (const query of ["when:2028-02-29", "when:2028-03-01", "when:today"]) assert.ok(matches(query, item, day), query);
  for (const query of ["when:2028-03-02", "when:upcoming"]) assert.ok(!matches(query, item, day), query);
  assert.ok(!matches("when:overdue", item, shift(day, 1)));
  assert.ok(matches("when:overdue", item, shift(day, 2)));
});

test("combined filters use the earlier date and whole tags", () => {
  const item = task({ scheduled_start: shift(today, 1), scheduled_end: shift(today, 1), deadline: shift(today, -1) });
  const found = (query) => matches(query, item, today, "Design sprint");
  assert.ok(found("is:open is:starred when:overdue board:design #work follow"));
  assert.ok(found("when:2027-01-16"));
  assert.ok(found("when:2027-1-16"));
  for (const query of ["is:done", "when:upcoming", "board:finance", "#wor", "when:soon", "when:2027-02-30"]) assert.ok(!found(query), query);
});

test("a tag may have several words, and a plain word may match a part of one", () => {
  const item = task({ tags: ["Deep Work"] });
  assert.ok(matches("#deep work", item));
  assert.ok(matches("eep", item));
  assert.ok(!matches("#deep", item));
});

test("a plain word also matches the board, a tag does not", () => {
  assert.ok(matches("sprint follow", task(), today, "Design sprint"));
  assert.ok(!matches("#sprint", task(), today, "Design sprint"));
  assert.ok(!matches("board:design", task()));
});

test("today counts open work from earlier days, and completed work once", () => {
  const plan = { scheduled_start: shift(today, -2), scheduled_end: shift(today, -2) };
  assert.ok(matches("when:today", task(plan)));
  assert.ok(matches("when:today", task({ ...plan, completed: true, completed_on: today })));
  assert.ok(!matches("when:today", task({ ...plan, completed: true, completed_on: shift(today, -1) })));
});

test("open tasks come first and otherwise keep their order", () => {
  const tasks = [task({ id: "1", completed: true }), task({ id: "2", project_id: "7" }), task({ id: "3" })];
  const ids = (query) => find(query, tasks, [{ id: "7", name: "Home" }], today).map(({ id }) => id);
  assert.deepEqual(ids("review"), ["2", "3", "1"]);
  assert.deepEqual(ids("board:home"), ["2"]);
});

test("filters switch on and off, and exclude each other", () => {
  assert.equal(toggled("report", "is:open"), "report is:open");
  assert.equal(toggled("Is:Open report", "is:open"), "report");
  assert.equal(toggled("is:open report", "is:done"), "report is:done");
  assert.equal(toggled("when:2027-01-15 is:open", "when:today"), "is:open when:today");
  assert.equal(toggled("is:open", "is:starred"), "is:open is:starred");
  assert.ok(uses("a IS:done", "is:done"));
});

test("tags are listed once and results are counted", () => {
  assert.deepEqual(tagsOf([task({ tags: ["work", "Home"] }), task({ tags: ["Work"] })]), ["Home", "work"]);
  assert.equal(summary(1), "1 match");
  assert.equal(summary(101), "Showing 100 of 101. Refine your search.");
});
