import { useEffect } from "react";

/** After an update, a page that is still open asks for files that are gone. Loading the page again is the cure.
 * The router does that itself, but only once per tab for the same message, and Safari's message is always the same. */
const KEY = "reloaded-at";
let reloading = false;
/** True once, when this page should be loaded again. Never twice in 20 seconds, so nothing can loop. */
function turn(): boolean {
  try {
    if (Date.now() - Number(sessionStorage.getItem(KEY) ?? 0) < 20_000) return false;
    sessionStorage.setItem(KEY, String(Date.now()));
    return true;
  } catch { return false; }
}

export const isStale = (e: unknown) => /dynamically imported module|importing a module script failed|module script|unable to preload/i.test((e as Error)?.message ?? "");

/** Loads the page again, unless it just did: then the file is truly missing and a loop would help nobody. */
export function reloadOnce(): boolean {
  if (reloading) return true;
  if (!turn()) return false;
  location.reload();
  return (reloading = true);
}

/** Asked on every step to another page: is the app newer than this page? Then that step loads it fresh. */
export const moveOn = (build: string) => typeof window !== "undefined" && build !== __BUILD__ && turn();

/** Moves a page left open to the new version by itself, as long as nobody has begun something on it. */
export function useNewest(path: string) {
  useEffect(() => {
    let begun = false;
    const begin = (e: Event) => { if (e.type === "input" || (e.target as Element).closest?.("main button, dialog, aside")) begun = true; };
    const look = async () => {
      if (document.hidden || begun) return;
      const r = await fetch("/health").then((x) => x.json(), () => null) as { build?: string } | null;
      if (r?.build && r.build !== __BUILD__ && !begun && !document.querySelector("dialog[open], [aria-busy=true]")) reloadOnce();
    };
    const every = setInterval(look, 60_000);
    document.addEventListener("visibilitychange", look);
    document.addEventListener("input", begin, true); document.addEventListener("click", begin, true);
    return () => { clearInterval(every); document.removeEventListener("visibilitychange", look); document.removeEventListener("input", begin, true); document.removeEventListener("click", begin, true); };
  }, [path]);
}
