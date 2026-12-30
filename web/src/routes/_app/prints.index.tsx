import { createFileRoute } from "@tanstack/react-router";
import { Prints, PrintsSearch } from "../../features/prints";

export const Route = createFileRoute("/_app/prints/")({ validateSearch: PrintsSearch, component: () => <Prints search={Route.useSearch()} /> });
