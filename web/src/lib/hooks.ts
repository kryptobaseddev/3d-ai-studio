import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { api } from "./api";

/** Load JSON, with loading and error states. Reloads when the window gets focus again. */
export function useApi<T>(path: string | null) {
  const [state, set] = useState<{ data?: T; error?: Error }>({});
  const reload = useCallback(async () => {
    if (!path) return;
    try { const data = await api<T>(path); set({ data }); }
    catch (e) { set((s) => ({ ...s, error: e as Error })); }
  }, [path]);
  useEffect(() => {
    void reload();
    const f = () => void reload();
    addEventListener("focus", f);
    return () => removeEventListener("focus", f);
  }, [reload]);
  return { ...state, loading: !state.data && !state.error, reload };
}

/** Run something once at a time: { run, busy, error }. */
export function useAction<A extends unknown[]>(fn: (...a: A) => Promise<unknown>) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async (...a: A) => {
    if (busy) return;
    setBusy(true); setError(null);
    try { await fn(...a); } catch (e) { setError((e as Error).message); } finally { setBusy(false); }
  };
  return { run, busy, error, setError };
}

const subscribe = (f: () => void) => { addEventListener("popstate", f); return () => removeEventListener("popstate", f); };
export function go(to: string, replace = false) {
  history[replace ? "replaceState" : "pushState"]({}, "", to);
  dispatchEvent(new PopStateEvent("popstate"));
}
export function useRoute() {
  const href = useSyncExternalStore(subscribe, () => location.pathname + location.search);
  const u = new URL(href, location.origin);
  return { path: u.pathname, query: u.searchParams };
}
