import { createFileRoute } from "@tanstack/react-router";
import { agents } from "../server/engine.server";

export const Route = createFileRoute("/mcp")({ server: { handlers: { ANY: ({ request }) => agents(request) } } });
