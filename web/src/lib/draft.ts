import { useCallback, useEffect, useState } from "react";

/** Something typed but not sent stays on this device, also when the page is loaded again. Signing out removes it (see kept.ts). */
const read = <T,>(key: string, none: T): T => { try { return JSON.parse(localStorage.getItem(`draft:${key}`) ?? "null") ?? none; } catch { return none; } };
export function saveDraft(key: string, value: unknown) {
  try { if (value === "" || (Array.isArray(value) && !value.length)) localStorage.removeItem(`draft:${key}`); else localStorage.setItem(`draft:${key}`, JSON.stringify(value)); } catch { /* full or private */ }
  dispatchEvent(new CustomEvent("draft", { detail: key }));
}

export function useDraft<T>(key: string, none: T): [T, (v: T | ((old: T) => T)) => void] {
  const [value, set] = useState(none);
  useEffect(() => {
    set(read(key, none));
    const see = (e: Event) => { if ((e as CustomEvent).detail === key) set(read(key, none)); };
    addEventListener("draft", see);
    return () => removeEventListener("draft", see);
  }, [key]);
  return [value, useCallback((v) => { const next = typeof v === "function" ? (v as (old: T) => T)(read(key, none)) : v; set(next); saveDraft(key, next); }, [key])];
}
export const draft = read;
