import { createFileRoute } from "@tanstack/react-router";
import { ConnectedPage, ConnectedSearch } from "../../features/settings/connected";

export const Route = createFileRoute("/_app/settings/connections")({ validateSearch: ConnectedSearch, component: () => <ConnectedPage search={Route.useSearch()} /> });
