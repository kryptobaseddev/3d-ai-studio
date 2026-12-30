import { createServerFn } from "@tanstack/react-start";
import { getRequestHeaders } from "@tanstack/react-start/server";
import { z } from "zod";
import { door, whoAsks, whoIs } from "./auth.server";
import { canSignIn } from "./connect.server";
import { origin } from "./env.server";

/** Who is signed in, and whether anyone has set the app up yet. */
export const getMe = createServerFn({ method: "GET" }).handler(async () => {
  const s = await whoIs(new Headers(getRequestHeaders() as HeadersInit));
  return { user: s && { id: s.id, name: s.name, email: s.email, may: s.may, twoStep: s.twoStep }, session: s?.session ?? null, ...(await door()), agentsSignIn: (process.env.STUDIO3D_URL ?? "").startsWith("https:") && canSignIn(getRequestHeaders().get("host")), build: __BUILD__ };
});

/** The app's own address. A picture for a shared link needs a whole one. */
export const getOrigin = createServerFn({ method: "GET" }).handler(() => origin());

/** The agent that wants to connect, from what /connect/start packed up. Signed, and checked again when the person answers. */
export const getAsking = createServerFn({ method: "GET" }).validator(z.string().max(8000)).handler(async ({ data }) => {
  const query = Buffer.from(data.slice(1), "base64url").toString(), p = new URLSearchParams(query);
  try {
    const back = new URL(p.get("redirect_uri") ?? ""), who = await whoAsks(p.get("client_id") ?? "");
    return who && Number(p.get("exp")) * 1000 > Date.now() ? { ...who, back: back.host, local: ["localhost", "127.0.0.1", "[::1]"].includes(back.hostname), query } : null;
  } catch { return null; }
});
