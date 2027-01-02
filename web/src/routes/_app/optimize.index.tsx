import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Optimize } from "../../features/optimize";

export const Route = createFileRoute("/_app/optimize/")({
  validateSearch: z.object({ printer: z.string().optional(), what: z.enum(["printer", "filament"]).optional(), slot: z.string().optional(), only: z.string().optional() }).catch({}),
  component: () => <Optimize ask={Route.useSearch()} />,
});
