import { requireMcpAuth } from "@better-auth/mcp";
import { getAuth, whoHas, whoOwns } from "./auth.server";
import { canSignIn, signInAt } from "./connect.server";
import { agentCall, engine } from "./engine.server";
import type { Person } from "./rights";

/** No key, or one that isn't valid. The header tells an agent that can sign in where to do that. */
const stranger = (request: Request) => Response.json({ error: "a valid agent key is needed" }, { status: 401, headers: { "www-authenticate":
  canSignIn(request.headers.get("host")) ? `Bearer resource_metadata="${signInAt()!.replace(/\/mcp$/, "/.well-known/oauth-protected-resource/mcp")}", scope="mcp offline_access"` : "Bearer" } });

/** An agent works for as long as its person may have one. */
const allowed = (p: Person | null | "" | undefined): p is Person => !!p && p.may.includes("agents");

/** Agents outside the app. Their key, or their sign-in, opens this one address, as the person it belongs to. */
export async function agents(request: Request): Promise<Response> {
  const token = /^Bearer (\S{1,4000})$/.exec(request.headers.get("authorization") ?? "")?.[1];
  if (!token) return stranger(request);
  if (token.startsWith("agent_")) {
    const { home } = await engine<{ home: string | null }>("/private/agent-owner", { for: "nobody", body: { key: token } });
    const owner = home && (await whoOwns(home));
    return allowed(owner) ? agentCall(request, owner) : stranger(request);
  }
  if (!canSignIn(request.headers.get("host"))) return stranger(request);
  const auth = await getAuth();
  return requireMcpAuth(auth as unknown as Parameters<typeof requireMcpAuth>[0], async (_, claims) => {
    // the token says who and which app. Whether that still holds is looked up each time, so blocking and removing work at once
    const owner = await whoHas(String(claims.sub));
    const { id } = owner ? await engine<{ id: string | null }>("/private/agent-of", { for: owner, body: { client: String(claims.azp) } }) : { id: null };
    return allowed(owner) && id ? agentCall(request, owner, id) : stranger(request);
  }, { resource: signInAt()!, requiredScopes: ["mcp"], challengeScopes: ["mcp", "offline_access"] })(request);
}
