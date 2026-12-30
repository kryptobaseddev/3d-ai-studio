import { createFileRoute } from "@tanstack/react-router";
import { agentFile } from "../server/engine.server";

export const Route = createFileRoute("/mcp_/files/$")({ server: { handlers: { ANY: ({ request }) => agentFile(request) } } });
