import { createFileRoute } from "@tanstack/react-router";
import { PlateSearch, PlateStart } from "../../features/plate/Start";

export const Route = createFileRoute("/_app/plate/")({ validateSearch: PlateSearch, component: () => <PlateStart search={Route.useSearch()} /> });
