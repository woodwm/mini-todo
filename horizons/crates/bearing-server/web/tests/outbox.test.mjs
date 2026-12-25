import assert from "node:assert/strict";
import { test } from "node:test";
import { DIVIDER } from "../edits.js";
import { Browser, calm, content, create, DAY, HOUR, Server, setup, titles } from "./support.mjs";

const synced = (page, server) => {
  assert.deepEqual(content(page.state()), content(server.planner));
  assert.equal(page.unsent().waiting, 0);
};
const sentences = (page) => page.unsent().problems.map(({ sentence }) => sentence);

test("an edit shows at once and reaches the server once", async () => {
  const { server, page } = await setup();
  const result = await page.edit(create(" Call Ana "));
  assert.equal(result.ok, true);
  assert.deepEqual(titles(page), ["Call Ana"]);
  assert.equal(server.planner.order.length, 0);
  await calm();
  assert.deepEqual(server.planner.order, [result.id]);
  synced(page, server);
});

test("offline edits survive a restart of the page and arrive in order", async () => {
  const { server, browser, tab, page } = await setup();
  browser.online = false;
  const { id } = await page.edit(create("Trip"));
  await page.edit(create("Pack", { parent: id, schedule: { horizon: "day", date: "2027-01-14" } }));
  await page.edit({ op: "update_task", task: id, title: "Trip to Rome", add_tags: ["#travel"] });
  await calm();
  assert.equal(page.connection(), "offline");
  assert.equal(page.unsent().waiting, 3);
  tab.close();

  const again = browser.open().outbox;
  await again.refresh();
  assert.equal(again.isLoaded(), true);
  assert.equal(again.connection(), "offline");
  assert.deepEqual(titles(again), ["Trip to Rome", "Pack"]);
  assert.deepEqual(again.state().tasks.get(id).progress, { completed: 0, total: 1 });
  browser.online = true;
  await again.refresh();
  assert.deepEqual(server.applied.map(({ op }) => op), ["create_task", "create_task", "update_task"]);
  synced(again, server);
});

test("an unanswered request is repeated unchanged and counts once", async () => {
  const { server, browser, tab, page } = await setup();
  let lost = 0;
  browser.fate = (path) => (path === "/api/apply" && lost++ < 3 ? "lose reply" : "answer");
  await page.edit(create("Once"));
  await calm();
  assert.equal(server.planner.order.length, 1);
  assert.equal(page.unsent().waiting, 1);
  // Even if the page is closed in between, and the server restarts.
  tab.close();
  server.restart();
  const again = browser.open().outbox;
  for (let round = 0; round < 3; round++) await again.refresh();
  assert.equal(server.applied.length, 1);
  assert.equal(server.receipts.size, 1);
  synced(again, server);
});

test("a tab closed at any point loses nothing", async () => {
  for (const moment of ["/api/apply", "/api/planner"]) {
    const { server, browser, tab, page } = await setup();
    browser.fate = (path) => {
      if (path.startsWith(moment)) tab.close();
      return "answer";
    };
    await page.edit(create("Kept"));
    await calm();
    browser.fate = () => "answer";
    const again = browser.open().outbox;
    await again.refresh();
    assert.deepEqual(titles(again), ["Kept"]);
    assert.equal(server.applied.length, 1);
    synced(again, server);
  }
});

test("an edit whose answer is lost for longer than the server remembers is not made twice", async () => {
  const { clock, server, browser, page } = await setup();
  browser.fate = (path) => (path === "/api/apply" ? "lose reply" : "answer");
  const { id } = await page.edit(create("Old"));
  await calm();
  browser.online = false;
  browser.fate = () => "answer";
  await page.edit({ op: "set_priority", task: id, priority: true });
  clock.now += 45 * DAY;
  server.receipts.clear();
  browser.online = true;
  await page.refresh();
  assert.deepEqual(titles(page), ["Old"]);
  assert.equal(server.applied.length, 2);
  synced(page, server);
});

