import { createFileRoute } from "@tanstack/react-router";
import { whoOwns } from "../server/auth.server";
import { agents } from "../server/engine.server";

export const Route = createFileRoute("/mcp")({ server: { handlers: { ANY: ({ request }) => agents(request, whoOwns) } } });
