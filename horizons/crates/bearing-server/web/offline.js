// What the page says about its connection, its unsent edits and its version.
import { dismiss, isLoaded, connection, refresh, signOut, tick, unsent } from "./store.js";
import { $, button, element, gist, replace, say, toast } from "./ui.js";

const count = (number) => (number === 1 ? "1 edit" : `${number} edits`);

let update = null; // The service worker's registration, once it has a newer page.

function news() {
  const { waiting, lasting } = unsent();
  const status = connection();
  if (status === "offline" || status === "failed") {
    const where = status === "offline" ? "Offline." : "The server has a problem.";
    if (!isLoaded()) return `${where} The planner appears here once the server answers.`;
    if (!waiting) return where;
    const safe = lasting ? "" : " Keep this page open until then, because this browser does not store them.";
    return `${where} ${count(waiting)} will be sent later.${safe}`;
  }
  return update ? "A new version is ready." : "";
}

const unsaved = element("section", "unsaved");
unsaved.setAttribute("aria-label", "Not saved");
$("notice").after(unsaved);

function problem({ key, sentence, text }) {
  const about = element("p", "", sentence);
  const written = text ? element("details", "", element("summary", "", "Show the text"), element("p", "written", text)) : null;
  const forget = button("quiet", "Dismiss", () => dismiss(key));
  forget.dataset.key = `dismiss ${key}`;
  return element("div", "", about, written, forget);
}

let drawn = "";
let down = false; // Whether it was last said that the server cannot be reached.
/** Call it whenever the store changed. */
export function showConnection() {
  const text = news();
  // Setting the same text again would make a screen reader repeat it.
  if ($("notice").dataset.text !== text) {
    if (text && gist(text) !== gist($("notice").dataset.text ?? "")) say(text);
    $("notice").dataset.text = text;
    $("notice").replaceChildren(text);
    if (update && text === "A new version is ready.") $("notice").append(" ", button("quiet", "Reload", restart));
  }
  $("notice").hidden = !text;
  const status = connection();
  if (status === "offline" || status === "failed") down = true;
  else if (down && status === "ready") {
    down = false;
    say("Back online.");
  }

  const { waiting, problems } = unsent();
  if (drawn !== JSON.stringify(problems)) {
    drawn = JSON.stringify(problems);
    replace(unsaved, ...problems.map(problem));
  }
  unsaved.hidden = !problems.length;
  $("sign-in-waiting").textContent = waiting ? `${count(waiting)} will be sent after you sign in.` : "";
}

const waiting = element("p");
waiting.id = "sign-in-waiting";
$("sign-in-error").before(waiting);

window.addEventListener("online", refresh);
// A new day begins without any edit.
setInterval(tick, 30_000);

// ---- Signing out ----

const question = element("dialog");
question.setAttribute("aria-labelledby", "leave-title");
document.body.append(question);

async function leave() {
  question.close();
  const problem = await signOut();
  if (problem) toast(problem);
  else location.replace("/");
}

/** Sign out, but ask first if that deletes edits which exist nowhere else. */
export async function askToSignOut() {
  await refresh();
  const { waiting, problems } = unsent();
  const missing = waiting + problems.length;
  if (!missing) return leave();
  const title = element("h2", "", `${count(missing)} not on the server`);
  title.id = "leave-title";
  question.replaceChildren(title,
    element("p", "muted", "Signing out deletes everything that this browser keeps, and nothing else has these edits."),
    element("div", "moves",
      button("", "Stay signed in", () => question.close()),
      button("", "Delete and sign out", leave)));
  question.showModal();
}

window.addEventListener("beforeunload", (event) => {
  const { waiting, lasting } = unsent();
  if (waiting && !lasting) event.preventDefault();
});

// ---- The page's own files ----

/** Let the newer service worker take over, and load the page from it. */
function restart() {
  if (!update?.waiting) return location.reload();
  navigator.serviceWorker.addEventListener("controllerchange", () => location.reload(), { once: true });
  update.waiting.postMessage("take over");
}

const HOUR = 3_600_000;
/** Keep the page's files in the browser, so that it opens without the server. */
export async function keepFiles() {
  const workers = navigator.serviceWorker;
  // Only secure addresses have service workers. Without one the page needs the server to open.
  if (!workers) return;
  let registration;
  try {
    registration = await workers.register("/sw.js", { updateViaCache: "none" });
  } catch {
    return;
  }
  const found = () => {
    update = registration;
    showConnection();
  };
  if (registration.waiting && workers.controller) {
    // It arrived during an earlier visit. Nothing was typed yet, so change now.
    update = registration;
    restart();
    return;
  }
  // Another tab changed to a newer version.
  if (workers.controller) workers.addEventListener("controllerchange", found);
  const watch = (worker) => worker?.addEventListener("statechange", () => {
    if (worker.state === "installed" && workers.controller) found();
  });
  watch(registration.installing);
  registration.addEventListener("updatefound", () => watch(registration.installing));
  // An installed page can stay open for weeks.
  let checked = Date.now();
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "visible" || Date.now() - checked < HOUR) return;
    checked = Date.now();
    registration.update().catch(() => {});
  });
}
