import { randomInt } from "node:crypto";
import { chmodSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { betterAuth, type BetterAuthPlugin } from "better-auth";
import { APIError, createAuthEndpoint, sessionMiddleware } from "better-auth/api";
import { setSessionCookie } from "better-auth/cookies";
import { getMigrations } from "better-auth/db/migration";
import { twoFactor } from "better-auth/plugins/two-factor";
import { tanstackStartCookies } from "better-auth/tanstack-start";
import { z } from "zod";
import brand from "../../../harness/studio3d/app/brand.json";
import { authSecret, configDir, secure } from "./env.server";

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

function build(db: DatabaseSync) {
  return betterAuth({
    database: db, secret: authSecret(), basePath: "/api/auth",
    // people reach the app by address, by name and through a proxy, so the origin must match the address in use
    trustedOrigins: (req) => { const h = req?.headers.get("host"); return h ? [`http://${h}`, `https://${h}`] : []; },
    emailAndPassword: { enabled: true, minPasswordLength: 8, autoSignIn: true },
    session: { expiresIn: 60 * 60 * 24 * 180, updateAge: 60 * 60 * 24 },
    rateLimit: { enabled: true, window: 60, max: 200, customRules: { "/sign-in/email": { window: 600, max: 10 }, "/sign-up/email": { window: 600, max: 5 }, "/two-factor/*": { window: 600, max: 20 } } },
    advanced: { useSecureCookies: secure(), cookiePrefix: "studio", ipAddress: { ipAddressHeaders: ["x-client-ip"] } },
    telemetry: { enabled: false },
    databaseHooks: { user: { create: { before: async () => {
      if (owned(db)) throw new APIError("FORBIDDEN", { message: "This app already has an owner. Sign in instead." });
    } } } },
    plugins: [pairing, twoFactor({ issuer: brand.name }), tanstackStartCookies()],
  });
}
type Auth = ReturnType<typeof build>;

const owned = (db: DatabaseSync) => !!db.prepare('select 1 from "user" limit 1').get();
let ready: Promise<{ auth: Auth; db: DatabaseSync }> | undefined;

/** Opened on first use, with its tables made or brought up to date. */
function open() {
  return (ready ??= (async () => {
    const path = join(configDir(), "accounts.db");
    const db = new DatabaseSync(path);
    chmodSync(path, 0o600);
    const auth = build(db);
    await (await getMigrations(auth.options)).runMigrations();
    return { auth, db };
  })());
}
export const getAuth = async () => (await open()).auth;
export const hasOwner = async () => owned((await open()).db);
export const whoIs = async (headers: Headers) => (await getAuth()).api.getSession({ headers });