test("changes to different fields are both kept", async () => {
  const { server, browser, page } = await setup({ prepare: (server) => server.elsewhere(create("Draft"), "1") });
  browser.online = false;
  await page.edit({ op: "set_deadline", task: "1", deadline: "2027-01-20" });
  // An editor sends every field, but only one of them was edited.
  await page.edit({ op: "update_task", task: "1", title: "Draft", notes: "Mine" });
  server.elsewhere({ op: "update_task", title: "Report" }, "1");
  browser.online = true;
  await page.refresh();
  const task = server.planner.tasks.get("1");
  assert.deepEqual([task.title, task.notes, task.deadline], ["Report", "Mine", "2027-01-20"]);
  synced(page, server);
});

test("the later edit of the same field wins, whenever it arrives", async () => {
  for (const [hours, kept] of [[1, "Mine"], [3, "Theirs"]]) {
    const { clock, server, browser, page } = await setup({ prepare: (server) => server.elsewhere(create("Draft"), "1") });
    browser.online = false;
    clock.now += 2 * HOUR;
    await page.edit({ op: "update_task", task: "1", title: "Mine", notes: "My notes" });
    const start = clock.now - 2 * HOUR;
    clock.now += 2 * HOUR;
    server.elsewhere({ op: "update_task", title: "Theirs" }, "1", start + hours * HOUR);
    browser.online = true;
    await page.refresh();
    const task = server.planner.tasks.get("1");
    assert.deepEqual([task.title, task.notes], [kept, "My notes"]);
    synced(page, server);
    // Nothing is dropped without a word.
    assert.deepEqual(page.unsent().problems.map(({ text }) => text), kept === "Mine" ? [] : ["Mine"]);
    for (const { key } of page.unsent().problems) await page.dismiss(key);
    assert.deepEqual(page.unsent().problems, []);
  }
});

test("several offline edits of one field do not conflict with each other", async () => {
  const { server, browser, page } = await setup({ prepare: (server) => server.elsewhere(create("Draft"), "1") });
  browser.online = false;
  for (const date of ["2027-01-14", "2027-01-15", "2027-01-16"]) {
    await page.edit({ op: "set_schedule", task: "1", schedule: { horizon: "day", date } });
  }
  browser.online = true;
  await page.refresh();
  assert.equal(server.planner.tasks.get("1").scheduled_start, "2027-01-16");
  assert.ok(!browser.log.includes("/api/edited"));
  synced(page, server);
});

test("notes written apart keep both texts", async () => {
  const { server, browser, page } = await setup({ prepare: (server) => server.elsewhere(create("Draft"), "1") });
  browser.online = false;
  await page.edit({ op: "update_task", task: "1", notes: "Mine" });
  await page.edit({ op: "update_task", task: "1", notes: "Mine, longer" });
  server.elsewhere({ op: "update_task", notes: "Theirs" }, "1");
  browser.online = true;
  await page.refresh();
  assert.equal(server.planner.tasks.get("1").notes, `Mine, longer${DIVIDER}Theirs`);
  synced(page, server);
  // Someone tidies them. An editor that was open since before must not undo that.
  server.elsewhere({ op: "update_task", notes: "Tidy" }, "1");
  await page.refresh();
  await page.edit({ op: "update_task", task: "1", notes: "Mine, longer!", base: { notes: "Mine, longer" } });
  await calm();
  assert.equal(server.planner.tasks.get("1").notes, `Mine, longer!${DIVIDER}Tidy`);
  // Closing an editor without a change changes nothing.
  assert.equal((await page.edit({ op: "update_task", task: "1", notes: "Tidy", base: { notes: "Tidy" } })).undo, null);
});

test("an edit that no longer fits is reported and does not hold up the others", async () => {
  const { server, browser, page } = await setup({
    prepare(server) {
      server.board("9");
      for (const id of ["1", "2", "3"]) server.elsewhere(create(`Task ${id}`), id);
    },
  });
  browser.online = false;
  await page.edit({ op: "update_task", task: "1", notes: "Long thoughts" });
  await page.edit({ op: "assign_task", task: "2", project: { id: "9", column: "1" } });
  await page.edit(create("On a board", { project: { id: "9" }, parent: "1" }));
  await page.edit({ op: "set_priority", task: "3", priority: true });
  server.remove("1");
  server.planner = { ...server.planner, projects: [] };
  server.counter += 1;
  browser.online = true;
  await page.refresh();
  assert.equal(server.planner.tasks.get("3").priority, true);
  assert.ok(titles(page).includes("On a board"));
  assert.deepEqual(sentences(page), [
    "The new notes of “Task 1” were not saved. The task is no longer in the planner.",
    "The new board of “Task 2” was not saved. The board is no longer in the planner.",
    "“On a board” was added on its own. The task it belonged to is no longer in the planner.",
  ]);
  assert.equal(page.unsent().problems[0].text, "Long thoughts");
  synced(page, server);
});

