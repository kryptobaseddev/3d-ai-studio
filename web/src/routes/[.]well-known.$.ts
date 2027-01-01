import { createFileRoute } from "@tanstack/react-router";
import { brand } from "../lib/api";
import { getAuth } from "../server/auth.server";
import { canSignIn } from "../server/connect.server";

/** How an agent that wants to sign in finds out where, and what this is called. The name is also in rust/app/src/agents.rs, for once it is in. */
async function answer({ request }: { request: Request }) {
  if (!canSignIn(request.headers.get("host"))) return new Response("Not Found", { status: 404 });
  const r = await (await getAuth()).handler(request);
  if (request.method !== "GET" || !r.ok || !new URL(request.url).pathname.includes("oauth-protected-resource")) return r;
  return Response.json({ ...(await r.json() as object), resource_name: `${brand.name} MCP` }, { headers: { "cache-control": r.headers.get("cache-control") ?? "no-store" } });
}
export const Route = createFileRoute("/.well-known/$")({ server: { handlers: { ANY: answer } } });
