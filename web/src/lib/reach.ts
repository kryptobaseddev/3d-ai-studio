import { onlineManager, type QueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useSyncExternalStore } from "react";
import { kept } from "./kept";

/** Why the server can't be reached: this device has no connection, the server is being updated, it is starting (something answers in
 * its place, or its engine isn't up), or nobody knows. */
export type Why = "device" | "updating" | "starting" | "unknown";
interface Reach { away: Why | null; heard: number; newer: boolean }

let now: Reach = { away: null, heard: Date.now(), newer: false };
const told = new Set<() => void>();
const set = (n: Partial<Reach>) => { now = { ...now, ...n }; told.forEach((f) => f()); };
export const reach = () => now;
const subscribe = (f: () => void) => { told.add(f); return () => { told.delete(f); }; };
const fresh: Reach = { away: null, heard: 0, newer: false };
export const useReach = () => useSyncExternalStore(subscribe, reach, () => fresh);

const EVERY = 30_000, UPDATE = "updating-at";
let misses = 0, looking: Promise<boolean> | null = null, timer = 0, qc: QueryClient | null = null;

type Health = { build?: string; engine?: boolean; updating?: boolean };
async function ask(): Promise<Health | Why> {
  if (!navigator.onLine) return "device";
  let r: Response;
  try { r = await fetch("/health", { cache: "no-store", signal: AbortSignal.timeout(6000) }); } catch { return navigator.onLine ? "unknown" : "device"; }
  const h = await r.json().catch(() => null) as Health | null;
  return r.ok && h?.build ? (h.engine === false ? "starting" : h) : "starting";
}

/** An update was going on a moment ago, so that is why it is away. */
const updating = () => { try { return Date.now() - Number(sessionStorage.getItem(UPDATE)) < 20 * 60_000; } catch { return false; } };

/** Asks the server if it is there. One miss can be a hiccup, so it takes two in a row, unless `sure`. True when it answered. */
export function look(sure = false): Promise<boolean> {
  if (typeof window === "undefined") return Promise.resolve(true);
  return (looking ??= ask().then((h) => {
    clearTimeout(timer);
    if (typeof h === "string") {
      misses++;
      if (misses > 1 || sure || h === "device") away(h !== "device" && updating() ? "updating" : h);
      timer = window.setTimeout(() => { if (!document.hidden) void look(); }, misses < 2 ? 1000 : Math.min(15_000, 1000 * misses));
      return false;
    }
    try { if (h.updating) sessionStorage.setItem(UPDATE, String(Date.now())); else sessionStorage.removeItem(UPDATE); } catch { /* private window */ }
    misses = 0;
    const back = !!now.away;
    set({ away: null, heard: Date.now(), newer: h.build !== __BUILD__ });
    if (back) { onlineManager.setOnline(true); void qc?.invalidateQueries(); dispatchEvent(new Event("server-back")); }
    timer = window.setTimeout(() => { if (!document.hidden) void look(); }, EVERY);
    return true;
  }).finally(() => { looking = null; }));
}

function away(why: Why) {
  if (now.away === why) return;
  onlineManager.setOnline(false);              // nothing is asked for until it is back, and what was loaded stays
  set({ away: why });
}

/** Watches the server for as long as the app is open. */
export function useWatch(client: QueryClient) {
  useEffect(() => {
    qc = client;
    onlineManager.setEventListener(() => undefined);      // only the server's own answer counts
    const see = () => { if (!document.hidden) void look(); };
    const stop = kept.follow(client, () => !now.away);
    see();
    document.addEventListener("visibilitychange", see);
    addEventListener("online", see); addEventListener("offline", see);
    return () => { stop(); clearTimeout(timer); document.removeEventListener("visibilitychange", see); removeEventListener("online", see); removeEventListener("offline", see); };
  }, [client]);
}

/** Runs `f` each time the server is back. */
export function useBack(f: () => void) {
  const latest = useRef(f);
  latest.current = f;
  useEffect(() => { const go = () => latest.current(); addEventListener("server-back", go); return () => removeEventListener("server-back", go); }, []);
}

/** For what was opened without the server: how old that is. */
export const openedAway = (heard: number) => set({ heard });