test("impossible changes are refused before they are stored", async () => {
  const { page, server } = await setup({ prepare: (server) => server.elsewhere(create("One"), "1") });
  await page.edit(create("Two", { parent: "1" }));
  await calm();
  const [, two] = page.state().order;
  for (const change of [
    create("  "),
    create("x".repeat(1001)),
    create("Late", { schedule: { horizon: "day", date: "2027-02-30" } }),
    { op: "update_task", task: "1", notes: "é".repeat(32769) },
    { op: "set_parent", task: "1", parent: two },
    { op: "set_schedule", task: "1", schedule: { horizon: "day", date: "2027-01-14", start: "11:00", end: "10:00" } },
    { op: "set_priority", task: "77", priority: true },
  ]) {
    const { ok, problem } = await page.edit(change);
    assert.deepEqual([ok, typeof problem], [false, "string"], JSON.stringify(change).slice(0, 80));
  }
  assert.equal(page.unsent().waiting, 0);
  synced(page, server);
});

test("undo takes back an edit wherever it is", async () => {
  const { server, browser, page } = await setup();
  // Not sent.
  browser.online = false;
  const unsent = await page.edit(create("Unsent"));
  assert.deepEqual(await page.undo(unsent.undo), { ok: true });
  assert.deepEqual(titles(page), []);
  browser.online = true;
  await page.refresh();
  assert.equal(server.applied.length, 0);
  // Sent, but nobody knows whether it arrived.
  for (const fate of ["lose request", "lose reply"]) {
    browser.fate = (path) => (path === "/api/apply" ? fate : "answer");
    const unknown = await page.edit(create("Unknown"));
    await calm();
    assert.deepEqual(await page.undo(unknown.undo), { ok: true });
    assert.deepEqual(titles(page), []);
    await calm();
    // The answer to the undo is lost as well.
    let lost = false;
    browser.fate = (path) => (path === "/api/undo" && !lost ? ((lost = true), "lose reply") : "answer");
    await page.refresh();
    await page.refresh();
    assert.deepEqual(server.planner.order, []);
    synced(page, server);
    assert.deepEqual(page.unsent().problems, []);
  }
  // Sent.
  browser.fate = () => "answer";
  const sent = await page.edit(create("Sent"));
  await calm();
  assert.deepEqual(server.planner.order, [sent.id]);
  assert.deepEqual(await page.undo(sent.undo), { ok: true });
  synced(page, server);
  assert.equal((await page.undo(sent.undo)).ok, false);
});

test("an undo pressed at any moment while an edit is being sent loses nothing", async () => {
  for (let turns = 0; turns < 40; turns++) {
    const { server, page } = await setup({ prepare: (server) => server.elsewhere(create("Kept"), "1") });
    const { undo } = await page.edit({ op: "set_priority", task: "1", priority: true });
    for (let turn = 0; turn < turns; turn++) await null;
    assert.equal((await page.undo(undo)).ok, true, `after ${turns}`);
    await calm();
    assert.equal(server.planner.tasks.get("1").priority, false, `after ${turns}`);
    synced(page, server);
    assert.deepEqual(page.unsent().problems, []);
  }
});

