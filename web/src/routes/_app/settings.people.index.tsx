import { createFileRoute } from "@tanstack/react-router";
import { ready } from "../../features/settings/access";
import { People, PeopleSearch } from "../../features/settings/People";

export const Route = createFileRoute("/_app/settings/people/")({ validateSearch: PeopleSearch, beforeLoad: ready, component: () => <People search={Route.useSearch()} /> });
