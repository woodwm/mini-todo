// The service worker keeps the page's own files, so that the page opens
// without the server. It never touches /api.
//
// web.rs puts BUILD, a hash of all files, and FILES, their paths, above this.
// Each build has its own cache, and a page only changes to the next build by
// loading again, so it never runs old and new files together.
/* global BUILD, FILES */
const CACHE = `bearing-${BUILD}`;

/** Store one file right away, because unread answers would hold up the requests for the others. */
async function keep(cache, path) {
  const answer = await fetch(path, { cache: "no-store", redirect: "error" });
  // Another build, or something that is not this server.
  if (!answer.ok || (path === "/" && !(await answer.clone().text()).includes(BUILD))) throw new Error(`No ${path} of this build`);
  await cache.put(path, answer);
}

async function install() {
  const cache = await caches.open(CACHE);
  const results = await Promise.allSettled(FILES.map((path) => keep(cache, path)));
  const failed = results.find(({ status }) => status === "rejected");
  if (!failed) return;
  await caches.delete(CACHE);
  throw failed.reason;
}

async function removeOthers() {
  const names = await caches.keys();
  await Promise.all(names.filter((name) => name.startsWith("bearing-") && name !== CACHE).map((name) => caches.delete(name)));
}

async function answer(request, path) {
  const cache = await caches.open(CACHE);
  return (await cache.match(path)) ?? fetch(request);
}

self.addEventListener("install", (event) => event.waitUntil(install()));
self.addEventListener("activate", (event) => event.waitUntil(removeOthers()));
self.addEventListener("message", (event) => {
  if (event.data === "take over") self.skipWaiting();
});
self.addEventListener("fetch", (event) => {
  const { pathname, origin } = new URL(event.request.url);
  if (event.request.method === "GET" && origin === location.origin && FILES.includes(pathname)) {
    event.respondWith(answer(event.request, pathname));
  }
});
