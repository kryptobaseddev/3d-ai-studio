import { randomBytes } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import { z } from "zod";
import { ALL, LIMITS, type Choices, type Kind } from "../lib/kinds";
import type { Person } from "./rights";
import { everyones, guard, mine } from "./rows.server";

/**
 * What people chose to hear about, what waits to be sent that the engine doesn't know of, and what was sent. All of it is in accounts.db and goes with
 * the account. Sending is in notify.server.ts.
 */
const OLD: Kind[] = ["finished", "stopped", "paused"];
const DAY = 86_400_000, DAYS = 30, MOST = 100;             // what was sent: how long, and how many for each person
export const KEPT = 12 * 3600_000;                         // an older one is no news, as in the engine
/** Someone who has the page open sees it there, and the page says so within this time. */
const LOOKING = 25_000;

export function prepareNotices(db: DatabaseSync) {
  db.exec("begin immediate");
  try {
    db.exec("create table if not exists devices(endpoint text primary key, p256dh text not null, auth text not null, user text not null, session text not null, site text not null, at integer not null)");
    if (!db.prepare("select 1 from pragma_table_info('devices') where name='off'").get()) db.exec("alter table devices add column off text not null default '[]'");
    db.exec("create table if not exists notify_choices(user text primary key, said text not null)");
    // whoever turned them on with a version that had no choice keeps those three, and hears of nothing new. At every start, since they may have gone back to one for a while
    db.prepare("insert into notify_choices(user, said) select distinct user, ? from devices where user not in (select user from notify_choices)").run(JSON.stringify({ on: OLD }));
    db.exec(`create table if not exists notify_own(id text primary key, user text not null, at integer not null, after integer not null, said text not null);
      create table if not exists notify_sent(id text not null, user text not null, at integer not null, kind text not null, title text not null, body text not null, path text not null, how text not null, primary key(id, user))`);
    db.exec("commit");
  } catch (e) { db.exec("rollback"); throw e; }
  guard(db, { devices: "user", notify_choices: "user", notify_own: "user", notify_sent: "user" });
}

// ---- choices

const time = z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/);
const zone = z.string().max(60).refine((z) => { try { new Intl.DateTimeFormat("en", { timeZone: z }); return true; } catch { return false; } }, "That time zone isn't known here.");
const limit = (of: readonly number[]) => z.number().refine((n) => n === 0 || of.includes(n), "Choose one of the list.");
export const Said = z.object({
  on: z.array(z.enum(ALL)), percent: limit(LIMITS.percent), minutes: limit(LIMITS.minutes), humidity: limit(LIMITS.humidity),
  quiet: z.object({ on: z.boolean(), from: time, to: time, urgent: z.boolean() }), zone, without: z.array(z.string().max(200)).max(50),
}).partial();

/** Nobody has chosen yet: what a first device starts with. */
const usual = (p: Person): Choices => ({ on: [...OLD, "lost", "signin", ...(p.admin ? ["backup" as const] : [])], percent: 0, minutes: 0, humidity: 0, quiet: { on: false, from: "22:00", to: "07:00", urgent: true }, zone: "UTC", without: [] });
export function choices(db: DatabaseSync, p: Person): Choices {
  const r = mine(db, p.id, () => db.prepare("select said from notify_choices").get()) as { said: string } | undefined;
  if (!r) return usual(p);
  let said: unknown;
  try { said = JSON.parse(r.said); } catch { said = null; }
  const read = Said.safeParse(said);
  return { ...usual(p), on: OLD, ...(read.success && read.data) };
}
export function choose(db: DatabaseSync, p: Person, said: z.infer<typeof Said>) {
  const all = { ...choices(db, p), ...said };
  mine(db, p.id, () => db.prepare("insert into main.notify_choices(user, said) values(?,?) on conflict(user) do update set said=excluded.said").run(p.id, JSON.stringify(all)));
}

/** They turn on their first device: from here on what they start with is theirs, whatever they may do later. */
export const begins = (db: DatabaseSync, p: Person) => mine(db, p.id, () => void db.prepare("insert or ignore into main.notify_choices(user, said) values(?,?)").run(p.id, JSON.stringify(usual(p))));

