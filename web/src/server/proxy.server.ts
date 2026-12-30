import { whoIs } from "./auth.server";
import { forward } from "./engine.server";

/** The engine, for a signed-in person's browser. */
export async function proxy({ request }: { request: Request }) {
  // another website can't add this header without permission, which this server never gives
  if (!["GET", "HEAD"].includes(request.method) && request.headers.get("x-app") !== "1") return Response.json({ error: "not allowed" }, { status: 403 });
  const s = await whoIs(request.headers);
  return s ? forward(request, s.user.id) : Response.json({ error: "sign in first" }, { status: 401 });
}
