// Dragging tasks to another place. A mouse drags at once. A finger holds a task
// first, because moving it scrolls the page. Alt with the up or down arrow does
// the same from the keyboard. An item with fields in it has a data-grip instead:
// only that part drags it, at once, and there the arrows need no Alt. Screen
// readers also find "Move up" and "Move down" buttons that are never shown.
//
// The browser's own dragging does not work by touch, so this follows the pointer.
import { $, button, say } from "./ui.js";

const HOLD = 350; // Milliseconds. Phones open their own menu after 500.
const SLACK = 6; // Pixels that a press may wander.
const EDGE = 56; // Pixels from an edge where the page starts to scroll.

const lists = new WeakMap();
/**
 * Let the items in `node`, which have a data-drag, change places.
 *   targets(id)           where the item may go: [{ key, zone, ids }], with the
 *                         element of each list and the items it can go between
 *   drop(id, key, order)  put it there; `order` is `ids` with the item in place
 *   across                an element to scroll sideways, if any
 */
export const sortable = (node, rules) => lists.set(node, rules);

/**
 * The order of a list after dropping `item` at a height. `others` are the
 * others in the list, from the top: { id, top, height }.
 */
export function dropped(others, item, y) {
  const at = others.findIndex(({ top, height }) => y < top + height / 2);
  const order = others.map(({ id }) => id);
  order.splice(at < 0 ? order.length : at, 0, item);
  return order;
}

/** The list with the items of `order` in the places that they held in `shown`. */
export function slotted(shown, order) {
  const moving = new Set(order);
  let next = 0;
  return shown.map((id) => (moving.has(id) ? order[next++] : id));
}

/** What to say once `id` is where `order` has it. `where` names a new column. */
export const placed = (title, order, id, where = "") =>
  `Moved “${title}” to ${where && `${where}, `}${order.indexOf(id) + 1} of ${order.length}`;

let press = null; // { id, item, rules, x, y, timer, pointer }
let drag = null; // A press that became a drag also has { ghost, targets, goal }
let missed = null;

/** Drawing the page would take away what is being dragged. Returns whether `again` is called later instead. */
export function postponed(again) {
  if (drag) missed = again;
  return drag !== null;
}

function rulesFor(item) {
  for (let node = item; node; node = node.parentElement) if (lists.has(node)) return lists.get(node);
  return null;
}
/** The item that an event on `target` is about, unless it missed the item's grip. */
function held(target) {
  const item = target.closest?.("[data-drag]");
  const grip = item?.querySelector("[data-grip]");
  if (!item || (grip && !grip.contains(target) && !target.dataset?.move)) return {};
  return { item, grip, rules: rulesFor(item) };
}
const nodeOf = (zone, id) => [...zone.querySelectorAll("[data-drag]")].find((node) => node.dataset.drag === id);

