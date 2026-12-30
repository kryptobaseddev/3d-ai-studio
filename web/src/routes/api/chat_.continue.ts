import { createFileRoute } from "@tanstack/react-router";
import { carryOn } from "../../server/ai/chat.server";

export const Route = createFileRoute("/api/chat_/continue")({ server: { handlers: { POST: carryOn } } });
