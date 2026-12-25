// The rules that the page shares with bearing-core. src/tests/rules.rs checks
// the same files against bearing-core, so that neither side drifts away.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { apply, draft, occurrenceId } from "../edits.js";
import { backlog, empty, finished, overdue, planned } from "../model.js";

const read = (name) => JSON.parse(readFileSync(new URL(name, import.meta.url)));
const digest = async (text) => createHash("sha256").update(text).digest();

test("a task is where bearing-core puts it", () => {
  const { today, defaults, tasks } = read("rules.json");
  for (const { is, why, task } of tasks) {
    const item = { id: "1", block: null, priority: false, ...defaults, ...task };
    const state = { ...empty(), today, tasks: new Map([["1", item]]), order: ["1"] };
    const found = {
      backlog: backlog(state).length > 0,
      finished: finished(state, today).length > 0,
      overdue: overdue(item, today),
      planned: planned(state, today).length > 0,
    };
    assert.deepEqual(Object.keys(found).filter((name) => found[name]).sort(), [...is].sort(), why);
  }
});

test("an edit does what the server does", async () => {
  const { board, steps } = read("edits.json");
  const project = { id: board.id, name: "Board", revision: "1", columns: board.columns.map((id) => ({ id, name: id })) };
  let state = { ...empty(), projects: [project] };
  for (const { id, day = "2025-01-01", change, task, also, refused } of steps) {
    const about = JSON.stringify(change);
    const next = await occurrenceId(id, digest);
    const make = () => draft(state, { ...change, task: id }, { id, day, next, at: 0 });
    if (refused) {
      assert.throws(make, { code: refused }, about);
      continue;
    }
    state = apply(state, make());
    const expected = [{ id, ...task }, also && { ...also, id: also.id === "next" ? next : also.id }].filter(Boolean);
    for (const wanted of expected) {
      const found = state.tasks.get(wanted.id);
      assert.deepEqual(Object.fromEntries(Object.keys(wanted).map((field) => [field, found[field]])), wanted, about);
    }
  }
});
