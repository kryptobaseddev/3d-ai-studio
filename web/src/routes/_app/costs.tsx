import { createFileRoute } from "@tanstack/react-router";
import { Costs, CostsSearch } from "../../features/costs";

export const Route = createFileRoute("/_app/costs")({ validateSearch: CostsSearch, component: () => <Costs search={Route.useSearch()} /> });
