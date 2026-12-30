// Keeps the app's own files so it opens at once, even while the app is restarting.
// Nothing from /api, /files or /mcp is ever kept: those answers are private and change all the time.
const SHELL = "shell-1", FILES = "files-1";
self.addEventListener("install", (e) => e.waitUntil(caches.open(SHELL).then((c) => c.add(new Request("/", { cache: "reload" }))).then(() => self.skipWaiting())));
self.addEventListener("activate", (e) => e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== SHELL && k !== FILES).map((k) => caches.delete(k)))).then(() => self.clients.claim())));
self.addEventListener("fetch", (e) => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.origin !== location.origin || /^\/(api|files|mcp|health)(\/|$)/.test(u.pathname)) return;
  if (e.request.mode === "navigate") {
    // the newest page when the app answers, the kept one when it doesn't
    e.respondWith(fetch(e.request).then((r) => {
      if (r.ok) { const copy = r.clone(); e.waitUntil(caches.open(SHELL).then((c) => c.put("/", copy))); }
      return r;
    }).catch(async () => (await caches.match("/")) ?? Response.error()));
  } else if (u.pathname.startsWith("/assets/")) {
    // these names change whenever their contents do
    e.respondWith(caches.match(e.request).then((hit) => hit ?? fetch(e.request).then((r) => {
      if (r.ok) { const copy = r.clone(); e.waitUntil(caches.open(FILES).then((c) => c.put(e.request, copy))); }
      return r;
    })));
  }
});
