import { createServerFn } from "@tanstack/react-start";
import { getRequestHeaders } from "@tanstack/react-start/server";
import { hasOwner, whoIs } from "./auth.server";

/** Who is signed in, and whether anyone has set the app up yet. */
export const getMe = createServerFn({ method: "GET" }).handler(async () => {
  const s = await whoIs(new Headers(getRequestHeaders() as HeadersInit));
  return { user: s && { id: s.user.id, name: s.user.name, email: s.user.email, twoStep: !!s.user.twoFactorEnabled }, session: s?.session.id ?? null, owned: await hasOwner(), build: __BUILD__ };
});
