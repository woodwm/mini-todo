// A server, a network and a browser to try the page's outbox with.
import { createHash } from "node:crypto";
import { apply, Refused, reordered, withColumns } from "../edits.js";
import { empty } from "../model.js";
import { createOutbox } from "../outbox.js";
import { memory } from "../storage.js";

export const START = Date.UTC(2027, 0, 13, 10);
export const HOUR = 3_600_000;
export const DAY = 24 * HOUR;
const hex = (text) => createHash("sha256").update(text).digest("hex");
const day = (time) => new Date(time).toISOString().slice(0, 10);

/** A generator of repeatable random numbers. */
export function dice(seed) {
  let state = seed;
  const random = () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), state | 1);
    mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), mixed | 61);
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
  return {
    chance: (odds) => random() < odds,
    below: (limit) => Math.floor(random() * limit),
    pick: (list) => list[Math.floor(random() * list.length)],
  };
}

const FIELDS = {
  update_task: ["title", "notes", "tags"],
  set_completion: ["done"],
  set_priority: ["priority"],
  set_schedule: ["when"],
  set_recurrence: ["when"],
  set_deadline: ["deadline"],
  assign_task: ["board"],
  set_parent: ["parent"],
  create_task: ["title"],
  order_tasks: ["order"],
  delete_task: ["removed"],
};
const BOARD_FIELDS = { create_project: ["name", "columns"], rename_project: ["name"], delete_project: ["name"], set_columns: ["columns"] };

class Refusal extends Error {
  constructor(status, code) {
    super(code);
    Object.assign(this, { status, code });
  }
}

/** Behaves like web.rs and bearing-core towards the page. */
export class Server {
  constructor(time) {
    this.time = time;
    this.counter = 1;
    this.generation = hex("first").slice(0, 32);
    this.key = "key";
    this.planner = { ...empty(), projects: [] };
    this.receipts = new Map();
    this.history = [];
    this.times = new Map();
    this.applied = [];
    this.next = 1;
  }

  now() {
    return Math.floor(this.time() / 1000);
  }

  /** Use a new planner state and give everything that differs a new revision. */
  adopt(next, at, fields) {
    const before = this.planner;
    this.counter += 1;
    const revision = String(this.counter);
    const boards = new Set();
    for (const [id, task] of next.tasks) {
      const old = before.tasks.get(id);
      if (old && JSON.stringify(old) === JSON.stringify(task)) continue;
      next.tasks.set(id, { ...task, revision });
      for (const board of [old?.project_id, task.project_id]) boards.add(board);
      const times = this.times.get(id) ?? {};
      for (const field of fields) times[field] = at;
      this.times.set(id, times);
    }
    for (const [id, old] of before.tasks) if (!next.tasks.has(id)) boards.add(old.project_id);
    const projects = next.projects.map((board) => {
      const old = before.projects.find(({ id }) => id === board.id);
      const edited = !old || JSON.stringify({ ...old, revision: "" }) !== JSON.stringify({ ...board, revision: "" });
      return edited || boards.has(board.id) ? { ...board, revision } : board;
    });
    this.planner = { ...next, projects };
  }

  /** Note when a board was edited, like `adopt` does for tasks. */
  edited(id, op, at) {
    const times = this.times.get(`board ${id}`) ?? {};
    for (const field of BOARD_FIELDS[op]) times[field] = at;
    this.times.set(`board ${id}`, times);
  }

  board(id, columns = ["0", "1"]) {
    const board = { id, name: `Board ${id}`, favourite: false, revision: String(++this.counter), columns: columns.map((id) => ({ id, name: id, color: 0 })) };
    this.planner = { ...this.planner, projects: [...this.planner.projects, board] };
  }

  /** What another device did, and when. */
  elsewhere(change, id, at = this.time()) {
    const edit = { id, change, base: { notes: this.planner.tasks.get(id)?.notes }, day: day(at), next: this.occurrence(id) };
    this.adopt(apply(this.planner, edit), at, FIELDS[change.op]);
  }

  /** What another device did to a board. */
  board_elsewhere(change, id, at = this.time()) {
    const op = change.op.endsWith("_project") ? change.op : "set_columns";
    this.adopt(apply(this.planner, { id, board: true, change }), at, []);
    this.edited(id, op, at);
  }

  remove(id) {
    const tasks = new Map([...this.planner.tasks].filter(([other]) => other !== id));
    for (const [other, task] of tasks) if (task.parent_id === id) tasks.set(other, { ...task, parent_id: null });
    this.adopt({ ...this.planner, tasks, order: this.planner.order.filter((other) => other !== id) }, this.time(), ["parent"]);
  }

  restart() {
    this.history = [];
  }

