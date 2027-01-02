import { createFileRoute } from "@tanstack/react-router";
import { Chats, ChatsSearch } from "../../features/chat/Chats";

export const Route = createFileRoute("/_app/chats")({ validateSearch: ChatsSearch, component: () => <Chats q={Route.useSearch().q ?? ""} /> });
