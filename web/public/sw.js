// Lets the app be installed, open at once, and open when the server can't be reached.
// The build puts three things above this line: its id, the page that opens without the server, and the app's own files (see shell.mjs).
const APP = "app", KEPT = "kept", AWAY = [502, 503, 504, 520, 521, 522, 523, 524, 530];

self.addEventListener("install", (e) => e.waitUntil((async () => {
  const c = await caches.open(APP), has = new Set((await c.keys()).map((r) => new URL(r.url).pathname));
  const need = FILES.filter((f) => !f.startsWith("/assets/") || !has.has(f));          // names in assets change whenever their contents do
  for (let i = 0; i < need.length; i += 8) await c.addAll(need.slice(i, i + 8).map((f) => new Request(f, { cache: "no-cache" })));
  await self.skipWaiting();
})()));

self.addEventListener("activate", (e) => e.waitUntil((async () => {
  for (const k of await caches.keys()) if (k !== APP && k !== KEPT) await caches.delete(k);
  const c = await caches.open(APP), mine = new Set(FILES);
  for (const r of await c.keys()) if (!mine.has(new URL(r.url).pathname)) await c.delete(r);      // the server keeps old ones for pages still open
  await self.clients.claim();
})()));

const shell = () => new Response(SHELL.html, { headers: { "content-type": "text/html; charset=utf-8", "content-security-policy": SHELL.csp, "cache-control": "no-store" } });
const OURS = /^\/(api|files|mcp|connect|\.well-known|health)(\/|$)/;
const PICTURE = /^\/(files\/.+\.(png|jpe?g|webp)$|api\/(shelf|tools)\/picture$)/;

async function page(request) {
  const real = fetch(request).then((r) => (AWAY.includes(r.status) ? shell() : r), shell);
  return Promise.race([real, new Promise((ok) => setTimeout(() => ok(shell()), 6000))]);     // the page itself goes on trying
}

// Only small pictures of their own models, for the lists the page keeps. They go when the person signs out.
async function picture(e) {
  try {
    const r = await fetch(e.request);
    if (AWAY.includes(r.status)) throw 0;
    if (r.ok && Number(r.headers.get("content-length") ?? 1e9) < 400_000 && await caches.has(KEPT)) {
      const copy = r.clone();
      e.waitUntil(caches.open(KEPT).then(async (c) => {
        await c.put(e.request, copy);
        const all = (await c.keys()).filter((k) => !new URL(k.url).pathname.startsWith("/kept/"));
        for (const k of all.slice(0, Math.max(0, all.length - 300))) await c.delete(k);
      }).catch(() => {}));
    }
    return r;
  } catch { return (await caches.match(e.request, { cacheName: KEPT })) ?? Response.error(); }
}

self.addEventListener("fetch", (e) => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.origin !== location.origin) return;
  if (e.request.mode === "navigate") { if (!OURS.test(u.pathname)) e.respondWith(page(e.request)); }
  else if (FILES.includes(u.pathname)) e.respondWith(caches.match(e.request, { cacheName: APP }).then((hit) => hit ?? fetch(e.request)));
  else if (e.request.destination === "image" && PICTURE.test(u.pathname)) e.respondWith(picture(e));
});

// A print finished or stopped (server/notify.server.ts). Safari shows these and opens the page by itself; the rest is for other browsers.
self.addEventListener("push", (e) => {
  if (!e.data) return;
  const { title, navigate, ...n } = e.data.json().notification;
  e.waitUntil(self.registration.showNotification(title, { ...n, icon: "/icon-192.png", badge: "/icon-mono.png", data: { navigate } }));
});
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const to = e.notification.data?.navigate;
  if (!to) return;
  e.waitUntil((async () => {
    const open = (await self.clients.matchAll({ type: "window" })).find((c) => !/^\/(welcome|setup|connect)/.test(new URL(c.url).pathname));
    if (!open) return self.clients.openWindow(to);
    await open.focus().catch(() => {});
    open.postMessage({ go: to });               // the page steps there itself, so nothing on it is lost
  })());
});
