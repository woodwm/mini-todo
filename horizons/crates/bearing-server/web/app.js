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
import { horizons } from "./horizons.js";
import { search } from "./search.js";
import { connection, edit, isLoaded, refresh, signIn, signOut, state, subscribe } from "./store.js";
import { task } from "./task.js";
import { $, element, toast } from "./ui.js";

const VIEWS = { day, backlog: later, horizons, calendar, boards, search, task };
const REFRESH = 30_000;
const DRAFT = "bearing-draft";
let current = null; // { name, view, mounted }

function route() {
  const [name, ...params] = decodeURIComponent(location.hash.slice(2)).split("/").filter(Boolean);
  return name in VIEWS ? { name, params } : { name: "day", params: [] };
}

const NOTICES = {
  offline: "Cannot reach the server. Showing what was loaded last.",
  failed: "The server had a problem. Trying again soon.",
};

function show() {
  const signedOut = connection() === "signed-out";
  if (signedOut && $("sign-in").hidden) $("sheet").close();
  $("sign-in").hidden = !signedOut;
  $("planner").hidden = signedOut || connection() === "loading";
  $("notice").textContent = NOTICES[connection()] ?? "";
  $("notice").hidden = !NOTICES[connection()];
  if (!isLoaded()) {
    leave();
    return;
  }

  const { name, params } = route();
  const view = VIEWS[name];
  // Another task or board is another page, but another day is the same one.
  const page = view.pages ? `${name}/${params.join("/")}` : name;
  if (current?.page !== page) {
    leave();
    const container = element("div", `view ${name}`);
    $("main").replaceChildren(container);
    current = { page, mounted: view.mount(container, params) };
    window.scrollTo(0, 0);
  }
  $("title").textContent = view.title(params);
  document.title = `${view.title(params)} – Bearing`;
  $("subtitle").textContent = view.subtitle?.(params) ?? "";
  $("tools").replaceChildren(...(view.tools?.(params) ?? []).filter(Boolean));
  for (const link of document.querySelectorAll("#tabs a")) {
    link.toggleAttribute("aria-current", link.dataset.view === name);
  }
  $("backlog-count").textContent = backlog(state()).length || "";
  const capture = view.capture?.(params) ?? null;
  $("capture").hidden = !capture;
  if (capture) $("new-task").placeholder = `Add to ${capture.label}…`;
  current.mounted.update(params);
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
$("sign-out").addEventListener("click", async () => {
  const problem = await signOut();
  if (problem) toast(problem);
  else location.replace("/");
});

window.addEventListener("hashchange", () => {
  show();
  $("title").focus({ preventScroll: true });
});
const visible = () => document.visibilityState === "visible" && connection() !== "signed-out";
document.addEventListener("visibilitychange", () => { if (visible()) refresh(); });
setInterval(() => { if (visible()) refresh(); }, REFRESH);

try {
  $("new-task").value = localStorage.getItem(DRAFT) ?? "";
} catch { /* As above. */ }
subscribe(show);
refresh();
