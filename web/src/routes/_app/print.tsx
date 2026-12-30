import { createFileRoute } from "@tanstack/react-router";
import { Prepare } from "../../features/prints/Prepare";
import { PrintSearch } from "../../lib/schemas";

export const Route = createFileRoute("/_app/print")({ validateSearch: PrintSearch, component: () => <Prepare search={Route.useSearch()} /> });
