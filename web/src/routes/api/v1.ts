import { createFileRoute } from "@tanstack/react-router";
import { agents } from "../../server/agents.server";

export const Route = createFileRoute("/api/v1")({ server: { handlers: { ANY: ({ request }) => agents(request) } } });
