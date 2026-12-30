import { dehydrate, hydrate, type DehydratedState, type QueryClient } from "@tanstack/react-query";

/** What this device keeps to show when the server can't be reached: who is signed in, and the lists they saw last. Nothing secret, nothing
 * from Settings, and it all goes when they sign out. It sits in the browser's own store, which only works over HTTPS or on this computer.
 * The service worker (sw.js) puts small pictures in the same place. */
const STORE = "kept";
const LISTS = new Set(["live", "/api/printers/now", "/api/printers", "/api/jobs", "/api/home", "/api/spools", "/api/spools/catalog", "/api/shelf", "/api/tools", "/api/chats", "/api/plates", "/api/designs"]);
const here = () => typeof caches !== "undefined";

async function put(name: string, value: unknown) {
  if (here()) await (await caches.open(STORE)).put(`/kept/${name}`, Response.json(value)).catch(() => {});      // a full disk is no reason to stop
}
async function get<T>(name: string): Promise<T | null> {
  if (!here()) return null;
  return (await (await caches.open(STORE)).match(`/kept/${name}`))?.json().catch(() => null) ?? null;
}

let last = "";
export const kept = {
  /** The signed-in person, so the app can open without the server. Someone else's lists go first. */
  async me<T extends { id: string }>(me: T) {
    const now = JSON.stringify(me);
    if (now === last) return;
    last = now;
    const old = await get<T>("me");
    if (old && old.id !== me.id) await kept.forget();
    await put("me", me);
  },
  who: <T>() => get<T>("me"),
  async forget() {
    last = "";
    try { for (const k of Object.keys(localStorage)) if (k.startsWith("draft:")) localStorage.removeItem(k); } catch { /* private window */ }
    if (here()) await caches.delete(STORE);
  },
  /** Puts the lists back. Returns when they were loaded. */
  async open(qc: QueryClient): Promise<number> {
    const d = await get<{ at: number; lists: DehydratedState }>("lists");
    if (d) hydrate(qc, d.lists);
    return d?.at ?? 0;
  },
  /** Saves the lists a moment after they change. */
  follow(qc: QueryClient, ok: () => boolean) {
    let timer = 0;
    const all = new Map<string, DehydratedState["queries"][number]>();        // also the lists of pages not opened this time
    void get<{ lists: DehydratedState }>("lists").then((d) => { for (const q of d?.lists.queries ?? []) if (!all.has(q.queryHash)) all.set(q.queryHash, q); });
    const save = () => {
      timer = 0;
      if (!last || !ok()) return;
      for (const q of dehydrate(qc, { shouldDehydrateMutation: () => false, shouldDehydrateQuery: (x) => x.state.status === "success" && LISTS.has(String(x.queryKey[0])) }).queries) all.set(q.queryHash, q);
      void put("lists", { at: Date.now(), lists: { mutations: [], queries: [...all.values()] } });
    };
    const stop = qc.getQueryCache().subscribe((e) => { if (e.type === "updated" && e.action.type === "success") timer ||= window.setTimeout(save, 1500); });
    return () => { stop(); clearTimeout(timer); };
  },
};
