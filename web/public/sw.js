// Lets the app be installed, and keeps its own files so it opens fast.
// Pages and answers are never kept: they are private and change all the time.
const FILES = "files-2", OFFLINE = "/offline.html";
self.addEventListener("install", (e) => e.waitUntil(caches.open(FILES).then((c) => c.add(OFFLINE)).then(() => self.skipWaiting())));
self.addEventListener("activate", (e) => e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== FILES).map((k) => caches.delete(k)))).then(() => self.clients.claim())));
self.addEventListener("fetch", (e) => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.origin !== location.origin) return;
  if (e.request.mode === "navigate") e.respondWith(fetch(e.request).catch(() => caches.match(OFFLINE)));
  else if (u.pathname.startsWith("/assets/")) {
    // these names change whenever their contents do
    e.respondWith(caches.match(e.request).then((hit) => hit ?? fetch(e.request).then((r) => {
      if (r.ok) { const copy = r.clone(); e.waitUntil(caches.open(FILES).then((c) => c.put(e.request, copy))); }
      return r;
    })));
  }
});
