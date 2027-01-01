import type { DatabaseSync } from "node:sqlite";
import { z } from "zod";
import { ALL, has, isLimit, KINDS, URGENT, type Choices, type Kind } from "../lib/kinds";
import { accounts, whoIs } from "./auth.server";
import { engine } from "./engine.server";
import { begins, choices, choose, history, how, KEPT, ownSent, owns, quiet, Said, seenChat, told, type Told } from "./notices.server";
import { personWith } from "./people.server";
import { deviceOk, push, pushKey, type Device } from "./push.server";
import { refusal, type Person } from "./rights";
import { everyones, mine as theirOwn } from "./rows.server";

/**
 * Notifications, on the devices people turned them on for. The engine notices what happened (rust/printers/src/notices.rs), except for chats and
 * sign-ins (notices.server.ts); this decides who hears it and sends it. A device belongs to a login: signed out or blocked, it hears nothing. Rights are
 * looked at when it is sent. What is about a print goes to whoever started it in the app, or else to everyone who may use the printers.
 */
interface Row extends Device { user: string; session: string; site: string; off: string }
const Notice = z.object({
  id: z.string(), at: z.number(), kind: z.enum(ALL), title: z.string(), printer: z.string().nullable(), why: z.string().nullable(), home: z.string().nullable(), job: z.string().nullable(),
  passed: z.array(z.number()).optional(), value: z.number().optional(), paid: z.boolean().optional(), ask: z.string().nullish(),
});
/** One of the engine's, or one of ours, which has a `user`. */
type Notice = z.infer<typeof Notice> & { user?: string; chat?: string; session?: string; failed?: boolean; asking?: boolean };

const drop = (db: DatabaseSync, endpoint: string) => everyones(db, () => void db.prepare("delete from main.devices where endpoint=?").run(endpoint));

const MOST = 20;                 // devices for one person; the oldest goes
const endpoint = z.string().max(2000);
const Ask = z.discriminatedUnion("do", [
  z.object({ do: z.literal("on"), endpoint, p256dh: z.string().max(200), auth: z.string().max(100) }),
  z.object({ do: z.literal("off"), endpoint }),
  z.object({ do: z.literal("test"), endpoint }),
  z.object({ do: z.literal("read"), endpoint: endpoint.optional() }),
  // one kind, for the person or for one of their devices. A device can only leave out what the person hears about
  z.object({ do: z.literal("kind"), kind: z.enum(ALL), on: z.boolean(), one: z.boolean().optional(), endpoint: endpoint.optional() }),
  z.object({ do: z.literal("choose"), said: Said.omit({ on: true }) }),
  z.object({ do: z.literal("seen"), what: z.string().regex(/^(chat|job|ask):[\w-]{1,100}$/) }),
]);

const may = (p: Person, k: Kind) => { const r = KINDS[k].needs; return !r || p.may.includes(r); };
const offOn = (d: Pick<Row, "off">): string[] => { try { return JSON.parse(d.off) as string[]; } catch { return []; } };

