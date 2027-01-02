import { createFileRoute } from "@tanstack/react-router";
import { list, rename } from "../../server/ai/chat.server";

export const Route = createFileRoute("/api/chats")({ server: { handlers: { GET: list, POST: rename } } });
