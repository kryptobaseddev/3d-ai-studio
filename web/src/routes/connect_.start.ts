import { createFileRoute } from "@tanstack/react-router";

/** The request is signed letter by letter, and the router tidies addresses, so it travels to the page in a wrapper. */
export const Route = createFileRoute("/connect_/start")({ server: { handlers: { GET: ({ request }) =>
  new Response(null, { status: 302, headers: { Location: `/connect?q=q${Buffer.from(new URL(request.url).search.slice(1)).toString("base64url")}` } }) } } });
