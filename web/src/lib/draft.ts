import { useCallback, useEffect, useState } from "react";

/** Something typed but not sent stays on this device, also when the page is loaded again. Signing out removes it (see kept.ts), and so does the next
 * person who signs in, whatever happened to the one before. */
const OF = "drafts-of";
let owner = "";
/** What the device has no room for, or doesn't let us keep. It lasts as long as the page. */
const unsaved = new Map<string, string>();
/** Another tab may have someone else signed in by now. */
const ours = () => { try { return !owner || (localStorage.getItem(OF) ?? owner) === owner; } catch { return true; } };
/** For work that may end after someone else signed in: is it still the same person as when this was called? */
export const samePerson = () => { const who = owner; return () => who === owner && ours(); };

/** Everything a person leaves on this device besides the lists in kept.ts: drafts, the open chat, and the last choices. */
export function forgetDrafts() {
  unsaved.clear();
  try {
    for (const k of Object.keys(localStorage)) if (k.startsWith("draft:") || ["dock-chat", "spools-printer", "print-choices"].includes(k)) localStorage.removeItem(k);
    sessionStorage.removeItem("plate-away");
  } catch { /* private window */ }
}
/** Called with who is signed in, before anything of theirs is on the screen. */
export function draftsOf(who: string) {
  if (owner && owner !== who) unsaved.clear();
  owner = who;
  try {
    // versions before this one only wrote a name beside the last page. Whatever has no name may be anyone's, so it goes
    const was = localStorage.getItem(OF) ?? read<{ who?: string } | null>("place", null)?.who;
    if (was !== who) forgetDrafts();
    localStorage.setItem(OF, who);
  } catch { /* no room, or a private window */ }
}
/** Runs when another person signed in, in another tab. */
export function whenSomeoneElse(then: () => void) {
  const see = (e: StorageEvent) => { if (e.key === OF && !ours()) then(); };
  addEventListener("storage", see);
  return () => removeEventListener("storage", see);
}

const read = <T,>(key: string, none: T): T => { if (!ours()) return none; try { return JSON.parse(unsaved.get(key) ?? localStorage.getItem(`draft:${key}`) ?? "null") ?? none; } catch { return none; } };
export function saveDraft(key: string, value: unknown) {
  if (!ours()) return;
  const none = value === "" || (Array.isArray(value) && !value.length);
  unsaved.delete(key);
  try { if (none) localStorage.removeItem(`draft:${key}`); else localStorage.setItem(`draft:${key}`, JSON.stringify(value)); } catch { if (!none) unsaved.set(key, JSON.stringify(value)); }
  dispatchEvent(new CustomEvent("draft", { detail: key }));
}

export function useDraft<T>(key: string, none: T): [T, (v: T | ((old: T) => T)) => void] {
  const [value, set] = useState(none);
  const [same] = useState(samePerson);
  useEffect(() => {
    set(read(key, none));
    const see = (e: Event) => { if ((e as CustomEvent).detail === key) set(read(key, none)); };
    addEventListener("draft", see);
    return () => removeEventListener("draft", see);
  }, [key]);
  return [value, useCallback((v) => { if (!same()) return; const next = typeof v === "function" ? (v as (old: T) => T)(read(key, none)) : v; set(next); saveDraft(key, next); }, [key])];
}
export const draft = read;