/** A person's own choices and devices. */
export async function notify({ request }: { request: Request }) {
  if (request.method !== "GET" && request.headers.get("x-app") !== "1") return Response.json({ error: "not allowed" }, { status: 403 });
  const who = await whoIs(request.headers);
  if (!who) return Response.json({ error: "sign in first" }, { status: 401 });
  const db = await accounts();
  if (request.method === "GET") return Response.json(new URL(request.url).searchParams.has("history") ? { sent: history(db, who.id) } : { key: pushKey() });
  const asked = Ask.safeParse(await request.json().catch(() => null));
  if (!asked.success) return Response.json({ error: "bad request" }, { status: 400 });
  const d = asked.data;
  const mine = (at: string) => theirOwn(db, who.id, () => db.prepare("select * from devices where endpoint=?").get(at)) as unknown as Row | undefined;
  const state = (at?: string) => { const it = at ? mine(at) : undefined; return Response.json({ choices: choices(db, who), off: it ? offOn(it) : [], kinds: ALL.filter((k) => may(who, k)) }); };
  if (d.do === "read") return state(d.endpoint);
  if (d.do === "kind") {
    if (!may(who, d.kind)) return refusal(KINDS[d.kind].needs!);
    if (d.one || d.endpoint) {                // meant for one device: never for all of them, also when the page doesn't know which
      const it = d.endpoint && mine(d.endpoint);
      if (!it) return Response.json({ error: "This device no longer takes them. Turn them off and on again." }, { status: 400 });
      const rest = offOn(it).filter((k) => k !== d.kind);
      theirOwn(db, who.id, () => db.prepare("update main.devices set off=? where endpoint=?").run(JSON.stringify(d.on ? rest : [...rest, d.kind]), it.endpoint));
    } else {
      if (isLimit(d.kind)) return Response.json({ error: "bad request" }, { status: 400 });
      const rest = choices(db, who).on.filter((k) => k !== d.kind);
      choose(db, who, { on: d.on ? [...rest, d.kind] : rest });
    }
    return state(d.endpoint);
  }
  if (d.do === "choose") { choose(db, who, d.said); return state(); }
  if (d.do === "seen") {
    if (d.what.startsWith("chat:")) seenChat(db, who.id, d.what.slice(5));
    await engine("/private/notices/seen", { for: who, body: { what: d.what } });
    return Response.json({ ok: true });
  }
  if (d.do === "off") {
    theirOwn(db, who.id, () => db.prepare("delete from main.devices where endpoint=? and user=?").run(d.endpoint, who.id));
    return Response.json({ ok: true });
  }
  if (d.do === "on") {
    if (!deviceOk(d)) return Response.json({ error: "This browser's notifications can't be used here." }, { status: 400 });
    // the address this device uses, so that a tap opens the app there
    const from = request.headers.get("origin"), site = from && URL.canParse(from) ? from : new URL(request.url).origin;
    // a browser that got a new address for them is still the same device, so what it left out stays out. Someone else's choices never carry over
    const off = (theirOwn(db, who.id, () => db.prepare("select off from devices where endpoint=? or session=? order by endpoint=? desc, at desc limit 1").get(d.endpoint, who.session, d.endpoint)) as { off: string } | undefined)?.off ?? "[]";
    begins(db, who);
    // the one browser two people share passes from the last to this one, who has just shown it is in their hands
    everyones(db, () => db.prepare(`insert into main.devices(endpoint, p256dh, auth, user, session, site, at, off) values(?,?,?,?,?,?,?,?) on conflict(endpoint) do update
      set p256dh=excluded.p256dh, auth=excluded.auth, user=excluded.user, session=excluded.session, site=excluded.site, at=excluded.at, off=excluded.off`).run(d.endpoint, d.p256dh, d.auth, who.id, who.session, site, Date.now(), off));
    theirOwn(db, who.id, () => db.prepare("delete from main.devices where user=? and endpoint not in (select endpoint from devices order by at desc limit ?)").run(who.id, MOST));
    return Response.json({ ok: true });
  }
  const it = mine(d.endpoint);
  const went = it ? await push(it, message(it, { title: "Notifications work", body: "This is what they look like.", path: "/settings/notifications" }, "test")) : "gone";
  if (went === "gone") drop(db, d.endpoint);
  return went === "sent" ? Response.json({ ok: true })
    : Response.json({ error: went === "gone" ? "This device no longer takes them. Turn them off and on again." : went === "later" ? "Couldn't reach the notification service. Try again in a minute." : "The notification service refused it. The app's log says why." }, { status: 400 });
}

type Words = Pick<Told, "title" | "body" | "path">;
/** The format of Declarative Web Push: Safari shows it and opens the right page by itself, other browsers through sw.js. */
const message = (d: Row, w: Words, tag: string) => ({ web_push: 8030, notification: { title: w.title, body: w.body, tag, lang: "en", navigate: new URL(w.path, d.site).href } });

/** What it says, and where a tap leads. It shows on a locked screen, so nothing but the print's own name. */
function words(n: Notice, home: string): Words {
  const job = n.home === home && n.job ? `/prints/${encodeURIComponent(n.job)}` : null;
  const it = `${n.title} on ${n.printer}`, of = `${n.printer}: ${n.title}`;
  switch (n.kind) {
    case "finished": return { title: "Print finished", body: it, path: job ?? "/printing" };
    case "stopped": return { title: "Print stopped early", body: `${it}${n.why ? `. ${n.why}` : ""}`, path: job ?? "/printing" };
    case "paused": return { title: "Print paused, needs you", body: `${it}${n.why ? `. ${n.why}` : ""}`, path: "/printing" };
    case "started": return { title: "Print started", body: it, path: "/printing" };
    case "layer": return { title: "First layer done", body: `${it}. A good moment to look at it.`, path: "/printing" };
    case "percent": return { title: `Print ${n.value}% done`, body: it, path: "/printing" };
    case "minutes": return { title: `About ${n.value} minutes left`, body: it, path: "/printing" };
    case "lost": return { title: `Can't reach ${n.printer}`, body: `It was printing ${n.title}. It may be switched off, or the network may be down.`, path: "/printing" };
    case "problem": return { title: `${n.printer} reports a problem`, body: n.why ?? "Open the app to see which.", path: "/printers" };
    case "low": return { title: "Filament is low", body: of, path: "/spools" };
    case "humidity": return { title: "Filament is getting damp", body: `${n.printer}: humidity ${n.title}`, path: "/printers" };
    case "dried": return { title: "Drying has ended", body: of, path: "/printers" };
    case "ready": return n.chat ? { title: n.failed ? "Claude couldn't finish" : "Claude has answered", body: "Open the chat to see it.", path: `/chat/${encodeURIComponent(n.chat)}` } : { title: "Ready to print", body: n.title, path: job ?? "/prints" };
    case "yes": return n.job ? { title: "A print waits for your yes", body: it, path: job ?? "/" } : { title: n.paid ? "A paid step waits for your yes" : "A question waits for you", body: "Open the app to answer.", path: "/" };
    case "signin": return { title: "New sign-in to your account", body: `${n.title}. If this wasn't you, sign it out in Settings and change your password.`, path: "/settings/connections" };
    case "backup": return { title: "The backup failed", body: "Settings says why.", path: "/settings/system" };
    case "update": return { title: "An update is ready", body: "Install it in Settings.", path: "/settings/system" };
  }
}

