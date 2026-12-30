import { createFileRoute } from "@tanstack/react-router";
import { memory } from "../../server/ai/chat.server";

export const Route = createFileRoute("/api/memory")({ server: { handlers: { GET: memory, POST: memory } } });