function begin() {
  const { id, item, rules, x, y } = press;
  clearTimeout(press.timer);
  const targets = rules.targets(id);
  if (!targets.some(({ ids }) => ids.some((other) => other !== id)) && targets.length < 2) {
    press = null;
    return;
  }
  const box = item.getBoundingClientRect();
  const ghost = item.cloneNode(true);
  ghost.classList.add("ghost");
  ghost.setAttribute("aria-hidden", "true");
  ghost.inert = true;
  // A copy of a list forgets what was chosen.
  const chosen = item.querySelectorAll("select");
  ghost.querySelectorAll("select").forEach((select, index) => { select.value = chosen[index].value; });
  Object.assign(ghost.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px` });
  item.closest(".view").append(ghost);
  item.classList.add("dragged");
  rules.across?.classList.add("sorting");
  drag = { ...press, ghost, targets, goal: null, startX: x, startY: y };
  press = null;
  requestAnimationFrame(scroll);
}

function unmark() {
  for (const node of document.querySelectorAll(".before, .after, .over")) node.classList.remove("before", "after", "over");
}

/** Show the item under the pointer, and a line where it will go. */
function follow() {
  const { id, item, targets, ghost, x, y } = drag;
  ghost.style.transform = `translate(${x - drag.startX}px, ${y - drag.startY}px)`;
  const inside = ({ zone }) => {
    const { left, right } = zone.getBoundingClientRect();
    return x >= left && x <= right;
  };
  unmark();
  const target = targets.length > 1 ? targets.find(inside) : targets[0];
  drag.goal = null;
  if (!target) return;
  const others = target.ids.filter((other) => other !== id)
    .map((other) => ({ id: other, node: nodeOf(target.zone, other) })).filter(({ node }) => node);
  const boxes = others.map(({ id: other, node }) => {
    const { top, height } = node.getBoundingClientRect();
    return { id: other, top, height };
  });
  const order = dropped(boxes, id, y);
  drag.goal = { key: target.key, order, moved: !target.ids.includes(id) || target.ids.join() !== order.join(), zone: target.zone };
  const at = order.indexOf(id);
  if (!target.zone.contains(item)) target.zone.classList.add("over");
  if (others[at]) others[at].node.classList.add("before");
  else others.at(-1)?.node.classList.add("after");
}

/** How far to scroll for a pointer near an edge. */
const pull = (at, from, to) =>
  (at < from + EDGE ? Math.max(at - from - EDGE, -EDGE) : at > to - EDGE ? Math.min(at - to + EDGE, EDGE) : 0) / 5;

function scroll() {
  if (!drag) return;
  const { x, y, rules, goal } = drag;
  const { across } = rules;
  if (across) {
    const { left, right } = across.getBoundingClientRect();
    across.scrollBy({ left: pull(x, left, right), behavior: "instant" });
  }
  const inner = goal && [...goal.zone.querySelectorAll("*"), goal.zone, goal.zone.closest(".scroll")]
    .find((node) => node && node.scrollHeight > node.clientHeight + 1 && getComputedStyle(node).overflowY === "auto");
  if (inner) {
    const { top, bottom } = inner.getBoundingClientRect();
    inner.scrollBy({ top: pull(y, top, bottom), behavior: "instant" });
  } else if (!across) {
    window.scrollBy({ top: pull(y, 0, $("toast").parentElement.getBoundingClientRect().top), behavior: "instant" });
  }
  follow();
  requestAnimationFrame(scroll);
}

function end(keep) {
  clearTimeout(press?.timer);
  press = null;
  if (!drag) return;
  if (keep) follow();
  const { id, item, ghost, rules, goal } = drag;
  drag = null;
  unmark();
  ghost.remove();
  item.classList.remove("dragged");
  rules.across?.classList.remove("sorting");
  // Letting go is not a click on whatever is there.
  const swallow = (event) => {
    event.preventDefault();
    event.stopPropagation();
  };
  window.addEventListener("click", swallow, { capture: true, once: true });
  setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 50);
  if (keep && goal?.moved) rules.drop(id, goal.key, goal.order);
  const again = missed;
  missed = null;
  again?.();
}

/** Move an item one place up or down among those it can change places with. */
function nudge(item, by) {
  const rules = rulesFor(item);
  const id = item.dataset.drag;
  const target = rules?.targets(id).find(({ ids }) => ids.includes(id));
  if (!target) return;
  const to = target.ids.indexOf(id) + by;
  if (!(to in target.ids)) {
    // It may be first of its own kind only, such as the tasks without a star.
    const items = [...target.zone.querySelectorAll("[data-drag]")];
    if (items.at(by < 0 ? 0 : -1) === item) say(by < 0 ? "Already first" : "Already last");
    else say(by < 0 ? "Can’t move up from here" : "Can’t move down from here");
    return;
  }
  const order = [...target.ids];
  order.splice(to, 0, ...order.splice(to - by, 1));
  rules.drop(id, target.key, order);
}

/** "Move up" and "Move down" for screen readers. Tab passes them by. */
export function movers(id, title) {
  const nodes = [-1, 1].map((by) => {
    const node = button("hidden-label", "", () => nudge(node.closest("[data-drag]"), by));
    node.tabIndex = -1;
    node.dataset.move = by;
    node.dataset.key = `${by < 0 ? "up" : "down"} ${id}`;
    return node;
  });
  nameMovers(nodes, title);
  return nodes;
}

export function nameMovers([up, down], title) {
  up.textContent = `Move ${title} up`;
  down.textContent = `Move ${title} down`;
}

/**
 * After drawing a list, say which way its items can go. One that has nothing to
 * change places with gets no buttons.
 */
export function markEnds(list) {
  // Items that change places with each other share their IDs, so look them up once.
  const known = new Map();
  for (const item of list.querySelectorAll("[data-drag]")) {
    const id = item.dataset.drag;
    if (!known.has(id)) {
      for (const { ids } of rulesFor(item)?.targets(id) ?? []) for (const each of ids) known.set(each, ids);
    }
    const ids = known.get(id) ?? [];
    for (const node of item.querySelectorAll("[data-move]")) {
      node.hidden = ids.length < 2;
      node.setAttribute("aria-disabled", String(ids.at(node.dataset.move < 0 ? 0 : -1) === id));
    }
    // Tell of the keys on the part that opens the item.
    const body = item.querySelector(".body");
    if (!body) continue;
    if (ids.length < 2) {
      body.removeAttribute("aria-describedby");
      body.removeAttribute("aria-keyshortcuts");
    } else {
      body.setAttribute("aria-describedby", "move-keys");
      body.setAttribute("aria-keyshortcuts", "Alt+ArrowUp Alt+ArrowDown");
    }
  }
}

function step(event) {
  const { item, grip, rules } = held(event.target);
  if (!rules || !(event.altKey || grip)) return;
  event.preventDefault();
  nudge(item, event.key === "ArrowUp" ? -1 : 1);
}

export function listenForDrags() {
  document.addEventListener("pointerdown", (event) => {
    if (drag || !event.isPrimary || event.button !== 0) {
      // A second finger ends it.
      if (drag) end(false);
      return;
    }
    const { item, grip, rules } = held(event.target);
    clearTimeout(press?.timer);
    press = null;
    if (!rules || event.target.closest("[data-move]")) return;
    press = { id: item.dataset.drag, item, rules, x: event.clientX, y: event.clientY, pointer: event.pointerId, atOnce: Boolean(grip) || event.pointerType === "mouse" };
    if (!press.atOnce) press.timer = setTimeout(begin, HOLD);
  });
  document.addEventListener("pointermove", (event) => {
    const { clientX: x, clientY: y } = event;
    if (drag?.pointer === event.pointerId) {
      Object.assign(drag, { x, y });
      follow();
    } else if (press?.pointer === event.pointerId && Math.hypot(x - press.x, y - press.y) > SLACK) {
      if (press.atOnce) begin();
      else end(false); // It scrolls the page.
    }
  });
  document.addEventListener("pointerup", (event) => {
    if ((drag ?? press)?.pointer === event.pointerId) end(true);
  });
  document.addEventListener("pointercancel", () => end(false));
  // Once a task is held, moving the finger must not scroll the page.
  document.addEventListener("touchmove", (event) => { if (drag && event.cancelable) event.preventDefault(); }, { passive: false });
  document.addEventListener("contextmenu", (event) => {
    if (drag || (press && !press.atOnce)) event.preventDefault();
    else end(false);
  });
  document.addEventListener("keydown", (event) => {
    if (drag && event.key === "Escape") end(false);
    else if (!drag && (event.key === "ArrowUp" || event.key === "ArrowDown")) step(event);
  });
  window.addEventListener("blur", () => end(false));
  window.addEventListener("hashchange", () => end(false));
}