/** Is it quiet for them at this moment? */
export function quiet(c: Choices, at: number) {
  if (!c.quiet.on || c.quiet.from === c.quiet.to) return false;
  let t: string;
  try { t = new Intl.DateTimeFormat("en-GB", { timeZone: c.zone, hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).format(at); } catch { return false; }
  const { from, to } = c.quiet;
  return from < to ? t >= from && t < to : t >= from || t < to;
}

// ---- what the engine doesn't know of

export const Own = z.object({ kind: z.enum(["ready", "signin"]), chat: z.string().optional(), session: z.string().optional(), failed: z.boolean().optional(), asking: z.boolean().optional(), title: z.string().optional() });
/** Nothing is kept for someone without a device. */
function own(db: DatabaseSync, user: string, said: z.infer<typeof Own>, after = 0) {
  mine(db, user, () => {
    if (!db.prepare("select 1 from devices where session<>?").get(said.session ?? "")) return;
    db.prepare("insert into main.notify_own(id, user, at, after, said) values(?,?,?,?,?)").run(randomBytes(8).toString("hex"), user, Date.now(), Date.now() + after, JSON.stringify(said));
  });
}
/** A chat's answer has ended. Not sent when they have it on screen. `asking`: it waits for a yes, which they hear about anyway. */
export const answered = (db: DatabaseSync, user: string, chat: string, failed: boolean, asking: boolean) => own(db, user, { kind: "ready", chat, failed, asking }, LOOKING);
/** `on` is the kind of device, never where it is. Told only if the login is still there when it is sent: with two-step sign-in the one for the password alone is
 * taken back at once, unless the device is trusted. */
export const signedIn = (db: DatabaseSync, user: string, session: string, on: string) => own(db, user, { kind: "signin", session, title: on }, 3000);
export const seenChat = (db: DatabaseSync, user: string, chat: string) => mine(db, user, () => void db.prepare("delete from main.notify_own where user=? and json_extract(said, '$.chat')=?").run(user, chat));
/** Everyone's, to be sent. */
export const owns = (db: DatabaseSync) => everyones(db, () => {
  db.prepare("delete from main.notify_own where at<?").run(Date.now() - KEPT);
  db.prepare("delete from main.notify_own where after<=? and json_extract(said, '$.kind')='signin' and json_extract(said, '$.session') not in (select id from session)").run(Date.now());
  return (db.prepare("select * from notify_own where after<=? order by at").all(Date.now()) as unknown as { id: string; user: string; at: number; said: string }[]).map((r) => ({ id: r.id, user: r.user, at: r.at, ...Own.parse(JSON.parse(r.said)) }));
});
export const ownSent = (db: DatabaseSync, id: string) => everyones(db, () => void db.prepare("delete from main.notify_own where id=?").run(id));

// ---- what was sent

export type How = "sent" | "quiet" | "unsent";
export interface Told { id: string; at: number; kind: Kind; title: string; body: string; path: string; how: How }
export const how = (db: DatabaseSync, id: string, user: string) => (mine(db, user, () => db.prepare("select how from notify_sent where id=?").get(id)) as { how: How } | undefined)?.how;
export function told(db: DatabaseSync, user: string, t: Told) {
  mine(db, user, () => {
    db.prepare("insert into main.notify_sent(id, user, at, kind, title, body, path, how) values(?,?,?,?,?,?,?,?) on conflict(id, user) do update set how=excluded.how").run(t.id, user, t.at, t.kind, t.title, t.body, t.path, t.how);
    db.prepare("delete from main.notify_sent where user=? and id not in (select id from notify_sent order by at desc limit ?)").run(user, MOST);
  });
  everyones(db, () => db.prepare("delete from main.notify_sent where at<?").run(Date.now() - DAYS * DAY));
}
export const history = (db: DatabaseSync, user: string) =>
  mine(db, user, () => db.prepare("select id, at, kind, title, body, path, how from notify_sent where at>=? order by at desc, id").all(Date.now() - DAYS * DAY)) as unknown as Told[];

/** An account is removed. */
export const forgetNotices = (db: DatabaseSync, user: string) =>
  mine(db, user, () => { for (const t of ["devices", "notify_choices", "notify_own", "notify_sent"]) db.prepare(`delete from main.${t} where user=?`).run(user); });
