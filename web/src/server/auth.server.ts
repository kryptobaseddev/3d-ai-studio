import { randomInt } from "node:crypto";
import { chmodSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { betterAuth, type BetterAuthPlugin } from "better-auth";
import { APIError, createAuthEndpoint, sessionMiddleware } from "better-auth/api";
import { setSessionCookie } from "better-auth/cookies";
import { getMigrations } from "better-auth/db/migration";
import { admin } from "better-auth/plugins/admin";
import { twoFactor } from "better-auth/plugins/two-factor";
import { tanstackStartCookies } from "better-auth/tanstack-start";
import { z } from "zod";
import brand from "../../../harness/studio3d/app/brand.json";
import { connecting } from "./connect.server";
import { authSecret, configDir, origin, secure } from "./env.server";
import { moveOld } from "./costs.server";
import { browser } from "../lib/text";
import { prepareLogins, seen } from "./logins.server";
import { prepareNotices, signedIn } from "./notices.server";
import { anyone, asPerson, newcomer, people, personAt, personWith, prepare, settle, signupsOpen } from "./people.server";
import type { Person } from "./rights";
import { prepareRoles, roles } from "./roles.server";

const LETTERS = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const tidy = (s: string) => s.toUpperCase().replace(/[^A-Z0-9]/g, "");

/** A signed-in device shows a QR code; the phone that scans it gets a login of its own, once, within ten minutes. */
const pairing = {
  id: "pairing",
  endpoints: {
    startPairing: createAuthEndpoint("/pair/start", { method: "POST", use: [sessionMiddleware] }, async (c) => {
      const code = Array.from({ length: 10 }, () => LETTERS[randomInt(LETTERS.length)]).join("");
      await c.context.internalAdapter.createVerificationValue({ identifier: `pair:${code}`, value: c.context.session.user.id, expiresAt: new Date(Date.now() + 600_000) });
      return c.json({ code: `${code.slice(0, 5)}-${code.slice(5)}` });
    }),
    finishPairing: createAuthEndpoint("/pair/finish", { method: "POST", body: z.object({ code: z.string().max(40) }) }, async (c) => {
      const hit = await c.context.internalAdapter.consumeVerificationValue(`pair:${tidy(c.body.code)}`);
      const user = hit && hit.expiresAt > new Date() ? await c.context.internalAdapter.findUserById(hit.value) : null;
      if (!user) throw new APIError("BAD_REQUEST", { message: "That code has been used or is too old. Make a new one in Settings." });
      await setSessionCookie(c, { session: await c.context.internalAdapter.createSession(user.id), user });
      return c.json({ ok: true });
    }),
  },
  rateLimit: [{ pathMatcher: (p) => p === "/pair/finish", window: 600, max: 20 }],
} satisfies BetterAuthPlugin;

const ADMIN = Object.values(admin().endpoints).map((e) => e.path);

function build(db: DatabaseSync) {
  return betterAuth({
    database: db, secret: authSecret(), baseURL: origin(), basePath: "/api/auth",
    // people reach the app by address, by name and through a proxy, so the origin must match the address in use
    trustedOrigins: (req) => { const h = req?.headers.get("host"); return h ? [`http://${h}`, `https://${h}`] : []; },
    emailAndPassword: { enabled: true, minPasswordLength: 8, autoSignIn: true },
    session: { expiresIn: 60 * 60 * 24 * 180, updateAge: 60 * 60 * 24 },
    rateLimit: { enabled: true, window: 60, max: 200, customRules: { "/sign-in/email": { window: 600, max: 10 }, "/sign-up/email": { window: 600, max: 5 }, "/two-factor/*": { window: 600, max: 20 } } },
    advanced: { useSecureCookies: secure(), cookiePrefix: "studio", ipAddress: { ipAddressHeaders: ["x-client-ip"] } },
    telemetry: { enabled: false },
    databaseHooks: { user: { create: {
      before: async (user, c) => ({ data: { ...user, ...newcomer(db, user, c?.path, c?.headers ?? c?.request?.headers) } }),
      after: async () => settle(db),
    } }, session: { create: { after: async (s, c) => {
      const was = c?.context?.session?.user;
      if (was?.id === s.userId) return;                      // the same person getting a fresh login is no new sign-in
      try { signedIn(db, s.userId, s.id, browser(s.userAgent)); } catch (e) { console.error(`a sign-in was not noted: ${(e as Error).name}`); }       // never keeps anyone out
    } } } },
    // roles and blocking come from the admin plugin. Its own addresses are off: people.server.ts has the few we need, with our rules
    disabledPaths: [...ADMIN, "/token"],
    plugins: [pairing, people(db), admin({ roles, bannedUserMessage: "This account is blocked. Ask an admin." }), twoFactor({ issuer: brand.name }), ...connecting(db), tanstackStartCookies()],
  });
}
type Auth = ReturnType<typeof build>;

let ready: Promise<{ auth: Auth; db: DatabaseSync }> | undefined;

/** Opened on first use, with its tables made or brought up to date. */
function open() {
  return (ready ??= (async () => {
    const path = join(configDir(), "accounts.db");
    const db = new DatabaseSync(path);
    chmodSync(path, 0o600);
    const auth = build(db);
    await (await getMigrations(auth.options)).runMigrations();
    prepare(db);
    prepareNotices(db);
    prepareLogins(db);
    settle(db);
    prepareRoles(db);
    moveOld(db);
    return { auth, db };
  })());
}
export const getAuth = async () => (await open()).auth;
/** Has anyone set the app up yet, and may strangers make an account? */
export const door = async () => { const { db } = await open(); return { owned: anyone(db), signups: signupsOpen(db) }; };
/** The signed-in person, with what they may do right now, or null. */
export async function whoIs(headers: Headers): Promise<(Person & { session: string; twoStep: boolean }) | null> {
  const { auth, db } = await open();
  const s = await auth.api.getSession({ headers });
  const p = s && (db.prepare('select * from "user" where id=?').get(s.user.id) as unknown as Parameters<typeof asPerson>[0] & { banned: number | null; twoFactorEnabled: number | null } | undefined);
  if (!p || p.banned) return null;
  try { seen(db, s.session.id); } catch (e) { console.error(`a login's last use was not noted: ${(e as Error).name}`); }
  return { ...asPerson(p), session: s.session.id, twoStep: !!p.twoFactorEnabled };
}
export const whoHas = async (id: string) => personWith((await open()).db, id);
/** What the Allow page shows about the app that is asking. Its name is only what it calls itself, so its address goes with it. */
export async function whoAsks(client: string) {
  const r = (await open()).db.prepare('select name from "oauthClient" where "clientId"=?').get(client) as { name: string | null } | undefined;
  return r ? { name: r.name ?? "", site: new URL(client).host } : null;
}
export const whoOwns = async (home: string) => personAt((await open()).db, home);
/** Sign out one of the asking person's own logins. */
export const endLogin = async (headers: Headers, token: string) => void (await (await open()).auth.api.revokeSession({ headers, body: { token } }));
/** The accounts' database, for what belongs to a login. */
export const accounts = async () => (await open()).db;
