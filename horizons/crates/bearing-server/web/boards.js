// The boards, and one board with its columns side by side. The rules follow
// kanban.rs: completed cards stay in place, and a subtask on the same board is
// a card of its own. boardform.js changes boards and their columns.
import { boardForm, newBoard } from "./boardform.js";
import { all, inline, named, project, short } from "./model.js";
import { period } from "./periods.js";
import { state } from "./store.js";
import { $, act, button, checkbox, element, go, icon, iconButton, positions, replace, showCapture } from "./ui.js";

// COLORS in kanban.rs. Any other index means no colour.
const COLORS = ["#8492a6", "#b69a6b", "#9c8dad", "#7797a9", "#769989", "#b88376"];
export const tint = (column) => COLORS[column.color] ?? null;

/** How many cards of each board are done. */
export function tally(tasks) {
  const totals = new Map();
  for (const task of tasks) {
    if (task.project_id === null) continue;
    const count = totals.get(task.project_id) ?? { completed: 0, total: 0 };
    count.total += 1;
    if (task.completed) count.completed += 1;
    totals.set(task.project_id, count);
  }
  return totals;
}

export const done = (count) => (count?.total ? `${count.completed} of ${count.total} done` : "No cards");

/**
 * The cards of each column in board order, and the steps of each task: how many
 * there are, and the first two that have no card of their own on this board.
 */
export function layout(board, tasks) {
  const columns = board.columns.map((column) => ({ ...column, cards: [] }));
  const byId = new Map(columns.map((column) => [column.id, column]));
  const stray = { id: null, name: "No column", color: null, cards: [] };
  const steps = new Map();
  for (const task of tasks) {
    const here = task.project_id === board.id;
    if (here) (byId.get(task.column_id) ?? stray).cards.push(task);
    if (task.parent_id === null) continue;
    const of = steps.get(task.parent_id) ?? { completed: 0, total: 0, preview: [] };
    of.total += 1;
    if (task.completed) of.completed += 1;
    if (!here && of.preview.length < 2) of.preview.push(task);
    steps.set(task.parent_id, of);
  }
  if (stray.cards.length) columns.push(stray);
  return { columns, steps };
}

/**
 * The column that a new card goes to. The current one stays while all of it is
 * in view, otherwise it is the one that shows most.
 */
export function inView(columns, left, width, current) {
  const shown = (column) => Math.min(column.left + column.width, left + width) - Math.max(column.left, left);
  const held = columns.find((column) => column.id === current);
  // Positions can be a fraction of a pixel off.
  if (held && shown(held) > held.width - 2) return current;
  let best = null;
  for (const column of columns) {
    if (!best || shown(column) > shown(best) + 1) best = column;
  }
  return best?.id ?? null;
}

/**
 * The order of a column after dropping `card` at a height. `cards` are the
 * others in the column, from the top: { id, top, height }.
 */
export function dropped(cards, card, y) {
  const at = cards.findIndex(({ top, height }) => y < top + height / 2);
  const order = cards.map(({ id }) => id);
  order.splice(at < 0 ? order.length : at, 0, card);
  return order;
}

/** Everything a card shows, so that an unchanged card can stay as it is. */
export function face(task, steps, today) {
  const plan = [];
  if (task.scheduled_start) {
    plan.push(task.scheduled_start === task.scheduled_end
      ? named(task.scheduled_start, today)
      : `${short(task.scheduled_start)} – ${short(task.scheduled_end)}`);
  } else {
    plan.push(period(task, today));
  }
  if (task.block) plan.push(`${task.block.start}–${task.block.end}`);
  if (task.repeat !== "off") plan.push(`Repeats ${task.repeat}`);
  return {
    title: task.title,
    completed: task.completed,
    priority: task.priority,
    plan: plan.filter(Boolean).join(" · "),
    due: task.deadline && `Due ${inline(task.deadline, today)}`,
    late: task.deadline !== null && !task.completed && task.deadline < today,
    steps: steps?.total ? `${steps.completed} of ${steps.total} steps` : "",
    preview: (steps?.preview ?? []).map(({ title, completed }) => ({ title, completed })),
  };
}

// Where each board was left, so that opening a card and coming back changes
// nothing: { column, left, tops }.
const places = new Map();
function place(id) {
  if (!places.has(id)) places.set(id, { column: null, left: 0, tops: new Map() });
  return places.get(id);
}

/** The column for new cards. Without one the server would use the first. */
function target(board) {
  const { column } = place(board.id);
  return board.columns.find(({ id }) => id === column) ?? board.columns[0];
}

