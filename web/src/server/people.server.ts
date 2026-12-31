import { randomBytes, timingSafeEqual } from "node:crypto";
import { readFileSync, rmSync } from "node:fs";
import { BlockList, isIP } from "node:net";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import type { BetterAuthPlugin } from "better-auth";
import { APIError, createAuthEndpoint, createAuthMiddleware, sessionMiddleware } from "better-auth/api";
import { setSessionCookie } from "better-auth/cookies";
import { z } from "zod";
import { forgetPerson } from "./ai/store.server";
import { forgetKnowledge } from "./knowledge/store.server";
import { engine } from "./engine.server";
import { configDir } from "./env.server";
import { browser } from "../lib/text";
import { forgetNotices } from "./notices.server";
import { RIGHTS, type Person } from "./rights";
import { columns, drop, held, holds, list, mayOf, save, setStart, start } from "./roles.server";

/** The first account's folder is the app's own, so everything made before there were others stays where it was. */
export const MAIN = "main";
const WEEK = 7 * 24 * 60 * 60 * 1000;

interface Row { id: string; name: string; email: string; role?: string | null; banned?: boolean | number | null; home?: string | null }

export function asPerson(u: Row): Person {
  const may = mayOf(u.role);
  return { id: u.id, name: u.name, email: u.email, admin: may.includes("admin"), home: u.home || u.id, may };
}

// ---- settings an admin changes, beside the accounts

export const prepare = (db: DatabaseSync) => db.exec("create table if not exists app_settings(name text primary key, value text not null)");
export const signupsOpen = (db: DatabaseSync) => (db.prepare("select value from app_settings where name='signups'").get() as { value: string } | undefined)?.value === "on";
const openSignups = (db: DatabaseSync, on: boolean) =>
  void db.prepare("insert into app_settings(name, value) values('signups', ?) on conflict(name) do update set value=excluded.value").run(on ? "on" : "off");

export const anyone = (db: DatabaseSync) => !!db.prepare('select 1 from "user" limit 1').get();
const active = (r: unknown) => (r && !(r as Row).banned ? asPerson(r as Row) : null);
/** Who holds a folder, for an agent's key. Nobody if they are gone or blocked. */
export const personAt = (db: DatabaseSync, home: string): Person | null => active(db.prepare('select * from "user" where home=?').get(home));
/** The same, by account id, for an agent that signed in. */
export const personWith = (db: DatabaseSync, id: string): Person | null => active(db.prepare('select * from "user" where id=?').get(id));

/** The email in STUDIO3D_ADMIN is always an admin's, and the only one that can claim an empty app. */
export const adminEmail = () => (process.env.STUDIO3D_ADMIN ?? "").trim().toLowerCase();

/** Accounts made before there were roles: the oldest is the first account, and an admin. Runs at each start and changes nothing twice. */
export function settle(db: DatabaseSync) {
  if (!db.prepare('select 1 from "user" where home=?').get(MAIN))
    db.prepare(`update "user" set home=?, role='admin' where id=(select id from "user" order by "createdAt", rowid limit 1)`).run(MAIN);
  db.exec('update "user" set home=id where home is null; create unique index if not exists user_home on "user"(home)');
  if (adminEmail()) db.prepare(`update "user" set role='admin', banned=0 where lower(email)=?`).run(adminEmail());
}

const home = new BlockList();
for (const [ip, bits] of [["127.0.0.0", 8], ["10.0.0.0", 8], ["172.16.0.0", 12], ["192.168.0.0", 16], ["169.254.0.0", 16], ["100.64.0.0", 10]] as const) home.addSubnet(ip, bits, "ipv4");   // the last is Tailscale's
for (const [ip, bits] of [["::1", 128], ["fc00::", 7], ["fe80::", 10]] as const) home.addSubnet(ip, bits, "ipv6");
/** Did this come from the internet? Asked before the proxy's settings may be right, so any address a proxy wrote down counts. */
function outside(h: Headers | undefined) {
  const from = ["x-client-ip", "x-forwarded-for", "x-real-ip", "cf-connecting-ip"].flatMap((k) => h?.get(k)?.split(",") ?? []);
  return from.map((x) => x.trim().replace(/^::ffff:(?=\d+\.)/i, "")).some((x) => x && x !== "unknown" && !(isIP(x) && home.check(x, isIP(x) === 6 ? "ipv6" : "ipv4")));
}

