import { useCallback, useRef, useState } from "react";
import { draft, saveDraft } from "./draft";

/** Work someone has begun but not finished: settings moved, words put on a model, a form half filled in. It stays on this device, so it is
 * still there after the phone has closed the app. A draft like any other, so it goes when they sign out (see kept.ts). */
const DAY = 86_400_000, NAME = "work:";
type Saved<T> = { until: number; v: T };

export const work = {
  read<T>(key: string): T | null {
    const s = draft<Saved<T> | null>(NAME + key, null);
    return s && s.until > Date.now() ? s.v : null;
  },
  save: (key: string, v: unknown, days = 30) => saveDraft(NAME + key, { until: Date.now() + days * DAY, v } satisfies Saved<unknown>),
  drop: (key: string) => saveDraft(NAME + key, ""),
  /** Once, as the app opens. */
  tidy() {
    try { for (const k of Object.keys(localStorage)) if (k.startsWith(`draft:${NAME}`) && !(JSON.parse(localStorage.getItem(k)!)?.until > Date.now())) localStorage.removeItem(k); } catch { /* private window */ }
  },
};

/** `useState` that is kept as work. Give the component a `key` when `key` can change. `drop` forgets it, once it is saved or given up. */
export function useWork<T>(key: string, first: () => T, days?: number): [T, (v: T | ((old: T) => T)) => void, () => void] {
  const [v, show] = useState<T>(() => work.read<T>(key) ?? first());
  const now = useRef(v);
  return [v, useCallback((n) => { now.current = typeof n === "function" ? (n as (old: T) => T)(now.current) : n; show(now.current); work.save(key, now.current, days); }, [key, days]), useCallback(() => work.drop(key), [key])];
}