const capture = (board) => {
  const column = target(board);
  return { label: column?.name ?? board.name, change: { project: { id: board.id, column: column?.id ?? null } } };
};

function dot(column) {
  const color = tint(column);
  if (!color) return null;
  const node = element("span", "dot");
  node.style.setProperty("--tint", color);
  return node;
}

function overview(container) {
  let shown = null;
  return {
    update() {
      const { projects, tasks } = state();
      if (shown?.projects === projects && shown.tasks === tasks) return;
      shown = { projects, tasks };
      const totals = tally(tasks.values());
      const rows = projects.map((board) => {
        const link = element("a", "", element("span", "name", board.name), element("span", "detail", done(totals.get(board.id))));
        link.href = `#/boards/${board.id}`;
        link.dataset.key = `board ${board.id}`;
        if (board.favourite) link.append(icon("star", "star"), element("span", "hidden-label", "Favourite"));
        return element("li", "", link);
      });
      replace(container, rows.length
        ? element("ul", "all", ...rows)
        : element("p", "muted empty", "No boards yet."));
    },
  };
}

/** Move a list's nodes into this order and leave the ones in place alone. */
function arrange(list, nodes) {
  const keep = new Set(nodes);
  for (const node of [...list.children]) if (!keep.has(node)) node.remove();
  nodes.forEach((node, index) => {
    const there = list.children[index];
    if (there !== node) list.insertBefore(node, there ?? null);
  });
}

