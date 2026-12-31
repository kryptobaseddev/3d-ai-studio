import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Spools } from "../../features/spools";

export const Route = createFileRoute("/_app/spools/")({ validateSearch: z.object({ add: z.literal(true).optional(), of: z.number().int().optional() }).catch({}), component: () => <Spools {...Route.useSearch()} /> });
