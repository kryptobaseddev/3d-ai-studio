import { createFileRoute } from "@tanstack/react-router";
import { list } from "../../server/ai/chat.server";

export const Route = createFileRoute("/api/chats")({ server: { handlers: { GET: list } } });
