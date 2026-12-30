import { createFileRoute } from "@tanstack/react-router";
import { Spools } from "../../features/spools";

/** The short address on spool labels and NFC tags. */
export const Route = createFileRoute("/_app/s/$ref")({ component: () => <Spools spool={Route.useParams().ref} /> });
