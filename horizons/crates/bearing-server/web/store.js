// The page's copy of the planner, and the only module that talks to the server.
//
// Views read `state()` and call `edit()`. They never see revisions, request IDs
// or connection problems. outbox.js explains how it works; this file connects
// it to the browser.
import { createOutbox } from "./outbox.js";
import { openStorage } from "./storage.js";

let channel = null; // To the other tabs.

/** Phones can suspend a tab that holds the lock. Going on without it is safe, only wasteful. */
const PATIENCE = 15_000;
async function exclusive(work) {
  if (!navigator.locks) return work();
  let begun = false;
  try {
    return await navigator.locks.request("bearing", { signal: AbortSignal.timeout(PATIENCE) }, () => {
      begun = true;
      return work();
    });
  } catch (error) {
    if (begun) throw error;
    return work();
  }
}

async function request(path, body) {
  // A redirect would lead to something that is not this server.
  const options = { credentials: "same-origin", redirect: "error", signal: AbortSignal.timeout(20_000) };
  if (body) {
    options.method = "POST";
    options.headers = { "Content-Type": "application/json" };
    options.body = JSON.stringify(body);
  }
  const response = await fetch(path, options);
  if (response.status === 204) return { status: 204, body: null };
  // A reply cut off halfway leaves the outcome as unknown as no reply.
  const read = response.json();
  return { status: response.status, body: response.ok ? await read : await read.catch(() => null) };
}

const two = (number) => String(number).padStart(2, "0");

const outbox = createOutbox({
  openStorage,
  request,
  clock: () => Date.now(),
  day(time) {
    const date = new Date(time);
    return `${String(date.getFullYear()).padStart(4, "0")}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
  },
  offset: () => -new Date().getTimezoneOffset(),
  random: () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0")).join(""),
  digest: async (text) => new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))),
  exclusive,
  announce: () => channel?.postMessage("changed"),
  listen(call) {
    if (!globalThis.BroadcastChannel) return;
    channel = new BroadcastChannel("bearing");
    channel.addEventListener("message", call);
  },
  later: setTimeout.bind(globalThis),
});

export const { state, isLoaded, connection, subscribe, refresh, edit, undo, unsent, dismiss, tick } = outbox;

/** Returns "" or a sentence to show. */
export async function signIn(key) {
  // The key would travel unprotected, and the browser would refuse the cookie.
  if (!window.isSecureContext) return "Open this page at an https:// address to sign in.";
  const problem = await outbox.signIn(key);
  // Browsers may delete the storage of a page they consider unimportant.
  if (!problem) navigator.storage?.persist?.().catch(() => {});
  return problem;
}

/** Returns "" or a sentence to show. Nothing of the planner stays in the browser. */
export async function signOut() {
  const problem = await outbox.signOut();
  try {
    if (!problem) localStorage.clear();
  } catch { /* Nothing was stored. */ }
  return problem;
}