test("an undo that comes too late says so", async () => {
  const { server, browser, page } = await setup();
  browser.fate = (path) => (path === "/api/apply" ? "lose reply" : "answer");
  const { undo } = await page.edit(create("Saved"));
  await calm();
  await page.undo(undo);
  server.restart();
  browser.fate = () => "answer";
  await page.refresh();
  assert.deepEqual(titles(page), ["Saved"]);
  assert.deepEqual(sentences(page), ["“Saved” was already saved and could not be undone."]);
  // Nor can something be taken back that a later edit needs.
  browser.online = false;
  const parent = await page.edit(create("Parent"));
  await page.edit(create("Child", { parent: parent.id }));
  assert.equal((await page.undo(parent.undo)).ok, false);
  assert.deepEqual(titles(page), ["Saved", "Parent", "Child"]);
});

test("a repeating task can be completed for days without the server", async () => {
  const daily = { horizon: "day", date: "2027-01-13", start: "09:00", end: "09:30", repeat: "daily" };
  const { clock, server, browser, page } = await setup({ prepare: (server) => server.elsewhere(create("Stretch", { schedule: daily }), "1") });
  browser.online = false;
  const days = ["2027-01-13", "2027-01-14", "2027-01-15"];
  for (const today of days) {
    assert.equal(page.state().today, today);
    const open = [...page.state().tasks.values()].filter((task) => !task.completed);
    assert.deepEqual(open.map((task) => task.scheduled_start), [today]);
    await page.edit({ op: "set_completion", task: open[0].id, completed: true });
    clock.now += DAY;
    page.tick();
  }
  browser.online = true;
  await page.refresh();
  assert.deepEqual([...server.planner.tasks.values()].map((task) => task.completed_on), [...days, null]);
  synced(page, server);
});

test("a wrong clock does not matter", async () => {
  for (const ahead of [-400 * DAY, 400 * DAY]) {
    const { server, browser, page } = await setup({ ahead });
    assert.equal(page.state().today, "2027-01-13");
    browser.online = false;
    const { id } = await page.edit(create("Now"));
    await page.edit({ op: "set_completion", task: id, completed: true });
    browser.online = true;
    await page.refresh();
    assert.equal(server.planner.tasks.get(id).completed_on, "2027-01-13");
    synced(page, server);
  }
});

test("a restored server gets the edits that it does not have", async () => {
  const { server, browser, page } = await setup({ prepare: (server) => server.elsewhere(create("Old"), "1") });
  const backup = { planner: server.planner, times: new Map(server.times) };
  browser.fate = (path) => (path === "/api/apply" ? "lose reply" : "answer");
  await page.edit(create("New"));
  await page.edit({ op: "set_priority", task: "1", priority: true });
  await calm();
  assert.equal(server.applied.length, 1);
  server.restore(backup);
  browser.fate = () => "answer";
  await page.refresh();
  assert.deepEqual(titles(page), ["Old", "New"]);
  assert.equal(server.planner.tasks.get("1").priority, true);
  synced(page, server);
});

test("answers that are not the server's change nothing", async () => {
  const { server, browser, page } = await setup();
  for (const answer of [
    { status: 200, body: "<html>" },
    { status: 200, body: {} },
    { status: 404, body: null },
    { status: 403, body: null },
    { status: 502, body: null },
    { status: 503, body: { code: "profile_busy" } },
  ]) {
    browser.fate = () => answer;
    await page.edit(create(`Waits for ${answer.status}`));
    await calm();
    assert.notEqual(page.connection(), "ready");
    assert.deepEqual(page.unsent().problems, []);
  }
  browser.fate = () => "answer";
  await page.refresh();
  assert.equal(server.planner.order.length, 6);
  synced(page, server);
});

test("an edit that the server cannot store does not block the queue for ever", async () => {
  const { server, browser, page } = await setup();
  browser.fate = (path, body) =>
    (body?.request?.operations[0].title === "Poison" ? { status: 500, body: { code: "storage_error" } } : "answer");
  await page.edit(create("Poison"));
  await page.edit(create("Fine"));
  for (let round = 0; round < 6; round++) await page.refresh();
  assert.deepEqual(titles(page), ["Fine"]);
  assert.deepEqual(sentences(page), ["“Poison” was not added. The server could not store it."]);
  synced(page, server);
});

