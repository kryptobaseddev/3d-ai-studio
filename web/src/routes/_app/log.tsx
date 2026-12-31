import { createFileRoute } from "@tanstack/react-router";
import { Activity, ActivitySearch } from "../../features/settings/Activity";

export const Route = createFileRoute("/_app/log")({ validateSearch: ActivitySearch, component: () => <Activity search={Route.useSearch()} /> });
