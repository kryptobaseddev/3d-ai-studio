import { createServerFn } from "@tanstack/react-start";
import { getRequestHeaders } from "@tanstack/react-start/server";
import { door, whoIs } from "./auth.server";

/** Who is signed in, and whether anyone has set the app up yet. */
export const getMe = createServerFn({ method: "GET" }).handler(async () => {
  const s = await whoIs(new Headers(getRequestHeaders() as HeadersInit));
  return { user: s && { id: s.id, name: s.name, email: s.email, may: s.may, twoStep: s.twoStep }, session: s?.session ?? null, ...(await door()), build: __BUILD__ };
});