function one(container, id) {
  const jumps = element("nav", "jumps");
  jumps.setAttribute("aria-label", "Columns");
  const scroller = element("div", "columns");
  const wrap = element("div", "board", jumps, scroller);
  const sheet = element("dialog", "");
  sheet.setAttribute("aria-labelledby", "move-title");
  const gone = element("p", "muted empty", "This board is gone.");
  container.append(wrap, gone, sheet);

  const columns = new Map(); // ID to { section, heading, scroll, list }
  const cards = new Map(); // ID to { face, node }
  const draggable = matchMedia("(hover: hover) and (pointer: fine)").matches;
  let shown = null;
  let names = "";
  let jumping = null;
  let dragged = null;
  const board = () => project(state(), id);

  async function moveTo(card, column) {
    const task = state().tasks.get(card);
    const to = board()?.columns.find((other) => other.id === column);
    if (!task || !to || task.column_id === column) return;
    await act({ op: "assign_task", task: card, project: { id, column } }, `Moved “${task.title}” to ${to.name}`);
  }

  const cardsOf = (column) => layout(board(), all(state())).columns.find((other) => other.id === column)?.cards ?? [];

  /** Put a card where it was dropped. */
  async function drop(card, column, order) {
    const task = state().tasks.get(card);
    const to = board()?.columns.find((other) => other.id === column);
    if (!task || !to) return;
    const here = task.column_id === column;
    if (here && cardsOf(column).map(({ id: other }) => other).join() === order.join()) return;
    await act({ op: "place_task", task: card, order, ...(!here && { project: { id, column } }) },
      `Moved “${task.title}” to ${here ? `position ${order.indexOf(card) + 1}` : to.name}`);
  }

  function openSheet(card) {
    const task = state().tasks.get(card);
    if (!task || !board()) return;
    const title = element("h2", "", task.title);
    title.id = "move-title";
    const choices = board().columns.map((column) => {
      const here = column.id === task.column_id;
      const choice = button("", element("span", "choice", dot(column), element("span", "name", column.name)), () => {
        sheet.close();
        moveTo(card, column.id);
      });
      choice.disabled = here;
      if (here) {
        choice.setAttribute("aria-current", "true");
        choice.firstChild.append(icon("check"));
      }
      return choice;
    });
    sheet.replaceChildren(
      title,
      positions(card, () => (board() ? cardsOf(state().tasks.get(card)?.column_id) : [])),
      ...(choices.length > 1 || task.column_id === null ? [element("p", "muted", "Move to…"), element("div", "moves", ...choices)] : []),
      button("quiet close", "Close", () => sheet.close()),
    );
    sheet.showModal();
  }

  function draw(card, about, movable) {
    const task = state().tasks.get(card);
    const body = button("body", element("span", "name", about.title), () => go(`task/${card}`));
    body.dataset.key = `body ${card}`;
    if (about.plan) body.append(element("span", "detail", about.plan));
    if (about.due) body.append(element("span", about.late ? "detail late" : "detail", about.due));
    if (about.steps) body.append(element("span", "detail", about.steps));
    for (const step of about.preview) {
      body.append(element("span", step.completed ? "step done" : "step",
        step.completed ? icon("check") : element("span", "ring"),
        element("span", "hidden-label", step.completed ? "Completed: " : "Open: "),
        element("span", "name", step.title)));
    }
    const node = element("li", about.completed ? "card finished" : "card", checkbox(task), body);
    node.dataset.card = card;
    if (about.priority) node.append(icon("star", "star"));
    if (movable) {
      const move = iconButton("column", `Move ${about.title}`, () => openSheet(card), "square plain");
      move.dataset.key = `move ${card}`;
      node.append(move);
    }
    if (draggable && movable) {
      node.draggable = true;
      node.addEventListener("dragstart", (event) => {
        dragged = card;
        event.dataTransfer.effectAllowed = "move";
        event.dataTransfer.setData("text/plain", about.title);
      });
      node.addEventListener("dragend", () => { dragged = null; });
    }
    return node;
  }

  function build(column) {
    const heading = element("h2");
    const list = element("ul");
    const scroll = element("div", "cards", list);
    const section = element("section", "column", heading, scroll);
    if (column !== null) {
      const add = button("plain add", icon("plus"), () => {
        choose(column);
        $("new-task").focus();
      });
      add.append("Add card");
      add.dataset.key = `add ${column}`;
      scroll.append(add);
      const order = (event) => {
        const others = [...list.children].map((node) => ({ id: node.dataset.card, node })).filter((other) => other.id !== dragged);
        const boxes = others.map(({ id: other, node }) => ({ id: other, top: node.getBoundingClientRect().top, height: node.offsetHeight }));
        return { ids: dropped(boxes, dragged, event.clientY), others };
      };
      const clear = () => {
        section.classList.remove("over");
        for (const node of list.children) node.classList.remove("before", "after");
      };
      section.addEventListener("dragover", (event) => {
        if (dragged === null) return;
        event.preventDefault();
        clear();
        section.classList.toggle("over", state().tasks.get(dragged)?.column_id !== column);
        // A line shows where the card will be.
        const { ids, others } = order(event);
        const at = ids.indexOf(dragged);
        if (others[at]) others[at].node.classList.add("before");
        else others.at(-1)?.node.classList.add("after");
      });
      section.addEventListener("dragleave", (event) => {
        if (!section.contains(event.relatedTarget)) clear();
      });
      section.addEventListener("dragend", clear);
      section.addEventListener("drop", (event) => {
        clear();
        if (dragged === null) return;
        event.preventDefault();
        drop(dragged, column, order(event).ids);
      });
    }
    return { section, heading, scroll, list };
  }

  /** Make a column the one that new cards go to. */
  function choose(column) {
    if (!board()) return;
    place(id).column = column;
    const current = target(board())?.id;
    for (const jump of jumps.children) {
      const here = jump.dataset.column === current;
      if (here === jump.hasAttribute("aria-current")) continue;
      jump.toggleAttribute("aria-current", here);
      if (here) jumps.scrollLeft = jump.offsetLeft - (jumps.clientWidth - jump.offsetWidth) / 2;
    }
    // app.js only sets this when the planner or the page changes.
    showCapture(capture(board()));
  }

  const spans = () => [...columns].map(([column, { section }]) => ({ id: column, left: section.offsetLeft, width: section.offsetWidth }));

  function follow() {
    const current = inView(spans(), scroller.scrollLeft, scroller.clientWidth, jumping ?? place(id).column);
    if (jumping !== null && current !== jumping) return; // Still on the way.
    jumping = null;
    if (current !== place(id).column) choose(current);
  }

  function jump(column, behavior = "auto") {
    jumping = column;
    choose(column);
    const { section } = columns.get(column);
    scroller.scrollTo({ left: section.offsetLeft - (scroller.clientWidth - section.offsetWidth) / 2, behavior });
    follow();
  }

  let waiting = 0;
  scroller.addEventListener("scroll", () => {
    cancelAnimationFrame(waiting);
    waiting = requestAnimationFrame(follow);
  }, { passive: true });
  for (const name of ["pointerdown", "wheel", "keydown"]) {
    scroller.addEventListener(name, () => { jumping = null; }, { passive: true });
  }

  /** The columns scroll by themselves, so the board fills what the rest of the page leaves. */
  const dock = $("capture").parentElement;
  function fit() {
    const around = $("main").getBoundingClientRect().top + window.scrollY + dock.offsetHeight
      + parseFloat(getComputedStyle(dock).marginTop) + parseFloat(getComputedStyle($("planner")).paddingBottom);
    wrap.style.setProperty("--around", `${Math.ceil(around)}px`);
    jumps.hidden = scroller.scrollWidth <= scroller.clientWidth + 1;
  }
  let width = 0;
  const sizes = new ResizeObserver(() => {
    fit();
    if (width === scroller.clientWidth) return;
    width = scroller.clientWidth;
    // Turning a phone must not leave the column for new cards out of sight.
    const { column } = place(id);
    if (columns.has(column) && inView(spans(), scroller.scrollLeft, width, column) !== column) jump(column, "instant");
  });
  for (const node of [$("title").closest("header"), $("notice"), dock, scroller]) sizes.observe(node);

  function update() {
    const { tasks, projects, today } = state();
    if (shown?.tasks === tasks && shown.projects === projects && shown.today === today) return;
    const first = !shown;
    shown = { tasks, projects, today };
    const current = board();
    wrap.hidden = !current;
    gone.hidden = Boolean(current);
    if (!current) {
      sheet.close();
      return;
    }

    const focused = container.contains(document.activeElement) ? document.activeElement.dataset.key : undefined;
    const { columns: next, steps } = layout(current, all(state()));
    for (const column of columns.keys()) {
      if (!next.some((other) => other.id === column)) columns.delete(column);
    }
    const seen = new Set();
    let added = null;
    for (const column of next) {
      if (!columns.has(column.id)) columns.set(column.id, build(column.id));
      const { section, heading, list } = columns.get(column.id);
      section.setAttribute("aria-label", column.name);
      heading.replaceChildren(
        ...[dot(column), element("span", "label", column.name), element("span", "count", String(column.cards.length))].filter(Boolean));
      arrange(list, column.cards.map((task) => {
        seen.add(task.id);
        const about = face(task, steps.get(task.id), today);
        const movable = current.columns.length > 1 || column.id === null || column.cards.length > 1;
        const key = JSON.stringify([about, movable]);
        const old = cards.get(task.id);
        if (old?.key === key) return old.node;
        const node = draw(task.id, about, movable);
        if (!old && !first && column.id === place(id).column) added = node;
        cards.set(task.id, { key, node });
        return node;
      }));
    }
    for (const card of cards.keys()) if (!seen.has(card)) cards.delete(card);
    arrange(scroller, next.map((column) => columns.get(column.id).section));

    const labels = JSON.stringify(current.columns.map(({ id: column, name, color }) => [column, name, color]));
    if (labels !== names) {
      names = labels;
      replace(jumps, ...current.columns.map((column) => {
        const node = button("", element("span", "choice", dot(column), element("span", "label", column.name)), () => jump(column.id));
        node.dataset.column = column.id;
        node.dataset.key = `jump ${column.id}`;
        return node;
      }));
    }
    if (first) {
      fit();
      const { left, tops } = place(id);
      scroller.scrollTo({ left, behavior: "instant" });
      for (const [column, { scroll }] of columns) scroll.scrollTop = tops.get(column) ?? 0;
    }
    choose(target(current)?.id ?? null);
    // Show a card that was just added with the bar below.
    if (added && dock.contains(document.activeElement)) added.scrollIntoView({ block: "nearest", inline: "nearest" });
    if (focused !== undefined && document.activeElement?.dataset.key !== focused) {
      const again = [...container.querySelectorAll("[data-key]")].find((node) => node.dataset.key === focused);
      (again ?? $("title")).focus({ preventScroll: true });
    }
  }

  return {
    update,
    unmount() {
      sizes.disconnect();
      cancelAnimationFrame(waiting);
      const left = place(id);
      left.left = scroller.scrollLeft;
      left.tops = new Map([...columns].map(([column, { scroll }]) => [column, scroll.scrollTop]));
    },
  };
}

const editing = (params) => params[1] === "edit";
const chosen = (params) => (params[0] ? project(state(), params[0]) : undefined);

export const boards = {
  pages: true,
  title: (params) => (editing(params) ? "Edit board" : chosen(params)?.name ?? "Boards"),
  subtitle: (params) => (chosen(params) && !editing(params) ? done(tally(state().tasks.values()).get(params[0])) : ""),
  tools(params) {
    if (!params[0]) return [button("quiet", "New board", newBoard)];
    if (editing(params)) return [button("quiet", "Done", () => go(chosen(params) ? `boards/${params[0]}` : "boards"))];
    return [
      chosen(params) ? iconButton("edit", "Edit board", () => go(`boards/${params[0]}/edit`)) : null,
      iconButton("back", "All boards", () => go("boards")),
    ];
  },
  capture: (params) => (chosen(params) && !editing(params) ? capture(chosen(params)) : null),
  mount(container, params) {
    if (!params[0]) return overview(container);
    if (!editing(params)) return one(container, params[0]);
    const { update, unmount } = boardForm(container, params[0]);
    return { update: () => update(tint), unmount };
  },
};
