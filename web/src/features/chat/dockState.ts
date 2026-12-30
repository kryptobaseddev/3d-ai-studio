import { useSyncExternalStore } from "react";

interface Dock { open: boolean; busy: boolean; say: string; carry: string }
let now: Dock = { open: false, busy: false, say: "", carry: "" };
const heard = new Set<() => void>();
export const setDock = (d: Partial<Dock>) => { now = { ...now, ...d }; heard.forEach((f) => f()); };
const listen = (f: () => void) => { heard.add(f); return () => { heard.delete(f); }; };
const get = () => now;
export const useDock = () => useSyncExternalStore(listen, get, get);

/** Open the chat beside this page. `say` is put in the box for the person to send or change. */
export const openDock = (say = "") => setDock({ open: true, say });

export interface Seen { at: string; label: string; ideas: string[] }
const ANY = ["Make something new", "Draw me a picture of an idea"];

/** What the page shows, from its address. The engine checks `at` and looks up the rest: see harness/studio3d/maker/screen.py. */
export function onScreen(path: string, search: Record<string, unknown>): Seen | null {
  const [, area, ref] = path.split("/").map(decodeURIComponent);
  const text = (k: string) => (typeof search[k] === "string" ? search[k] : undefined);
  const print = area === "prints" ? ref : area === "print" ? text("job") ?? text("from") : undefined;
  if (print) return { at: `print:${print}`, label: "This print", ideas: ["Make it stronger", "Make it print faster", "Use fewer supports", "What could go wrong?"] };
  if (area === "plate" && ref) return { at: `plate:${ref}`, label: "This plate", ideas: ["Fill the plate with copies", "Paint the top another color", "Make it bigger", "Get it ready to print"] };
  if (area === "plate") return { at: "plates", label: "Your plates", ideas: ANY };
  if (area === "print" && text("upload")) return { at: `file:${text("upload")}`, label: "This file", ideas: ["Which settings suit this?", "Will this print well?", "Make it bigger"] };
  if (area === "tools" && ref && ref !== "manage") return { at: `design:${ref}`, label: "This template", ideas: ["Make one for me", "Which sizes should I use?"] };
  if ((area === "spools" || area === "s") && ref) return { at: `spool:${ref}`, label: "This spool", ideas: ["What is this good for?", "Is there enough for my last print?", "Best settings for this?"] };
  if (area === "spools") return { at: "spools", label: "Your filament", ideas: ["What is running low?", "Which spool should I use for a phone stand?", "I just weighed a spool"] };
  if (area === "printing" || area === "printers") return { at: area, label: "Your printers", ideas: ["Look at the camera", "Is anything wrong?", "Why did my print fail?"] };
  if (area === "prints") return { at: "prints", label: "Your prints", ideas: ["What should I print next?", "Why did my last print fail?", ...ANY] };
  if (area === "tools") return { at: "designs", label: "Templates", ideas: ["Help me pick one", ...ANY] };
  if (area === "find" || area === "settings") return { at: area, label: "", ideas: ANY };
  return null;
}
