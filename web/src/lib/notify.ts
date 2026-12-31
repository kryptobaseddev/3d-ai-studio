import { useEffect } from "react";
import { api } from "./api";

/** Notifications on this device. The browser holds the switch, and `KEY` holds whose it is: the next person to sign in here
 * must not get them, and a browser that lost its subscription gets a new one when they come back. */
const KEY = "notify";
const mine = () => { try { return localStorage.getItem(KEY); } catch { return null; } };
const note = (who: string | null) => { try { if (who) localStorage.setItem(KEY, who); else localStorage.removeItem(KEY); } catch { /* private window */ } };

export const able = () => typeof window !== "undefined" && isSecureContext && "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
const line = async () => (await navigator.serviceWorker.getRegistration())?.pushManager.getSubscription() ?? null;

export type State = "on" | "off" | "blocked" | "unable";
export async function state(me: string): Promise<State> {
  if (!able()) return "unable";
  if (Notification.permission === "denied") return "blocked";
  return Notification.permission === "granted" && mine() === me && (await line()) ? "on" : "off";
}

/** Called straight from the tap: phones only ask then. Gives false when the person said no. */
export async function turnOn(me: string): Promise<boolean> {
  if ((await Notification.requestPermission()) !== "granted") return false;
  await join();
  note(me);
  return true;
}

const same = (a: ArrayBuffer | null | undefined, b: Uint8Array) => !!a && a.byteLength === b.length && new Uint8Array(a).every((x, i) => x === b[i]);
async function join() {
  const { key } = await api<{ key: string }>("/api/notify");
  const app = Uint8Array.from(atob(key.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
  const reg = await navigator.serviceWorker.ready;
  let sub = await reg.pushManager.getSubscription();
  if (sub && !same(sub.options.applicationServerKey, app)) { await sub.unsubscribe(); sub = null; }        // the server was set up anew
  sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: app });
  const { endpoint, keys } = sub.toJSON();
  await api("/api/notify", { do: "on", endpoint, p256dh: keys?.p256dh, auth: keys?.auth });
}

export async function turnOff() {
  note(null);
  const sub = able() ? await line() : null;
  if (!sub) return;
  await sub.unsubscribe();
  await api("/api/notify", { do: "off", endpoint: sub.endpoint });
}

/** This device's own address at the notification service, which is how the server knows it. */
export const here = async () => (able() ? (await line())?.endpoint : undefined);

/** They have this on screen ("chat:...", "job:..." or "ask:..."), so no device needs to say so. Told a moment after it shows, and only while they
 * can see it. `now` changes when there is something new to see. */
export function useSeen(what: string, now?: unknown) {
  useEffect(() => {
    let t = 0;
    const say = () => { clearTimeout(t); if (!document.hidden) t = window.setTimeout(() => void api("/api/notify", { do: "seen", what }).catch(() => {}), 1000); };
    say();
    document.addEventListener("visibilitychange", say);
    return () => { clearTimeout(t); document.removeEventListener("visibilitychange", say); };
  }, [what, now]);
}

export async function tryOut() {
  const sub = await line();
  if (!sub) throw new Error("This device no longer takes them. Turn them off and on again.");
  await api("/api/notify", { do: "test", endpoint: sub.endpoint });
}

/** At each start: tells the server that this device, with the login it has now, is still the one. */
export async function stillOn(me: string) {
  try {
    if (!able()) return;
    if (mine() === me && Notification.permission === "granted") await join();
    else if (await line()) await turnOff();
  } catch { /* the server is away; at the next start */ }
}
