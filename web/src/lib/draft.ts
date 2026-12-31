import { useCallback, useEffect, useState } from "react";

/** Something typed but not sent stays on this device, also when the page is loaded again. Signing out removes it (see kept.ts), and so does the next
 * person who signs in, whatever happened to the one before. */
const OF = "drafts-of";
let owner = "";
/** Another tab may have someone else signed in by now. */
const ours = () => { try { return !owner || (localStorage.getItem(OF) ?? owner) === owner; } catch { return false; } };
/** Called with who is signed in, before anything of theirs is on the screen. */
export function draftsOf(who: string) {
  owner = who;
  try {
    if ((localStorage.getItem(OF) ?? who) !== who) for (const k of Object.keys(localStorage)) if (k.startsWith("draft:")) localStorage.removeItem(k);
    localStorage.setItem(OF, who);
  } catch { /* private window: nothing is kept */ }
}
/** Runs when another person signed in, in another tab. */
export function whenSomeoneElse(then: () => void) {
  const see = (e: StorageEvent) => { if (e.key === OF && !ours()) then(); };
  addEventListener("storage", see);
  return () => removeEventListener("storage", see);
}

const read = <T,>(key: string, none: T): T => { if (!ours()) return none; try { return JSON.parse(localStorage.getItem(`draft:${key}`) ?? "null") ?? none; } catch { return none; } };
export function saveDraft(key: string, value: unknown) {
  if (!ours()) return;
  try { if (value === "" || (Array.isArray(value) && !value.length)) localStorage.removeItem(`draft:${key}`); else localStorage.setItem(`draft:${key}`, JSON.stringify(value)); } catch { /* full or private */ }
  dispatchEvent(new CustomEvent("draft", { detail: key }));
}

export function useDraft<T>(key: string, none: T): [T, (v: T | ((old: T) => T)) => void] {
  const [value, set] = useState(none);
  const [mine] = useState(owner);              // work that ends after someone else signed in must not write into their drafts
  useEffect(() => {
    set(read(key, none));
    const see = (e: Event) => { if ((e as CustomEvent).detail === key) set(read(key, none)); };
    addEventListener("draft", see);
    return () => removeEventListener("draft", see);
  }, [key]);
  return [value, useCallback((v) => { if (mine !== owner) return; const next = typeof v === "function" ? (v as (old: T) => T)(read(key, none)) : v; set(next); saveDraft(key, next); }, [key])];
}
export const draft = read;
