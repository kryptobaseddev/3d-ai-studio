import { createHash } from "node:crypto";
import { hostOk } from "./env.server";

const CSP = "default-src 'self'; script-src SCRIPTS 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; connect-src 'self' blob: data:; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
const no = () => Response.json({ error: "not allowed" }, { status: 403 });

/** Pages start themselves with small inline scripts. Allow exactly those, by their hash. */
export function pageCsp(html: string) {
  const own = new Set([...html.matchAll(/<script(?![^>]*\ssrc=)[^>]*>([\s\S]*?)<\/script>/g)].filter((m) => m[1]).map((m) => `'sha256-${createHash("sha256").update(m[1]).digest("base64")}'`));
  return CSP.replace("SCRIPTS", ["'self'", ...own].join(" "));
}

export async function gate<R extends { response: Response }>(request: Request, next: () => R | Promise<R>): Promise<R | Response> {
  if (!hostOk(request.headers.get("host"))) return no();
  const origin = request.headers.get("origin");
  if (origin && new URL(origin === "null" ? "null://x" : origin).host !== request.headers.get("host")) return no();
  const r = await next();
  const h = r.response.headers;
  h.set("X-Content-Type-Options", "nosniff");
  h.set("Referrer-Policy", "same-origin");
  if (!h.has("Cache-Control")) h.set("Cache-Control", "no-store");
  if (!h.get("content-type")?.startsWith("text/html")) return r;
  // an address of the API asked in a way it doesn't know would get the app's page
  if (new URL(request.url).pathname.match(/^\/api\/(?!auth\/)/)) return Response.json({ error: "this address doesn't take that kind of request" }, { status: 405, headers: { "X-Content-Type-Options": "nosniff", "Cache-Control": "no-store" } });
  const html = await r.response.text();
  h.set("Content-Security-Policy", pageCsp(html));
  h.delete("content-length");
  return { ...r, response: new Response(html, { status: r.response.status, headers: h }) };
}
