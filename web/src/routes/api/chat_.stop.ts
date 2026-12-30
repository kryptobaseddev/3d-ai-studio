import { createFileRoute } from "@tanstack/react-router";
import { stop } from "../../server/ai/chat.server";

export const Route = createFileRoute("/api/chat_/stop")({ server: { handlers: { POST: stop } } });
