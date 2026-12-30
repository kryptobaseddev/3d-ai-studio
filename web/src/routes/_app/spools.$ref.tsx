import { createFileRoute } from "@tanstack/react-router";
import { Spools } from "../../features/spools";

export const Route = createFileRoute("/_app/spools/$ref")({ component: () => <Spools spool={Route.useParams().ref} /> });
