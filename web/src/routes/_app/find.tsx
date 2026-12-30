import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Find } from "../../features/find";

export const Route = createFileRoute("/_app/find")({
  validateSearch: z.object({ q: z.string().optional() }),
  component: () => <Find q={Route.useSearch().q} />,
});
