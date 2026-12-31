import { createFileRoute } from "@tanstack/react-router";
import { forEngine } from "../../server/knowledge/mine.server";

export const Route = createFileRoute("/api/knowledge_/agent")({ server: { handlers: { POST: forEngine } } });
