import { useEffect, useState } from "react";
import { useRouter } from "@tanstack/react-router";
import { draft, saveDraft } from "./draft";

/** Where someone was. A phone ends an app it hasn't shown for a while, and then the installed app always opens at its first page. So the
 * page they were on is written down, and the app goes back to it. A browser tab keeps its own address and needs none of this. */
interface Place { who: string; href: string; y: number; dock: boolean; at: number }
const DAYS = 3;                  // after that a fresh start is more useful
const SKIP = /^\/s\/|^\/plate\?|^\/\?/;      // addresses that do something when they open

export const installed = () => typeof window !== "undefined" && (matchMedia("(display-mode: standalone), (display-mode: minimal-ui), (display-mode: fullscreen)").matches || (navigator as { standalone?: boolean }).standalone === true);

const read = () => { const p = draft<Place | null>("place", null); return p && Date.now() - p.at < DAYS * 86_400_000 ? p : null; };
/** The place from before this page was loaded, until it has been used. */
let was = typeof window === "undefined" ? null : read();
/** Opened by its icon, and not at the start of the app when it was closed. Going to the start on purpose writes that down too. */
let going = !!was && was.href !== "/" && installed() && location.pathname + location.search + location.hash === "/";
if (typeof window !== "undefined" && !going && location.pathname === "/") was = null;          // they start afresh

export const forgetPlace = () => { was = null; going = false; saveDraft("place", ""); };

/** At the start of the app: true while it goes back to where this person was. */
export function useReturn(who: string): boolean {
  const router = useRouter();
  const [to] = useState(() => { if (going && was?.who !== who) was = null; return going ? was : null; });
  useEffect(() => {
    going = false;
    if (!to) return;
    router.history.push(to.href);              // on top of the start, so Back leads there
    scrollBack(to);
  }, [router, to]);
  return !!to;
}

/** Scrolls down again as soon as the page is long enough, unless they have begun to do something. */
function scrollBack({ href, y }: Place) {
  if (y < 1) return;
  const end = Date.now() + 5000, stop = () => { clearInterval(timer); for (const e of HANDS) removeEventListener(e, stop, true); };
  let held = 0;
  const timer = setInterval(() => {
    if (Date.now() > end || held > 3) return stop();
    if (location.pathname + location.search !== href || document.documentElement.scrollHeight - innerHeight < y) return;
    if (Math.abs(scrollY - y) < 2) held++; else { held = 0; scrollTo(0, y); }         // the router goes to the top once, after the page is there
  }, 60);
  for (const e of HANDS) addEventListener(e, stop, true);
}
const HANDS = ["pointerdown", "touchstart", "wheel", "keydown"];

/** Was the chat open beside this page before the app was closed? Asked once, by the first page that opens. */
export function dockWas(path: string): boolean {
  if (!was || path === "/") return false;               // the start only passes them on
  const yes = was.dock && was.href.split("?")[0] === path;
  was = null;
  return yes;
}

/** Writes down where they are: on every step, and as the app goes out of sight, which is the last thing a phone tells it. */
export function usePlace(who: string, href: string, dock: boolean) {
  useEffect(() => {
    if (going) return;
    const put = (y: number) => { if (!SKIP.test(href)) saveDraft("place", { who, href, y: Math.round(y), dock, at: Date.now() } satisfies Place); };
    const save = () => put(scrollY), hide = () => { if (document.hidden) save(); };
    put(0);
    document.addEventListener("visibilitychange", hide); addEventListener("pagehide", save);
    return () => { document.removeEventListener("visibilitychange", hide); removeEventListener("pagehide", save); };
  }, [who, href, dock]);
}