  /** Go back to an earlier planner, as restoring a backup does. */
  restore({ planner, times }) {
    this.planner = planner;
    this.times = new Map(times);
    this.generation = hex(`${this.generation} restored`).slice(0, 32);
    this.receipts.clear();
    this.restart();
  }

  occurrence(id) {
    const number = BigInt(`0x${hex(`bearing-occurrence/${id}`).slice(0, 16)}`);
    return String(10n ** 15n + (number % (2n ** 53n - 10n ** 15n)));
  }

  handle(path, body, session) {
    const url = new URL(path, "http://test");
    if (url.pathname === "/api/sign-in") {
      if (body.key !== this.key) throw new Refusal(401);
      session.key = this.key;
      return { status: 204, body: null };
    }
    if (url.pathname === "/api/sign-out") {
      session.key = null;
      return { status: 204, body: null };
    }
    if (session.key !== this.key) throw new Refusal(401);
    const routes = {
      "/api/planner": () => this.answer(url.searchParams),
      "/api/edited": () => this.times.get(url.searchParams.get("task") ?? `board ${url.searchParams.get("project")}`) ?? {},
      "/api/apply": () => this.apply(body),
      "/api/undo": () => this.undo(body.change),
    };
    return { status: 200, body: structuredClone(routes[url.pathname]()) };
  }

  answer(query) {
    const { tasks, order, projects } = this.planner;
    const held = query.get("generation") === this.generation ? Number(query.get("counter")) : null;
    const known = held !== null && held <= this.counter;
    const news = !known || held < this.counter;
    return {
      generation: this.generation,
      counter: String(this.counter),
      today: day(this.time()),
      now: this.now(),
      changes: news ? {
        full: !known,
        order,
        tasks: [...tasks.values()].filter((task) => !known || Number(task.revision) > held),
        projects,
      } : null,
    };
  }

  apply({ request, origin }) {
    const [stamp] = request.request_id.split("-").map(Number);
    if (stamp > this.now() || stamp <= this.now() - 30 * 86_400) throw new Refusal(422, "request_expired");
    if (request.generation !== this.generation) throw new Refusal(409, "profile_generation_changed");
    const receipt = this.receipts.get(request.request_id);
    if (receipt) {
      if (receipt.request !== JSON.stringify(request)) throw new Refusal(409, "idempotency_conflict");
      return { ...receipt.result, status: receipt.undone ? "undone" : "already_applied", replayed: true };
    }
    for (const { target, parent, project } of request.operations) {
      for (const wanted of [target, parent].filter(Boolean)) {
        const task = this.planner.tasks.get(wanted.id);
        if (!task) throw new Refusal(410, "task_not_found");
        if (task.revision !== wanted.expected_revision) throw new Refusal(409, "revision_conflict");
      }
      if (project) {
        const board = this.planner.projects.find(({ id }) => id === project.id);
        if (!board) throw new Refusal(410, "project_not_found");
        if (board.revision !== project.expected_revision) throw new Refusal(409, "revision_conflict");
      }
    }
    if (request.operations.length > 2) throw new Refusal(422, "batch_limit_exceeded");
    const before = this.planner;
    const at = Math.min(origin.at, this.time());
    const operations = request.operations.map((operation) => this.perform(operation, origin, at));
    const change_set = { id: hex(request.request_id), operations };
    const changed = operations.some((operation) => operation.changed);
    if (changed) {
      this.history.push({ id: change_set.id, before, after: this.planner, receipt: request.request_id });
      this.applied.push(request.operations[0]);
    }
    const result = { status: changed ? "applied" : "unchanged", change_set };
    this.receipts.set(request.request_id, { request: JSON.stringify(request), result });
    return result;
  }

  perform({ target, parent, project, ...change }, origin, at) {
    const before = this.planner;
    const { op } = change;
    if (op in BOARD_FIELDS) {
      const id = project?.id ?? origin.id;
      if (op === "create_project" && before.projects.some((board) => board.id === id)) throw new Refusal(422, "invalid_id");
      const after = op === "set_columns" ? withColumns(before, id, change.columns) : apply(before, { id, board: true, change });
      const changed = JSON.stringify(after.projects) !== JSON.stringify(before.projects);
      if (changed) {
        this.adopt(after, at, []);
        this.edited(id, op, at);
      }
      return { project_id: id, changed };
    }
    if (parent !== undefined) change.parent = parent && parent.id;
    if (project !== undefined) change.project = project && { id: project.id, column: project.column_id };
    const id = target?.id ?? origin.id;
    if (!target && before.tasks.has(id)) throw new Refusal(422, "invalid_id");
    const now = day(this.time());
    let after;
    try {
      const base = { notes: before.tasks.get(id)?.notes };
      if (op === "order_tasks") {
        if (change.tasks.some((other) => !before.tasks.has(other))) throw new Refusal(410, "task_not_found");
        after = { ...before, order: reordered(before.order, change.tasks) };
      } else after = apply(before, { id, change, base, day: origin.day < now ? origin.day : now, next: this.occurrence(id) });
    } catch (error) {
      if (error instanceof Refused) throw new Refusal(422, error.code);
      throw error;
    }
    const seen = ({ tasks, order }) => JSON.stringify([tasks.get(id), order]);
    const changed = seen(after) !== seen(before);
    if (changed) this.adopt({ ...after, tasks: new Map(after.tasks) }, at, FIELDS[op]);
    return { task_id: id, changed };
  }

