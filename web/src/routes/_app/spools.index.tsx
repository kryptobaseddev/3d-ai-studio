import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Spools } from "../../features/spools";

export const Route = createFileRoute("/_app/spools/")({ validateSearch: z.object({ add: z.literal(true).optional() }).catch({}), component: () => <Spools add={Route.useSearch().add} /> });
