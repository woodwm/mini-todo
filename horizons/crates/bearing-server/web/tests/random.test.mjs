// Random edits on two tabs and another device, over a network that loses
// requests and answers, with a server that restarts. Afterwards the page must
// show what the server has, and every edit must have happened exactly once.
import assert from "node:assert/strict";
import { test } from "node:test";
import { calm, content, create, DAY, dice, HOUR, setup } from "./support.mjs";

const SEEDS = Number(process.env.SEEDS ?? 150);
const DATES = ["2027-01-10", "2027-01-13", "2027-01-14", "2027-01-31"];

async function run(seed) {
  const { chance, below, pick } = dice(seed);
  const { clock, server, browser } = await setup({
    locks: chance(0.7),
    ahead: pick([0, -3 * DAY, 9 * HOUR]),
    prepare(server) {
      server.board("9");
      server.elsewhere(create("First"), "1");
      server.elsewhere(create("Daily", { schedule: { horizon: "day", date: "2027-01-13", repeat: "daily" } }), "2");
    },
  });
  // Every edit leaves a mark of its own, by which it can be found again.
  const created = new Map();
  const tags = new Map();
  const texts = new Map();
  const removed = new Set();
  let mark = 0;
  let weather = 0;
  browser.fate = (path) => {
    if (path === "/api/sign-in") return "answer";
    if (chance(weather)) return pick(["lose request", "lose reply", "lose reply", { status: 502, body: null }]);
    return "answer";
  };

  const someone = (planner) => (planner.order.length ? pick(planner.order) : null);
  const shuffled = (order, task) => {
    const some = order.filter((id) => id !== task && chance(0.5));
    some.splice(below(some.length + 1), 0, task);
    return some;
  };
  async function actOnBoard(page, name) {
    const board = pick(page.state().projects);
    const column = board && pick(board.columns);
    const result = await page.edit(!board ? { op: "create_project", name, style: 0, columns: [{ id: "0", name: "To do", color: 0 }] } : pick([
      () => ({ op: "create_project", name, style: 0, columns: [{ id: "0", name: "To do", color: 0 }] }),
      () => ({ op: "rename_project", board: board.id, name }),
      () => ({ op: "delete_project", board: board.id }),
      () => ({ op: "add_column", board: board.id, name, color: below(6) }),
      () => ({ op: "rename_column", board: board.id, column: column.id, name }),
      () => ({ op: "color_column", board: board.id, column: column.id, color: below(6) }),
      () => ({ op: "move_column", board: board.id, column: column.id, order: shuffled(board.columns.map(({ id }) => id), column.id) }),
      () => ({ op: "remove_column", board: board.id, column: column.id }),
    ])());
    assert.ok(result.ok || result.problem === "A board needs at least one column." || !page.state().projects.includes(board), result.problem);
    if (result.ok && result.undo && chance(0.2)) await page.undo(result.undo);
  }
  async function act(tab) {
    const page = tab.outbox;
    const task = someone(page.state());
    const name = `m${++mark}`;
    if (!task) return page.edit(create("Something"));
    if (chance(0.2)) return actOnBoard(page, name);
    const change = pick([
      () => ({ op: "delete_task", task }),
      () => ({ op: "place_task", task, order: shuffled(page.state().order, task) }),
      () => ({ op: "place_task", task, order: shuffled(page.state().order, task), project: { id: "9", column: pick(["0", "1"]) } }),
      () => create(name, {
        ...(chance(0.4) && { parent: task }),
        ...(chance(0.3) && { project: { id: "9", column: pick(["0", "1", null]) } }),
        ...(chance(0.5) && { schedule: { horizon: "day", date: pick(DATES), repeat: pick(["off", "daily", "monthly"]) } }),
      }),
      () => ({ op: "update_task", task, add_tags: [name] }),
      () => {
        const { notes } = page.state().tasks.get(task);
        return { op: "update_task", task, notes: `${notes} ${name}`, base: { notes } };
      },
      () => ({ op: "set_completion", task, completed: chance(0.7) }),
      () => ({ op: "set_priority", task, priority: chance(0.5) }),
      () => ({ op: "set_deadline", task, deadline: pick([null, ...DATES]) }),
      () => ({ op: "set_schedule", task, schedule: pick([{ horizon: "inbox" }, { horizon: "week", date: pick(DATES) }, { horizon: "day", date: pick(DATES) }]) }),
      () => ({ op: "set_parent", task, parent: chance(0.5) ? someone(page.state()) : null }),
      () => ({ op: "assign_task", task, project: chance(0.5) ? { id: "9", column: pick(["0", "1"]) } : null }),
    ])();
    const result = await page.edit(change);
    if (!result.ok) {
      // A task cannot be its own parent, and the task may just have disappeared.
      assert.ok(change.op === "set_parent" || change.project || !page.state().tasks.has(task), result.problem);
      return;
    }
    if (chance(0.15) && result.undo) {
      const undone = await page.undo(result.undo);
      // Whether it was in time or not, the page said so.
      if (undone.ok) return;
    }
    if (change.op === "delete_task") removed.add(task);
    if (change.op === "create_task") created.set(name, result.id);
    if (change.add_tags) tags.set(name, result.id);
    if (change.notes !== undefined) texts.set(name, result.id);
  }
  function elsewhere() {
    const board = server.planner.projects.length && pick(server.planner.projects);
    if (board && chance(0.2)) {
      return pick([
        () => server.board_elsewhere({ op: "rename_project", name: `d${++mark}` }, board.id),
        () => server.board_elsewhere({ op: "rename_column", column: board.columns[0].id, name: `d${++mark}` }, board.id),
        () => server.board_elsewhere({ op: "delete_project" }, board.id),
      ])();
    }
    const task = someone(server.planner);
    if (!task) return;
    if (chance(0.1)) {
      removed.add(task);
      server.remove(task);
      return;
    }
    const name = `d${++mark}`;
    pick([
      () => server.elsewhere(create(name), String(1000 + mark)),
      () => server.elsewhere({ op: "update_task", title: name }, task),
      () => {
        texts.set(name, task);
        server.elsewhere({ op: "update_task", notes: `${server.planner.tasks.get(task).notes} ${name}` }, task);
      },
      () => server.elsewhere({ op: "set_deadline", deadline: pick(DATES) }, task),
      () => server.elsewhere({ op: "set_completion", completed: chance(0.5) }, task),
    ])();
  }

  browser.open();
  await browser.tabs[1].outbox.refresh();
  for (let step = 0; step < 60; step++) {
    clock.now += below(3 * HOUR);
    if (chance(0.15)) weather = pick([0, 0.3, 1]);
    const slot = below(2);
    await pick([
      () => act(browser.tabs[slot]),
      () => act(browser.tabs[slot]),
      () => act(browser.tabs[slot]),
      () => { act(browser.tabs[slot]); return act(browser.tabs[1 - slot]); },
      elsewhere,
      () => browser.tabs[slot].outbox.refresh(),
      () => calm(),
      () => server.restart(),
      async () => {
        if (!chance(0.3)) return;
        await calm();
        browser.tabs[slot].close();
        browser.tabs[slot] = browser.open();
        browser.tabs.pop();
        await browser.tabs[slot].outbox.refresh();
      },
    ])();
  }
  weather = 0;
  for (let round = 0; round < 3; round++) {
    await calm();
    for (const tab of browser.tabs) await tab.outbox.refresh();
  }

  const about = `seed ${seed}`;
  const { problems } = browser.tabs[0].outbox.unsent();
  for (const { outbox } of browser.tabs) {
    assert.deepEqual(content(outbox.state()), content(server.planner), about);
    assert.equal(outbox.unsent().waiting, 0, about);
    assert.equal(outbox.connection(), "ready", about);
  }
  const gone = (id) => removed.has(id) || !server.planner.tasks.has(id);
  for (const [name, id] of created) {
    const found = server.planner.tasks.get(id);
    assert.ok(found || gone(id), `${about}: ${name} is lost`);
    if (found && !found.title.startsWith("d")) assert.equal(found.title, name, about);
  }
  for (const [name, id] of tags) {
    if (gone(id)) continue;
    assert.equal(server.planner.tasks.get(id).tags.filter((tag) => tag === name).length, 1, `${about}: tag ${name}`);
  }
  for (const [name, id] of texts) {
    if (gone(id)) continue;
    assert.ok(server.planner.tasks.get(id).notes.includes(name), `${about}: text ${name}`);
  }
  assert.equal(new Set(server.planner.order).size, server.planner.tasks.size, about);
  return { applied: server.applied.length, problems: problems.length };
}

test("random edits all arrive once", async () => {
  let applied = 0;
  for (let seed = 1; seed <= SEEDS; seed++) applied += (await run(seed)).applied;
  // Otherwise the test would say nothing.
  assert.ok(applied > SEEDS * 10, String(applied));
});