/** What a new account starts with. The first person gets everything; anyone else gets the role an admin chose for new people. */
export function newcomer(db: DatabaseSync, user: { email: string }, path: string | undefined, headers?: Headers) {
  if (!anyone(db)) {
    if (!adminEmail() && outside(headers))
      throw new APIError("FORBIDDEN", { message: "The first account can't be made from the internet. Open this app by its address at home, or set STUDIO3D_ADMIN to your email address." });
    if (adminEmail() && user.email.toLowerCase() !== adminEmail()) throw new APIError("FORBIDDEN", { message: "Use the email address this app was set up with." });
    return { role: "admin", home: MAIN };
  }
  if (path?.startsWith("/sign-up") && !signupsOpen(db)) throw new APIError("FORBIDDEN", { message: "Sign-up is closed. Ask an admin for an account." });
  const chief = !!adminEmail() && user.email.toLowerCase() === adminEmail();
  // nobody checks that an address is really theirs, so signing up with the admin's must not make anyone an admin
  if (chief && path?.startsWith("/sign-up")) throw new APIError("FORBIDDEN", { message: "Ask an admin for an account with that address." });
  const role = chief ? "admin" : holds(start(db), []);
  return { role, ...columns(role) };
}

// ---- what admins do with people

const same = (a: string, b: string) => { const x = Buffer.from(a), y = Buffer.from(b); return x.length === y.length && timingSafeEqual(x, y); };
/** Made by `studio3d app password` on the app's own computer, for a first account whose password is lost. */
function ownersLink(code: string) {
  const path = join(configDir(), "owner-link");
  try {
    const { code: right, until } = JSON.parse(readFileSync(path, "utf8")) as { code: string; until: number };
    if (until * 1000 < Date.now() || !same(code, right)) return false;
    rmSync(path);
    return true;
  } catch { return false; }
}

const adminOnly = createAuthMiddleware({ use: [sessionMiddleware] }, async (c) => {
  if ((c.context.session.user as Row).role !== "admin") throw new APIError("FORBIDDEN", { message: "Only an admin can do that." });
  return { session: c.context.session };
});
const Email = z.email().max(200).transform((s) => s.toLowerCase());
const Name = z.string().trim().min(1).max(60);
/** A role ("admin", one that was made, or none) and what they may do on top of it. */
const Has = z.object({ role: z.string().max(40).nullable(), extra: z.array(z.enum(RIGHTS)).max(RIGHTS.length) }).partial();

