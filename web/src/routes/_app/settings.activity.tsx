import { createFileRoute } from "@tanstack/react-router";
import { Activity, ActivitySearch } from "../../features/settings/Activity";

export const Route = createFileRoute("/_app/settings/activity")({ validateSearch: ActivitySearch, component: () => <Activity search={Route.useSearch()} /> });
