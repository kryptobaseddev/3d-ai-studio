import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Add } from "../../features/add";

export const Route = createFileRoute("/_app/add")({ validateSearch: z.object({ from: z.string().optional(), back: z.string().regex(/^plate:[\w-]+:[\w-]+$/).optional().catch(undefined) }).catch({}), component: () => { const { from, back } = Route.useSearch(); return <Add key={from} from={from} back={back} />; } });