export const people = (db: DatabaseSync) => {
  const one = (id: string) => {
    const r = db.prepare('select * from "user" where id=?').get(id) as unknown as Row | undefined;
    if (!r) throw new APIError("NOT_FOUND", { message: "That person is gone." });
    return r;
  };
  type Ctx = { context: { internalAdapter: { deleteVerificationByIdentifier(i: string): Promise<unknown>; createVerificationValue(v: { identifier: string; value: string; expiresAt: Date }): Promise<unknown> } } };
  /** A link that lets one person choose a password, once, within a week. A new one ends the one before. */
  const link = async (c: Ctx, id: string) => {
    const code = randomBytes(24).toString("base64url");
    await c.context.internalAdapter.deleteVerificationByIdentifier(`join:${id}`);
    await c.context.internalAdapter.createVerificationValue({ identifier: `join:${id}`, value: code, expiresAt: new Date(Date.now() + WEEK) });
    return { code: `${id}.${code}` };
  };
  /** The first account, and the one in STUDIO3D_ADMIN, are out of other admins' reach. */
  const fixed = (r: Row) => r.home === MAIN || r.email.toLowerCase() === adminEmail();
  return {
    id: "people",
    schema: { user: { fields: {
      home: { type: "string", required: false, input: false, returned: false },
      prints: { type: "boolean", required: false, input: false, defaultValue: false },
      chat: { type: "boolean", required: false, input: false, defaultValue: false },
      credits: { type: "boolean", required: false, input: false, defaultValue: false },
    } } },
    endpoints: {
      listPeople: createAuthEndpoint("/people/list", { method: "GET", use: [adminOnly] }, async (c) => {
        const rows = db.prepare(`select u.*, (select max("updatedAt") from session s where s."userId"=u.id) seen,
          exists(select 1 from account a where a."userId"=u.id and a.password is not null) ready from "user" u order by u."createdAt", u.rowid`).all() as unknown as (Row & { seen: string | null; ready: number })[];
        return c.json({ signups: signupsOpen(db), people: rows.map((r) => {
          const p = asPerson(r);
          return { id: p.id, name: p.name, email: p.email, first: p.home === MAIN, fixed: fixed(r), blocked: !!r.banned, ready: !!r.ready, seen: r.seen && new Date(r.seen).toISOString(), ...held(r.role), may: p.may };
        }), roles: list(db), start: start(db) });
      }),
      setSignups: createAuthEndpoint("/people/signups", { method: "POST", use: [adminOnly], body: z.object({ on: z.boolean() }) }, async (c) => { openSignups(db, c.body.on); return c.json({ on: c.body.on }); }),
      setStart: createAuthEndpoint("/people/start", { method: "POST", use: [adminOnly], body: z.object({ role: z.string().max(40).nullable() }) }, async (c) => { setStart(db, c.body.role); return c.json({ ok: true }); }),
      saveRole: createAuthEndpoint("/people/role", { method: "POST", use: [adminOnly], body: z.object({ id: z.string().max(40).optional(), name: z.string().trim().min(1).max(30), may: z.array(z.enum(RIGHTS)).max(RIGHTS.length) }) }, async (c) => c.json(save(db, c.body))),
      dropRole: createAuthEndpoint("/people/role-remove", { method: "POST", use: [adminOnly], body: z.object({ id: z.string().max(40) }) }, async (c) => { drop(db, c.body.id); return c.json({ ok: true }); }),
      // which browsers, and never from where or with which token
      personLogins: createAuthEndpoint("/people/logins", { method: "GET", use: [adminOnly], query: z.object({ id: z.string() }) }, async (c) => {
        const rows = db.prepare(`select s.id, s."userAgent" agent, s."createdAt" made, s."updatedAt" changed, l.seen, s."expiresAt" until from session s left join logins l on l.session=s.id where s."userId"=?`).all(one(c.query.id).id) as unknown as { id: string; agent: string | null; made: string; changed: string; seen: number | null; until: string }[];
        return c.json(rows.filter((r) => new Date(r.until) > new Date()).map((r) => ({ id: r.id, on: browser(r.agent), made: new Date(r.made).toISOString(), seen: new Date(r.seen ? r.seen * 1000 : r.changed).toISOString() })).sort((a, b) => b.seen.localeCompare(a.seen)));
      }),
      endLogin: createAuthEndpoint("/people/sign-out", { method: "POST", use: [adminOnly], body: z.object({ id: z.string(), login: z.string().optional() }) }, async (c) => {
        const who = one(c.body.id);
        if (fixed(who) && who.id !== c.context.session.user.id) throw new APIError("FORBIDDEN", { message: "Only they can do that." });
        if (!c.body.login) await c.context.internalAdapter.deleteUserSessions(who.id);
        else {
          const s = db.prepare('select token from session where id=? and "userId"=?').get(c.body.login, who.id) as { token: string } | undefined;
          if (s) await c.context.internalAdapter.deleteSession(s.token);
        }
        return c.json({ ok: true });
      }),
      addPerson: createAuthEndpoint("/people/add", { method: "POST", use: [adminOnly], body: Has.extend({ name: Name, email: Email }) }, async (c) => {
        const { name, email } = c.body, role = holds(c.body.role === undefined ? start(db) : c.body.role, c.body.extra ?? []);
        if (await c.context.internalAdapter.findUserByEmail(email)) throw new APIError("BAD_REQUEST", { message: "Someone already has that email address." });
        const u = await c.context.internalAdapter.createUser({ name, email, emailVerified: false }, { method: "admin" });
        await c.context.internalAdapter.updateUser(u.id, { role, ...columns(role) });
        return c.json({ id: u.id, ...(await link(c, u.id)) });
      }),
      changePerson: createAuthEndpoint("/people/change", { method: "POST", use: [adminOnly], body: Has.extend({ id: z.string(), name: Name.optional(), email: Email.optional(), blocked: z.boolean().optional() }) }, async (c) => {
        const { id, role: to, extra, blocked, ...rest } = c.body, was = one(id), had = held(was.role);
        const role = to === undefined && !extra ? undefined : holds(to === undefined ? had.role : to, extra ?? had.extra), admin = role === undefined ? undefined : role === "admin";
        if (fixed(was) && (admin === false || blocked)) throw new APIError("BAD_REQUEST", { message: "This account always stays an admin." });
        if (id === c.context.session.user.id && (admin === false || blocked)) throw new APIError("BAD_REQUEST", { message: "You can't do that to yourself. Ask another admin." });
        if (rest.email && rest.email !== was.email && await c.context.internalAdapter.findUserByEmail(rest.email)) throw new APIError("BAD_REQUEST", { message: "Someone already has that email address." });
        await c.context.internalAdapter.updateUser(id, { ...rest, ...(role !== undefined && { role, ...columns(role) }), ...(blocked !== undefined && { banned: blocked }) });
        if (blocked) await c.context.internalAdapter.deleteUserSessions(id);
        return c.json({ ok: true });
      }),
      passwordLink: createAuthEndpoint("/people/link", { method: "POST", use: [adminOnly], body: z.object({ id: z.string() }) }, async (c) => {
        const was = one(c.body.id);
        if (fixed(was) && was.id !== c.context.session.user.id) throw new APIError("FORBIDDEN", { message: "Only they can change that password." });
        return c.json(await link(c, was.id));
      }),
      removePerson: createAuthEndpoint("/people/remove", { method: "POST", use: [adminOnly], body: z.object({ id: z.string() }) }, async (c) => {
        const was = one(c.body.id), me = asPerson(one(c.context.session.user.id));
        if (fixed(was)) throw new APIError("BAD_REQUEST", { message: "This account can't be removed." });
        if (was.id === me.id) throw new APIError("BAD_REQUEST", { message: "You can't remove yourself. Ask another admin." });
        // signed out first, so nothing new is made while their things go
        await c.context.internalAdapter.updateUser(was.id, { banned: true });
        await c.context.internalAdapter.deleteUserSessions(was.id);
        await engine("/private/person-gone", { for: me, body: { home: was.home || was.id, user: was.id } });
        forgetPerson(was.id);
        await forgetKnowledge(was.id, was.home || was.id);
        await c.context.internalAdapter.deleteVerificationByIdentifier(`join:${was.id}`);
        forgetNotices(db, was.id);
        await c.context.internalAdapter.deleteUser(was.id);
        return c.json({ ok: true });
      }),
      join: createAuthEndpoint("/people/join", { method: "POST", body: z.object({ code: z.string().max(200), password: z.string().min(8).max(128) }) }, async (c) => {
        const [id = "", code = ""] = c.body.code.split("."), a = c.context.internalAdapter;
        const own = id === MAIN, uid = own ? (db.prepare('select id from "user" where home=?').get(MAIN) as { id: string } | undefined)?.id ?? "" : id;
        const hit = own ? null : await a.findVerificationValue(`join:${id}`);
        const good = own ? ownersLink(code) : !!hit && hit.expiresAt > new Date() && same(code, hit.value) && !!(await a.consumeVerificationValue(`join:${id}`));
        const user = good ? await a.findUserById(uid) : null;
        if (!user) throw new APIError("BAD_REQUEST", { message: "That link has been used or is too old. Ask for a new one." });
        const password = await c.context.password.hash(c.body.password);
        if (await a.findCredentialAccount(uid)) await a.updatePassword(uid, password);
        else await a.createAccount({ userId: uid, providerId: "credential", accountId: uid, password });
        await a.deleteUserSessions(uid);                     // whoever knew the old password is out
        // someone with two-step sign-in still has to pass it
        if ((user as { twoFactorEnabled?: boolean }).twoFactorEnabled) return c.json({ signIn: true, email: user.email });
        await setSessionCookie(c, { session: await a.createSession(uid), user });
        return c.json({ signIn: false, email: user.email });
      }),
    },
    rateLimit: [{ pathMatcher: (p) => p === "/people/join", window: 600, max: 20 }],
  } satisfies BetterAuthPlugin;
};
