// Run with: node --test horizons/crates/bearing-server/web/tests/*.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { children, progress } from "../model.js";

test("subtasks are counted again for each version of the planner", () => {
  const planner = (...tasks) => ({ tasks: new Map(tasks.map((task) => [task.id, task])), order: tasks.map((task) => task.id) });
  const [goal, first, second] = ["1", "2", "3"].map((id) => ({ id, parent_id: id === "1" ? null : "1", completed: false }));
  const before = planner(goal, second, first);
  assert.deepEqual(children(before, "1"), [second, first]);
  assert.deepEqual(progress(before, "1"), { completed: 0, total: 2 });
  assert.deepEqual(children(before, "2"), []);
  assert.deepEqual(progress(planner(goal, { ...first, completed: true }), "1"), { completed: 1, total: 1 });
});
