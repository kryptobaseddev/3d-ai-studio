import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Report } from "../../features/report";

export const Route = createFileRoute("/_app/report")({ validateSearch: z.object({ prepared: z.string().optional() }).catch({}), component: () => <Report prepared={Route.useSearch().prepared} /> });