  undo(change) {
    const last = this.history.at(-1);
    if (last?.id !== change || last.after !== this.planner) throw new Refusal(409, "undo_conflict");
    this.history.pop();
    this.receipts.get(last.receipt).undone = true;
    this.adopt({ ...last.before, tasks: new Map(last.before.tasks) }, this.time(), []);
    return { status: "undone" };
  }
}

/** One browser: its storage, cookie, clock and connection, shared by its tabs. */
export class Browser {
  constructor(server, { storage = memory(), locks = true, ahead = 0 } = {}) {
    Object.assign(this, { server, storage, locks, ahead });
    this.session = { key: server.key };
    this.tabs = [];
    this.queue = Promise.resolve();
    this.sequence = 0;
    this.log = [];
    this.online = true;
    // Decides per request: "answer", "lose request", "lose reply" or an answer to give instead.
    this.fate = () => "answer";
  }

  async request(path, body) {
    await null;
    const fate = this.online ? this.fate(path, body) : "lose request";
    if (fate === "lose request") throw new TypeError("Failed to fetch");
    if (typeof fate === "object") return fate;
    this.log.push(path.split("?")[0]);
    let answer;
    try {
      answer = this.server.handle(path, structuredClone(body), this.session);
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      answer = { status: error.status, body: { code: error.code } };
    }
    await null;
    if (fate === "lose reply") throw new TypeError("Failed to fetch");
    return answer;
  }

  open() {
    const tab = { closed: false, timers: [], listeners: [] };
    // A closed tab neither gets answers nor writes anything any more.
    const alive = async (work) => {
      const result = await work();
      return tab.closed ? new Promise(() => {}) : result;
    };
    const { storage } = this;
    tab.outbox = createOutbox({
      openStorage: async () => ({
        lasting: true,
        load: (held) => alive(() => storage.load(held)),
        update: (work) => (tab.closed ? new Promise(() => {}) : alive(() => storage.update(work))),
        clear: () => alive(() => storage.clear()),
      }),
      request: (path, body) => (tab.closed ? new Promise(() => {}) : alive(() => this.request(path, body))),
      clock: () => this.server.time() + this.ahead,
      day,
      offset: () => 0,
      random: () => hex(`${this.sequence++}`).slice(0, 32),
      digest: async (text) => new Uint8Array(createHash("sha256").update(text).digest()),
      exclusive: (work) => {
        if (!this.locks) return work();
        // Closing a tab releases its lock.
        const result = this.queue.then(() => (tab.closed ? undefined : Promise.race([work(), tab.gone])));
        this.queue = result.catch(() => {});
        return result;
      },
      announce: () => {
        for (const other of this.tabs) if (other !== tab && !other.closed) other.listeners.forEach((call) => queueMicrotask(call));
      },
      listen: (call) => tab.listeners.push(call),
      later: (work) => tab.timers.push(work),
    });
    tab.gone = new Promise((resolve) => { tab.close = () => { tab.closed = true; resolve(); }; });
    this.tabs.push(tab);
    return tab;
  }
}

/** Let everything that was begun come to an end. */
export async function calm() {
  for (let turn = 0; turn < 3; turn++) await new Promise((resolve) => setImmediate(resolve));
}

/** A server, a signed-in browser and one open tab. */
export async function setup(options = {}) {
  const clock = { now: START };
  const server = new Server(() => clock.now);
  options.prepare?.(server);
  const browser = new Browser(server, options);
  const tab = browser.open();
  await tab.outbox.refresh();
  return { clock, server, browser, tab, page: tab.outbox };
}

export const titles = (page) => page.state().order.map((id) => page.state().tasks.get(id).title);
export const create = (title, more = {}) => ({ op: "create_task", title, ...more });

/** The tasks without what only the server knows. */
export const content = (planner) => planner.order.map((id) => {
  const { revision, ...task } = planner.tasks.get(id);
  return task;
}).concat(planner.projects.map(({ id, name, columns }) => ({ id, name, columns })));
