// Navigation, signing in and the capture bar. Each view is an object with:
//   title(params), subtitle(params)?  text for the heading
//   tools(params)?     buttons beside the heading; null entries are skipped
//   capture(params)?   { label, change } for the bar that adds a task, or null
//                      to hide it. `change` is merged into a create_task.
//   pages?             true if other params are another page, such as another task
//   mount(container)   build the view once; returns { update(params), unmount()? }
// `update` runs after mounting and whenever the planner or the params change.
// It must not disturb a field that is being edited.
import { backlog } from "./model.js";
import { boards } from "./boards.js";
import { calendar } from "./calendar.js";
import { day, later } from "./day.js";
import { listenForDrags, postponed } from "./drag.js";
import { horizons } from "./horizons.js";
import { askToSignOut, keepFiles, showConnection } from "./offline.js";
import { search } from "./search.js";
import { connection, edit, isLoaded, refresh, signIn, state, subscribe } from "./store.js";
import { task } from "./task.js";
import { $, element, mark, replace, showCapture, toast } from "./ui.js";

const VIEWS = { day, backlog: later, horizons, calendar, boards, search, task };
const REFRESH = 30_000;
const DRAFT = "bearing-draft";
let current = null; // { page, mounted }
const places = new Map(); // How far down each page was when it was left.
let returning = false; // Whether the browser is going to a page of its history.

function route() {
  const [name, ...params] = decodeURIComponent(location.hash.slice(2)).split("/").filter(Boolean);
  return name in VIEWS ? { name, params } : { name: "day", params: [] };
}

/** Returns whether another page was opened. */
function show() {
  if (postponed(show)) return false;
  const signedOut = connection() === "signed-out";
  if (signedOut && $("sign-in").hidden) $("sheet").close();
  $("sign-in").hidden = !signedOut;
  $("planner").hidden = signedOut || connection() === "loading";
  showConnection();
  if (!isLoaded()) {
    leave();
    return false;
  }

  const { name, params } = route();
  const view = VIEWS[name];
  // Another task or board is another page, but another day is the same one.
  const page = view.pages ? `${name}/${params.join("/")}` : name;
  const arrived = current?.page !== page;
  if (arrived) {
    if (current) places.set(current.page, window.scrollY);
    leave();
    const container = element("div", `view ${name}`);
    $("main").replaceChildren(container);
    current = { page, mounted: view.mount(container, params) };
  }
  $("title").textContent = view.title(params);
  document.title = `${view.title(params)} – Bearing`;
  $("subtitle").textContent = view.subtitle?.(params) ?? "";
  const tools = (view.tools?.(params) ?? []).filter(Boolean);
  for (const tool of tools) tool.dataset.key ??= tool.getAttribute("aria-label") ?? tool.textContent;
  replace($("tools"), ...tools);
  for (const link of document.querySelectorAll("#tabs a")) {
    mark(link, "aria-current", link.dataset.view === name && "page");
  }
  $("backlog-count").textContent = backlog(state()).length || "";
  showCapture(view.capture?.(params) ?? null);
  current.mounted.update(params);
  if (arrived) window.scrollTo(0, returning ? places.get(page) ?? 0 : 0);
  returning = false;
  return arrived;
}

function leave() {
  current?.mounted.unmount?.();
  current = null;
  $("main").replaceChildren();
}

function saveDraft() {
  try {
    localStorage.setItem(DRAFT, $("new-task").value);
  } catch { /* Private windows may refuse. The text is still in the field. */ }
}

let adding = false;
$("capture").addEventListener("submit", async (event) => {
  event.preventDefault();
  const field = $("new-task");
  const title = field.value.trim();
  if (!title || adding) return;
  const { name, params } = route();
  adding = true;
  const result = await edit({ op: "create_task", title, ...VIEWS[name].capture(params).change });
  adding = false;
  if (result.ok && field.value.trim() === title) field.value = "";
  saveDraft();
  toast(result.ok ? `Added “${title}”` : result.problem, result.undo);
});
$("new-task").addEventListener("input", saveDraft);

$("sign-in").addEventListener("submit", async (event) => {
  event.preventDefault();
  $("sign-in-error").textContent = "";
  const problem = await signIn($("key").value);
  $("sign-in-error").textContent = problem;
  if (!problem) $("key").value = "";
});
$("sign-out").addEventListener("click", askToSignOut);

// Only an entry that was visited before has a state, which task.js gives it.
window.addEventListener("popstate", (event) => { returning = event.state !== null; });
window.addEventListener("hashchange", () => {
  if (show()) $("title").focus({ preventScroll: true });
});
const visible = () => document.visibilityState === "visible" && connection() !== "signed-out";
document.addEventListener("visibilitychange", () => { if (visible()) refresh(); });
setInterval(() => { if (visible()) refresh(); }, REFRESH);

try {
  $("new-task").value = localStorage.getItem(DRAFT) ?? "";
} catch { /* As above. */ }
listenForDrags();
subscribe(show);
refresh();
keepFiles();