test("signing out elsewhere hides the planner and keeps the edits", async () => {
  const { server, browser, tab, page } = await setup();
  browser.online = false;
  await page.edit(create("Unsent"));
  server.key = "new";
  browser.online = true;
  await page.refresh();
  assert.equal(page.connection(), "signed-out");
  assert.equal(page.isLoaded(), false);
  assert.deepEqual(titles(page), []);
  assert.equal(page.unsent().waiting, 1);
  assert.equal((await page.edit(create("Refused"))).ok, false);
  tab.close();
  // Also after opening the page again without a connection.
  browser.online = false;
  const again = browser.open().outbox;
  await again.refresh();
  assert.equal(again.connection(), "signed-out");
  browser.online = true;
  assert.equal(await again.signIn("wrong"), "That key is not right.");
  assert.equal(await again.signIn("new"), "");
  assert.deepEqual(titles(again), ["Unsent"]);
  synced(again, server);
});

test("signing out deletes everything, also in other tabs", async () => {
  const { browser, page } = await setup();
  const other = browser.open().outbox;
  await other.refresh();
  await page.edit(create("Sent"));
  await calm();
  assert.deepEqual(titles(other), ["Sent"]);
  browser.fate = (path) => (path === "/api/apply" ? "lose request" : "answer");
  await page.edit(create("Unsent"));
  await calm();
  assert.equal(await page.signOut(), "");
  await calm();
  assert.equal(other.isLoaded(), false);
  assert.equal(other.connection(), "signed-out");
  const { copy, edits } = await browser.storage.load({ generation: "any", counter: "1" });
  assert.deepEqual([copy, edits], [null, []]);
});

test("tabs share their edits and send each once", async () => {
  for (const locks of [true, false]) {
    const { server, browser, page } = await setup({ locks });
    const other = browser.open().outbox;
    await other.refresh();
    browser.online = false;
    await Promise.all(["A", "B", "C"].flatMap((title) => [page.edit(create(`${title}1`)), other.edit(create(`${title}2`))]));
    await calm();
    assert.equal(titles(page).length, 6);
    assert.deepEqual(titles(page), titles(other));
    browser.online = true;
    await Promise.all([page.refresh(), other.refresh()]);
    await calm();
    assert.equal(server.applied.length, 6);
    assert.equal(server.receipts.size, 6);
    synced(page, server);
    synced(other, server);
  }
});

test("views can tell by the objects what changed", async () => {
  const { server, browser, page } = await setup({ prepare: (server) => server.board("50") });
  const other = browser.open().outbox;
  const [a, b] = [(await page.edit(create("A"))).id, (await page.edit(create("B"))).id];
  await calm();
  await other.refresh();
  for (const seen of [page, other]) {
    const before = seen.state();
    browser.online = false;
    await seen.refresh();
    assert.equal(seen.connection(), "offline");
    browser.online = true;
    await seen.refresh();
    for (const part of ["tasks", "projects", "today"]) assert.equal(seen.state()[part], before[part], part);
  }
  const before = [page, other].map((seen) => seen.state());
  await page.edit({ op: "set_priority", task: a, priority: true });
  await calm();
  for (const [index, seen] of [page, other].entries()) {
    assert.notEqual(seen.state().tasks, before[index].tasks);
    assert.notEqual(seen.state().tasks.get(a), before[index].tasks.get(a));
    assert.equal(seen.state().tasks.get(b), before[index].tasks.get(b));
    synced(seen, server);
  }
});

test("a browser that cannot store an edit says so", async () => {
  const { browser, page } = await setup();
  const { update } = browser.storage;
  browser.storage.update = async (work) => {
    const written = work({ meta: { held: {}, sent: [] }, edits: [] });
    if (written?.add) throw new Error("QuotaExceededError");
    return update(work);
  };
  const error = console.error;
  console.error = () => {};
  const { ok, problem } = await page.edit(create("Big"));
  console.error = error;
  assert.deepEqual([ok, problem], [false, "This browser has no room to keep the change, so it was not saved."]);
  assert.deepEqual(titles(page), []);
});

test("a first visit without a connection waits for one", async () => {
  const server = new Server(() => 0);
  const browser = new Browser(server);
  browser.online = false;
  const page = browser.open().outbox;
  await page.refresh();
  assert.deepEqual([page.isLoaded(), page.connection()], [false, "offline"]);
});
