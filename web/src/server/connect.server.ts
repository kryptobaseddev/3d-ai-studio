/**
 * Agents that sign in instead of using a pasted key, such as claude.ai: OAuth for /mcp, from Better Auth's own plugins.
 * The person signs in here, presses Allow, and the agent shows in their Settings like one with a key, both switches off.
 * Clients say who they are with a web address (CIMD), so nothing is registered here and strangers can't fill the database.
 */
import type { DatabaseSync } from "node:sqlite";
import type { BetterAuthPlugin } from "better-auth";
import { APIError, createAuthMiddleware, sessionMiddleware } from "better-auth/api";
import { jwt } from "better-auth/plugins/jwt";
import { cimd } from "@better-auth/cimd";
import { fetchClientMetadataResource } from "@better-auth/cimd/node";
import { mcp } from "@better-auth/mcp";
import { engine } from "./engine.server";
import { origin } from "./env.server";
import { personWith } from "./people.server";

/** Where agents that sign in find us, or null when this app has no address they could trust: OAuth needs https, or this same computer. */
export function signInAt(): string | null {
  const o = origin(), u = new URL(o);
  return u.protocol === "https:" || ["localhost", "127.0.0.1"].includes(u.hostname) ? `${o}/mcp` : null;
}
/** Only for people who use that very address: another name for this machine can't take part. */
export const canSignIn = (host: string | null) => !!signInAt() && new URL(signInAt()!).host === host?.toLowerCase();

const BASE = "/api/auth", OAUTH = ["/oauth2/authorize", "/oauth2/consent", "/oauth2/token", "/oauth2/revoke"];

const doors = (db: DatabaseSync) => ({
  id: "connect",
  // the plugins bring many more addresses, for managing clients and such. None of those are needed, so none answer
  async onRequest(request) {
    const u = new URL(request.url);
    let path: string;
    try { path = decodeURIComponent(u.pathname).toLowerCase(); } catch { return { response: new Response("Not Found", { status: 404 }) }; }
    if (!path.startsWith(BASE) || !/\/(oauth2|admin)(\/|$)/.test(path)) return;
    if (!OAUTH.includes(u.pathname.slice(BASE.length))) return { response: new Response("Not Found", { status: 404 }) };
    if (!path.endsWith("/authorize")) return;
    if (request.method !== "GET") return { response: new Response(null, { status: 405, headers: { Allow: "GET" } }) };
    // ask every time: any program on a computer can claim to be Claude Code, and an agent removed in Settings must not come back unseen
    u.searchParams.set("prompt", "consent");
    return { request: new Request(u, request) };
  },
  hooks: { before: [{
    matcher: (c) => c.path === "/oauth2/consent" && c.body?.accept === true,
    handler: createAuthMiddleware({ use: [sessionMiddleware] }, async (c) => {
      if (!personWith(db, c.context.session.user.id)?.may.includes("agents")) throw new APIError("FORBIDDEN", { message: "An admin hasn't let you connect agents yet." });
    }),
  }], after: [{
    matcher: (c) => c.path === "/oauth2/consent",
    // the person pressed Allow, and the answer that goes back to the agent carries a code: now it exists
    handler: createAuthMiddleware(async (c) => {
      const got = c.context.returned as { url?: string } | undefined, me = c.context.session && personWith(db, c.context.session.user.id);
      if (!me || !got?.url || c.body?.accept !== true || !new URL(got.url, origin()).searchParams.has("code")) return;
      const client = new URLSearchParams(String(c.body.oauth_query)).get("client_id")!;
      const row = await c.context.adapter.findOne<{ name?: string }>({ model: "oauthClient", where: [{ field: "clientId", value: client }] });
      await engine("/private/agent-connected", { for: me, body: { client, name: row?.name ?? "" } })
        .catch(() => { throw new APIError("INTERNAL_SERVER_ERROR", { message: "The app is still starting. Try again in a moment." }); });
    }),
  }] },
} satisfies BetterAuthPlugin);

export const connecting = (db: DatabaseSync) => {
  const resource = signInAt();
  // /connect/start only packs the request up for the /connect page, where a signed-out person signs in first
  return resource ? [doors(db), jwt({ disableSettingJwtHeader: true }), mcp({ loginPage: "/connect/start", consentPage: "/connect/start", resource, scopes: ["mcp", "offline_access"], signedQueryExpiresIn: 1800 }),
    cimd({ fetchClientMetadataResource, metadataProfile: "mcp-2026-07-28" })] : [];
};
