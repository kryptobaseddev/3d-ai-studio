import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Add } from "../../features/add";

export const Route = createFileRoute("/_app/add")({ validateSearch: z.object({ from: z.string().optional() }).catch({}), component: () => { const { from } = Route.useSearch(); return <Add key={from} from={from} />; } });
