// Deleting, placing and changing boards without a connection, while another
// device works on the same planner.
import assert from "node:assert/strict";
import { test } from "node:test";
import { movedCard } from "../boards.js";
import { all } from "../model.js";
import { calm, content, create, HOUR, setup, titles } from "./support.mjs";

const three = (server) => {
  server.board("9");
  for (const [id, title] of [["1", "A"], ["2", "B"], ["3", "C"]]) server.elsewhere(create(title, { project: { id: "9", column: "0" } }), id);
};
const names = (planner) => planner.projects.map(({ name, columns }) => [name, columns.map((column) => column.name)]);
const synced = (page, server) => {
  assert.deepEqual(content(page.state()), content(server.planner));
  assert.equal(page.unsent().waiting, 0);
};
const sentences = (page) => page.unsent().problems.map(({ sentence }) => sentence);

test("a task deleted offline is gone at once, and Undo brings it back", async () => {
  const { server, browser, page } = await setup({ prepare: three });
  browser.online = false;
  const first = await page.edit({ op: "delete_task", task: "2" });
  assert.deepEqual(titles(page), ["A", "C"]);
  assert.ok((await page.undo(first.undo)).ok);
  assert.deepEqual(titles(page), ["A", "B", "C"]);
  await page.edit({ op: "delete_task", task: "3" });
  browser.online = true;
  await page.refresh();
  assert.deepEqual(titles({ state: () => server.planner }), ["A", "B"]);
  synced(page, server);
  const sent = await page.edit({ op: "delete_task", task: "1" });
  await calm();
  assert.ok(!server.planner.tasks.has("1"));
  assert.ok((await page.undo(sent.undo)).ok);
  await calm();
  assert.deepEqual(titles({ state: () => server.planner }), ["A", "B"]);
});

test("a task or board that was edited later elsewhere is kept", async () => {
  for (const [hours, kept] of [[1, false], [3, true]]) {
    const { clock, server, browser, page } = await setup({ prepare: three });
    const start = clock.now;
    browser.online = false;
    clock.now += 2 * HOUR;
    await page.edit({ op: "delete_task", task: "1" });
    await page.edit({ op: "delete_project", board: "9" });
    clock.now += 2 * HOUR;
    server.elsewhere({ op: "update_task", notes: "New" }, "1", start + hours * HOUR);
    server.board_elsewhere({ op: "rename_project", name: "Home" }, "9", start + hours * HOUR);
    browser.online = true;
    await page.refresh();
    assert.equal(server.planner.tasks.has("1"), kept);
    assert.equal(server.planner.projects.length, kept ? 1 : 0);
    synced(page, server);
    assert.deepEqual(sentences(page), kept ? [
      "“A” was not deleted. It was changed later on another device, and that change was kept.",
      "“Board 9” was not deleted. It was changed later on another device, and that change was kept.",
    ] : []);
  }
});

test("a card keeps its place next to its neighbours, with one change and one Undo", async () => {
  const { server, browser, page } = await setup({ prepare: three });
  await page.edit({ op: "assign_task", task: "3", project: { id: "9", column: "1" } });
  await calm();
  browser.online = false;
  const { undo } = await page.edit({ op: "place_task", task: "3", order: ["1", "3", "2"], project: { id: "9", column: "0" } });
  assert.deepEqual(titles(page), ["A", "C", "B"]);
  server.elsewhere(create("D", { project: { id: "9", column: "0" } }), "4");
  server.elsewhere({ op: "update_task", title: "A2" }, "1");
  browser.online = true;
  const before = server.applied.length;
  await page.refresh();
  assert.equal(server.applied.length, before + 1);
  assert.deepEqual(titles({ state: () => server.planner }), ["A2", "C", "B", "D"]);
  assert.equal(server.planner.tasks.get("3").column_id, "0");
  synced(page, server);
  assert.ok((await page.undo(undo)).ok);
  await calm();
  assert.deepEqual(titles({ state: () => server.planner }), ["A2", "B", "C", "D"]);
  assert.equal(server.planner.tasks.get("3").column_id, "1");
});

test("a neighbour that is gone does not stop a move", async () => {
  const { server, browser, page } = await setup({ prepare: three });
  browser.online = false;
  await page.edit({ op: "place_task", task: "3", order: ["3", "1", "2"] });
  server.remove("1");
  browser.online = true;
  await page.refresh();
  assert.deepEqual(titles({ state: () => server.planner }), ["C", "B"]);
  assert.deepEqual(sentences(page), []);
  synced(page, server);
});

test("a board made offline can be filled and changed before it is sent", async () => {
  const { server, browser, page } = await setup({ prepare: three });
  browser.online = false;
  const { id } = await page.edit({ op: "create_project", name: "Trip", style: 5, columns: [{ id: "0", name: "Ideas", color: 0 }, { id: "1", name: "Booked", color: 4 }] });
  await page.edit({ op: "add_column", board: id, name: "Done", color: 2 });
  await page.edit({ op: "assign_task", task: "1", project: { id, column: "1" } });
  await page.edit({ op: "remove_column", board: id, column: "1" });
  assert.equal(page.state().tasks.get("1").column_id, "0");
  browser.fate = (path) => (path === "/api/apply" && Math.random() < 0.5 ? "lose reply" : "answer");
  browser.online = true;
  for (let turn = 0; turn < 20 && page.unsent().waiting; turn++) await page.refresh();
  assert.deepEqual(names(server.planner), [["Board 9", ["0", "1"]], ["Trip", ["Ideas", "Done"]]]);
  synced(page, server);
});

test("changes to different columns are both kept, and the later one of the same wins", async () => {
  const { clock, server, browser, page } = await setup({ prepare: three });
  browser.online = false;
  await page.edit({ op: "rename_column", board: "9", column: "0", name: "Mine" });
  await page.edit({ op: "color_column", board: "9", column: "1", color: 3 });
  clock.now += HOUR;
  server.board_elsewhere({ op: "rename_column", column: "0", name: "Theirs" }, "9");
  server.board_elsewhere({ op: "add_column", column: "5", name: "Extra", color: 1 }, "9");
  browser.online = true;
  await page.refresh();
  const [board] = server.planner.projects;
  assert.deepEqual(board.columns.map(({ name, color }) => [name, color]), [["Theirs", 0], ["1", 3], ["Extra", 1]]);
  assert.deepEqual(sentences(page), ["The new name of “0” was not saved. It was changed later on another device, and that change was kept."]);
  synced(page, server);
});

test("an edit of a column that is gone is explained", async () => {
  const { server, browser, page } = await setup({ prepare: three });
  browser.online = false;
  await page.edit({ op: "color_column", board: "9", column: "1", color: 3 });
  server.board_elsewhere({ op: "remove_column", column: "1" }, "9");
  browser.online = true;
  await page.refresh();
  assert.deepEqual(sentences(page), ["The new colour of “1” was not saved. The column is no longer on the board."]);
  synced(page, server);
});

test("a card moved to another column is said with its place there, as saved", async () => {
  const { browser, page } = await setup({ prepare: three });
  browser.online = false;
  await page.edit({ op: "assign_task", task: "2", project: { id: "9", column: "1" } });
  await page.edit({ op: "assign_task", task: "1", project: { id: "9", column: "1" } });
  const [board] = page.state().projects;
  assert.equal(movedCard(board, all(page.state()), "1"), "Moved “A” to 1, 1 of 2");
  assert.equal(movedCard(board, all(page.state()), "2"), "Moved “B” to 1, 2 of 2");
});
