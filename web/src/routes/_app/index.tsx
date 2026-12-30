import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Home } from "../../features/home";
import { useReturn } from "../../lib/place";

export const Route = createFileRoute("/_app/")({
  validateSearch: z.object({ say: z.string().optional() }),
  component: () => { const { me } = Route.useRouteContext(), { say } = Route.useSearch(); return useReturn(me.id) ? null : <Home start={say} />; },
});
