import { createFileRoute } from "@tanstack/react-router";
import { updates } from "../../server/knowledge/updates.server";

export const Route = createFileRoute("/api/knowledge")({ server: { handlers: { GET: updates, POST: updates } } });
