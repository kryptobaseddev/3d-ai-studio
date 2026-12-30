import { createFileRoute } from "@tanstack/react-router";
import { Find } from "../../features/find/Find";
import { FindSearch } from "../../features/find/types";

export const Route = createFileRoute("/_app/find")({ validateSearch: FindSearch, component: () => <Find {...Route.useSearch()} /> });
