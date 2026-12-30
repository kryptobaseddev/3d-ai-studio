import { createFileRoute } from "@tanstack/react-router";
import { getAuth } from "../server/auth.server";
import { canSignIn } from "../server/connect.server";

/** How an agent that wants to sign in finds out where. */
export const Route = createFileRoute("/.well-known/$")({ server: { handlers: { ANY: async ({ request }) =>
  canSignIn(request.headers.get("host")) ? (await getAuth()).handler(request) : new Response("Not Found", { status: 404 }) } } });
