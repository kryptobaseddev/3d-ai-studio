import { createFileRoute } from "@tanstack/react-router";
import { agents } from "../../server/agents.server";

/** The agents' tools as plain web calls, with the same keys. What they are: GET /api/v1 */
export const Route = createFileRoute("/api/v1/$")({ server: { handlers: { ANY: ({ request }) => agents(request) } } });
