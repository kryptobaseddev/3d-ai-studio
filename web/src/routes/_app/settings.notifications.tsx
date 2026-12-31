import { createFileRoute } from "@tanstack/react-router";
import { NotificationsPage, NotificationsSearch } from "../../features/settings/Notifications";

export const Route = createFileRoute("/_app/settings/notifications")({ validateSearch: NotificationsSearch, component: () => <NotificationsPage search={Route.useSearch()} /> });