const wants = (c: Choices, n: Notice) => has(c, n.kind) && (!isLimit(n.kind) || !!n.passed?.includes(c[n.kind]))
  && !(KINDS[n.kind].needs === "prints" && n.printer && c.without.includes(n.printer));

interface Hearer { p: Person; c: Choices; devices: Row[] }
/** Everyone who should hear this, each with their devices. */
function hears(db: DatabaseSync, n: Notice): Hearer[] {
  const rows = everyones(db, () => db.prepare('select d.*, s."expiresAt" until from devices d join session s on s.id=d.session and s."userId"=d.user').all()) as unknown as (Row & { until: string | number })[];
  const by = new Map<string, Row[]>();
  for (const d of rows) if (new Date(d.until) > new Date() && d.session !== n.session && !offOn(d).includes(n.kind)) by.set(d.user, [...(by.get(d.user) ?? []), d]);
  return [...by].flatMap(([user, devices]) => {
    const p = personWith(db, user);
    if (!p || !may(p, n.kind) || (n.kind === "yes" && n.job && !p.may.includes("prints")) || (n.user ? n.user !== p.id : n.home && n.home !== p.home)) return [];
    const c = choices(db, p);
    // a chat that ended by asking for a yes: one notification, and that is the question's
    const left = n.asking && p.may.includes("prints") && has(c, "yes") ? devices.filter((d) => offOn(d).includes("yes")) : devices;
    return wants(c, n) && left.length ? [{ p, c, devices: left }] : [];
  });
}

const EVERY = 5000;
/** How far a print is, is no news after a while. */
const life = (k: Kind) => (["started", "layer", "percent", "minutes"].includes(k) ? 1800_000 : KEPT);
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
  const db = await accounts();
  const ours = owns(db).map((n): Notice => ({ printer: null, why: null, home: null, job: null, ...n, title: n.title ?? "" }));
  const theirs = await engine<unknown>("/private/notices", { for: "nobody", signal: AbortSignal.timeout(10_000) })
    .then((r) => z.object({ notices: z.array(Notice) }).parse(r).notices.map((n): Notice => ({ ...n, at: n.at * 1000 })), (e) => { if (!ours.length) throw e; return null; });
  const all = [...ours, ...(theirs ?? [])];
  if (theirs) for (const id of tries.keys()) if (!all.some((n) => n.id === id)) tries.delete(id);
  const over: string[] = [];
  for (const n of all) if (await one(db, n)) { if (n.user) ownSent(db, n.id); else over.push(n.id); }
  if (over.length) await engine("/private/notices/sent", { for: "nobody", body: { ids: over }, signal: AbortSignal.timeout(10_000) });
}

/** Sends one to everyone it is for. True when it is over: each device has it, refused it, or it is too old. */
async function one(db: DatabaseSync, n: Notice): Promise<boolean> {
  const t = tries.get(n.id) ?? { done: new Set<string>(), next: 0, wait: 15_000 };
  if (Date.now() - n.at > life(n.kind)) return true;
  if (t.next > Date.now()) return false;
  tries.set(n.id, t);
  everyones(db, () => db.exec('delete from main.devices where user not in (select id from "user")'));
  // a restart in between can send one twice; with the same tag it takes the place of the first
  const later = (await Promise.all(hears(db, n).map(async ({ p, c, devices }) => {
    const w = words(n, p.home), was = how(db, n.id, p.id), put = (h: Told["how"]) => told(db, p.id, { id: n.id, at: n.at, kind: n.kind, ...w, how: h });
    // what comes in quiet hours is never sent afterwards either
    const hush = was === "quiet" || (!(c.quiet.urgent && URGENT.includes(n.kind)) && (quiet(c, n.at) || quiet(c, Date.now())));
    if (hush) { if (!was || was === "unsent") put("quiet"); return false; }
    if (!was) put("unsent");
    const went = await Promise.all(devices.filter((d) => !t.done.has(d.endpoint)).map(async (d) => {
      const r = await push(d, message(d, w, n.id), Math.round(life(n.kind) / 1000));
      if (r === "gone") drop(db, d.endpoint);
      if (r !== "later") t.done.add(d.endpoint);
      return r;
    }));
    if (went.includes("sent")) put("sent");
    return went.includes("later");
  }))).some(Boolean);
  if (!later) return true;
  t.next = Date.now() + t.wait;
  t.wait = Math.min(t.wait * 2, 600_000);
  return false;
}
