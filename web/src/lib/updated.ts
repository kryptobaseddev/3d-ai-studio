/** After an update, a page that is still open asks for files that are gone. Loading the page again is the cure.
 * The router does that itself, but only once per tab for the same message, and Safari's message is always the same. */
const KEY = "reloaded-at";
let reloading = false;
export const isStale = (e: unknown) => /dynamically imported module|importing a module script failed|module script|unable to preload/i.test((e as Error)?.message ?? "");

/** Loads the page again, unless it just did: then the file is truly missing and a loop would help nobody. */
export function reloadOnce(): boolean {
  if (reloading) return true;
  try {
    if (Date.now() - Number(sessionStorage.getItem(KEY) ?? 0) < 20_000) return false;
    sessionStorage.setItem(KEY, String(Date.now()));
  } catch { return false; }
  location.reload();
  return (reloading = true);
}
