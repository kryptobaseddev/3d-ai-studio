import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Home } from "../../features/home";

export const Route = createFileRoute("/_app/")({
  validateSearch: z.object({ say: z.string().optional() }),
  component: () => <Home start={Route.useSearch().say} />,
});
