// The rules that the page shares with bearing-core. src/tests/rules.rs checks
// the same files against bearing-core, so that neither side drifts away.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { apply, draft, occurrenceId, prepare, rearranged } from "../edits.js";
import { LAYOUTS, lanes } from "../boardform.js";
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

test("a new board has the desktop's columns", () => {
  const found = LAYOUTS.map((_, style) => lanes(style));
  assert.deepEqual(found.map((columns) => columns.map(({ name, color }) => [name, color])), read("rules.json").layouts);
  for (const columns of found) assert.deepEqual(columns.map(({ id }) => Number(id)), [...columns.keys()]);
});

test("an edit does what the server does", async () => {
  const { board, steps } = read("edits.json");
  const project = { id: board.id, name: "Board", revision: "1", favourite: false, columns: board.columns.map((id) => ({ id, name: id, color: 0 })) };
  let state = { ...empty(), projects: [project] };
  for (const { id, board: onBoard, day = "2025-01-01", change, sent, task, also, gone, order, boards, refused } of steps) {
    const about = JSON.stringify(change);
    const next = await occurrenceId(id, digest);
    const make = () => draft(state, { ...change, [onBoard ? "board" : "task"]: id }, { id, day, next, at: 0 });
    if (refused) {
      assert.throws(make, { code: refused }, about);
      continue;
    }
    const edit = make();
    if (sent) {
      const { operations } = prepare(state, edit);
      assert.deepEqual(JSON.parse(JSON.stringify(operations, (key, value) => (key === "expected_revision" ? undefined : value))), sent, about);
    }
    state = apply(state, edit);
    if (gone) assert.ok(!state.tasks.has(gone) && !state.order.includes(gone), about);
    if (order) assert.deepEqual(state.order.filter((one) => order.includes(one)), order, about);
    if (boards) assert.deepEqual(state.projects.map(({ name, columns }) => [name, columns.map((column) => column.name)]), boards, about);
    const expected = [task && { id, ...task }, also && { ...also, id: also.id === "next" ? next : also.id }].filter(Boolean);
    for (const wanted of expected) {
      const found = state.tasks.get(wanted.id);
      assert.deepEqual(Object.fromEntries(Object.keys(wanted).map((field) => [field, found[field]])), wanted, about);
    }
  }
});

test("a board cannot lose its last column or share a name", () => {
  const board = (id, name, columns) => ({ id, name, favourite: false, revision: "1", columns: columns.map((name, index) => ({ id: String(index), name, color: 0 })) });
  const state = { ...empty(), projects: [board("1", "One", ["Only"]), board("2", "Two", ["A", "B"])] };
  const made = { id: "3", at: 0, day: "2025-01-01" };
  for (const [change, code] of [
    [{ board: "1", op: "remove_column", column: "0" }, "last_column"],
    [{ board: "1", op: "rename_project", name: "two" }, "name_taken"],
    [{ op: "create_project", name: "ONE ", columns: [] }, "name_taken"],
    [{ board: "2", op: "rename_column", column: "0", name: "b" }, "name_taken"],
    [{ board: "2", op: "rename_column", column: "0", name: "  " }, "invalid_patch"],
    [{ board: "2", op: "color_column", column: "8", color: 1 }, "column_not_found"],
    [{ board: "9", op: "delete_project" }, "project_not_found"],
  ]) assert.throws(() => draft(state, change, made), { code }, change.op);
  // Its own name with other capitals is fine, and the same name is no edit.
  assert.ok(draft(state, { board: "2", op: "rename_column", column: "0", name: "a" }, made));
  assert.equal(draft(state, { board: "1", op: "rename_project", name: " One" }, made), null);
});

test("something moves next to its neighbours, wherever they are now", () => {
  const cases = [
    ["abcd", "d", "adbc", "adbc"],
    ["bacd", "d", "adbc", "dbac"], // Before the one that followed it.
    ["acd", "d", "adbc", "adc"],
    ["cab", "b", "ab", "cab"],
    ["bca", "b", "ab", "cab"], // Nothing followed it, so after the one before.
    ["xyd", "d", "adbc", "xyd"], // Without neighbours it stays.
  ];
  for (const [current, id, wanted, result] of cases) assert.equal(rearranged([...current], id, [...wanted]).join(""), result, `${current} ${wanted}`);
});
