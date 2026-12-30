import { createFileRoute } from "@tanstack/react-router";
import { open, send } from "../../server/ai/chat.server";

export const Route = createFileRoute("/api/chat")({ server: { handlers: { GET: open, POST: send } } });
