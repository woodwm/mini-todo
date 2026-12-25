import assert from "node:assert/strict";
import { test } from "node:test";
import { done, face, inView, layout, tally, tint } from "../boards.js";
import { dropped } from "../drag.js";
import { period } from "../periods.js";

const task = (id, fields) => ({
  id, title: `Task ${id}`, completed: false, priority: false, horizon: "inbox", period_start: null,
  scheduled_start: null, scheduled_end: null, deadline: null, block: null, repeat: "off",
  project_id: null, column_id: null, parent_id: null, ...fields,
});
const board = { id: "7", name: "Home", columns: [{ id: "0", name: "To do", color: 0 }, { id: "1", name: "Done", color: 255 }] };
const card = (id, column, fields) => task(id, { project_id: "7", column_id: column, ...fields });
const ids = (tasks) => tasks.map(({ id }) => id);

test("cards keep the board's order, completed ones included", () => {
  const { columns } = layout(board, [card("3", "0"), card("1", "0", { completed: true }), card("2", "1"), card("4", "0"), task("5")]);
  assert.deepEqual(columns.map(({ cards }) => ids(cards)), [["3", "1", "4"], ["2"]]);
});

// same_board_children_never_displace_external_steps in kanban.rs.
test("steps on the board are cards, and only the others are previewed", () => {
  const steps = [
    card("2", "0", { parent_id: "1", completed: true }),
    card("3", "1", { parent_id: "1" }),
    task("4", { parent_id: "1", project_id: "9" }),
    task("5", { parent_id: "1" }),
    task("6", { parent_id: "1" }),
  ];
  const { columns, steps: found } = layout(board, [card("1", "0"), ...steps]);
  assert.deepEqual(ids(columns[0].cards), ["1", "2"]);
  assert.deepEqual(ids(found.get("1").preview), ["4", "5"]);
  assert.equal(face(columns[0].cards[0], found.get("1"), "2027-01-15").steps, "1 of 5 steps");
});

test("a card without a known column is still shown", () => {
  const { columns } = layout(board, [card("1", null)]);
  assert.deepEqual(columns.map(({ name }) => name), ["To do", "Done", "No column"]);
});

test("boards count their done cards", () => {
  const totals = tally([card("1", "0"), card("2", "0", { completed: true }), task("3")]);
  assert.equal(done(totals.get("7")), "1 of 2 done");
  assert.equal(done(totals.get("8")), "No cards");
});

test("a colour outside the palette is no colour", () => {
  assert.equal(tint(board.columns[0]), "#8492a6");
  assert.equal(tint(board.columns[1]), null);
});

test("new cards go to the chosen column until it leaves the view", () => {
  const columns = ["a", "b", "c", "d"].map((id, index) => ({ id, left: 16 + index * 268, width: 256 }));
  assert.equal(inView(columns, 0, 800, null), "a");
  assert.equal(inView(columns, 0, 820, "c"), "c");
  assert.equal(inView(columns, 268, 800, "a"), "b");
  // One column on a phone, with its neighbours showing at the edges.
  assert.equal(inView(columns, 252, 288, "a"), "b");
  assert.equal(inView([], 0, 800, "a"), null);
});

test("a plan without a day names its period", () => {
  const on = (horizon, start) => period({ horizon, period_start: start }, "2026-12-20");
  assert.equal(on("lifetime", null), "Lifetime");
  assert.equal(on("inbox", null), "");
  assert.equal(on("day", "2026-12-20"), "");
  assert.equal(on("year", "2027-01-01"), "2027");
  assert.match(on("month", "2027-01-01"), /2027/);
  assert.doesNotMatch(on("month", "2026-12-01"), /2026/);
});

test("only open cards are late", () => {
  const due = { deadline: "2027-01-14" };
  assert.equal(face(task("1", due), undefined, "2027-01-15").late, true);
  assert.equal(face(task("1", { ...due, completed: true }), undefined, "2027-01-15").late, false);
  assert.equal(face(task("1", due), undefined, "2027-01-15").due, "Due yesterday");
});

test("a dropped card goes before the first one whose middle is lower", () => {
  const cards = [{ id: "1", top: 0, height: 100 }, { id: "2", top: 110, height: 40 }];
  assert.deepEqual(dropped(cards, "x", 49), ["x", "1", "2"]);
  assert.deepEqual(dropped(cards, "x", 51), ["1", "x", "2"]);
  assert.deepEqual(dropped(cards, "x", 131), ["1", "2", "x"]);
  assert.deepEqual(dropped([], "x", 5), ["x"]);
});
