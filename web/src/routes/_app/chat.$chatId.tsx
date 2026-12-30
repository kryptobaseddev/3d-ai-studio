import { createFileRoute } from "@tanstack/react-router";
import { Conversation } from "../../features/chat";

export const Route = createFileRoute("/_app/chat/$chatId")({ component: () => { const { chatId } = Route.useParams(); return <Conversation key={chatId} id={chatId} />; } });
