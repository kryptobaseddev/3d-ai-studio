import { createFileRoute } from "@tanstack/react-router";
import { Library, LibrarySearch } from "../../features/library";

export const Route = createFileRoute("/_app/library/")({ validateSearch: LibrarySearch, component: () => <Library search={Route.useSearch()} /> });
