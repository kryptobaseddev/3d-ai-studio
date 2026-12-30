import type { DatabaseSync } from "node:sqlite";
import { z } from "zod";
import { accounts, whoIs } from "./auth.server";
import { engine } from "./engine.server";
import { personWith } from "./people.server";
import { deviceOk, push, pushKey, type Device } from "./push.server";
import { refusal } from "./rights";

/**
 * Notifications about prints, on the devices people turned them on for. The engine notices what happened (harness/studio3d/notices.py);
 * this decides who hears it and sends it. A device belongs to a login: signed out, blocked or without the right to the printers, it hears
 * nothing. A print started in the app is told to whoever started it, any other print to everyone who may use the printers.
 */
interface Row extends Device { user: string; session: string; site: string }
const Notice = z.object({ id: z.string(), kind: z.enum(["finished", "stopped", "paused"]), title: z.string(), printer: z.string(), why: z.string().nullable(), home: z.string().nullable(), job: z.string().nullable() });
type Notice = z.infer<typeof Notice>;

let made: DatabaseSync | undefined;
async function open() {
  const db = await accounts();
  if (made !== db) {
    db.exec("create table if not exists devices(endpoint text primary key, p256dh text not null, auth text not null, user text not null, session text not null, site text not null, at integer not null)");
    made = db;
  }
  return db;
}
const drop = (db: DatabaseSync, endpoint: string) => void db.prepare("delete from devices where endpoint=?").run(endpoint);

const MOST = 20;                 // devices for one person; the oldest goes
const Ask = z.discriminatedUnion("do", [
  z.object({ do: z.literal("on"), endpoint: z.string().max(2000), p256dh: z.string().max(200), auth: z.string().max(100) }),
  z.object({ do: z.literal("off"), endpoint: z.string().max(2000) }),
  z.object({ do: z.literal("test"), endpoint: z.string().max(2000) }),
]);

/** A person's own device: turn it on or off, or try it. */
export async function notify({ request }: { request: Request }) {
  if (request.method !== "GET" && request.headers.get("x-app") !== "1") return Response.json({ error: "not allowed" }, { status: 403 });
  const who = await whoIs(request.headers);
  if (!who) return Response.json({ error: "sign in first" }, { status: 401 });
  if (request.method === "GET") return Response.json({ key: pushKey() });
  const asked = Ask.safeParse(await request.json().catch(() => null));
  if (!asked.success) return Response.json({ error: "bad request" }, { status: 400 });
  const d = asked.data, db = await open();
  if (d.do === "off") {
    db.prepare("delete from devices where endpoint=? and user=?").run(d.endpoint, who.id);
    return Response.json({ ok: true });
  }
  if (!who.may.includes("prints")) return refusal("prints");
  if (d.do === "on") {
    if (!deviceOk(d)) return Response.json({ error: "This browser's notifications can't be used here." }, { status: 400 });
    // the address this device uses, so that a tap opens the app there
    const from = request.headers.get("origin"), site = from && URL.canParse(from) ? from : new URL(request.url).origin;
    db.prepare(`insert into devices(endpoint, p256dh, auth, user, session, site, at) values(?,?,?,?,?,?,?) on conflict(endpoint) do update
      set p256dh=excluded.p256dh, auth=excluded.auth, user=excluded.user, session=excluded.session, site=excluded.site, at=excluded.at`).run(d.endpoint, d.p256dh, d.auth, who.id, who.session, site, Date.now());
    db.prepare("delete from devices where user=? and endpoint not in (select endpoint from devices where user=? order by at desc limit ?)").run(who.id, who.id, MOST);
    return Response.json({ ok: true });
  }
  const it = db.prepare("select * from devices where endpoint=? and user=?").get(d.endpoint, who.id) as unknown as Row | undefined;
  const how = it ? await push(it, message(it, "Notifications work", "This is where you hear about your prints.", "/printing", "test")) : "gone";
  if (how === "gone") drop(db, d.endpoint);
  return how === "sent" ? Response.json({ ok: true })
    : Response.json({ error: how === "gone" ? "This device no longer takes them. Turn them off and on again." : how === "later" ? "Couldn't reach the notification service. Try again in a minute." : "The notification service refused it. The app's log says why." }, { status: 400 });
}

/** The format of Declarative Web Push: Safari shows it and opens the right page by itself, other browsers through sw.js. */
const message = (d: Row, title: string, body: string, path: string, tag: string) => ({ web_push: 8030, notification: { title, body, tag, lang: "en", navigate: new URL(path, d.site).href } });

const TITLES = { finished: "Print finished", stopped: "Print stopped early", paused: "Print paused, needs you" };
function tell(n: Notice, d: Row, home: string) {
  const own = n.home === home && n.job;
  return message(d, TITLES[n.kind], `${n.title} on ${n.printer}${n.why ? `. ${n.why}` : ""}`, own && n.kind !== "paused" ? `/prints/${encodeURIComponent(n.job!)}` : "/printing", n.id);
}

/** Every device that should hear this. */
function hears(db: DatabaseSync, n: Notice): { d: Row; home: string }[] {
  db.exec('delete from devices where user not in (select id from "user")');
  return (db.prepare('select d.*, s."expiresAt" until from devices d join session s on s.id=d.session and s."userId"=d.user').all() as unknown as (Row & { until: string | number })[]).flatMap((d) => {
    const p = new Date(d.until) > new Date() ? personWith(db, d.user) : null;
    return p?.may.includes("prints") && (!n.home || n.home === p.home) ? [{ d, home: p.home }] : [];
  });
}

const EVERY = 5000;
let going = false;
const tries = new Map<string, { done: Set<string>; next: number; wait: number }>();

/** Asks the engine for news every few seconds, from the first call on. */
export function keepNotifying() {
  if (going) return;
  going = true;
  const round = () => void send().catch(() => { /* the engine is away; next time */ }).finally(() => setTimeout(round, EVERY).unref());
  round();
}

async function send() {
  const { notices } = z.object({ notices: z.array(Notice) }).parse(await engine("/private/notices", { for: "nobody", signal: AbortSignal.timeout(10_000) }));
  for (const id of tries.keys()) if (!notices.some((n) => n.id === id)) tries.delete(id);
  const over: string[] = [];
  for (const n of notices) {
    const t = tries.get(n.id) ?? { done: new Set<string>(), next: 0, wait: 15_000 };
    if (t.next > Date.now()) continue;
    tries.set(n.id, t);
    const db = await open();
    const left = hears(db, n).filter(({ d }) => !t.done.has(d.endpoint));
    // a restart in between can send one twice; with the same tag it takes the place of the first
    const later = (await Promise.all(left.map(async ({ d, home }) => {
      const how = await push(d, tell(n, d, home));
      if (how === "gone") drop(db, d.endpoint);
      if (how !== "later") t.done.add(d.endpoint);
      return how === "later";
    }))).some(Boolean);
    if (!later) { over.push(n.id); continue; }
    t.next = Date.now() + t.wait;
    t.wait = Math.min(t.wait * 2, 600_000);
  }
  if (over.length) await engine("/private/notices/sent", { for: "nobody", body: { ids: over }, signal: AbortSignal.timeout(10_000) });
}
