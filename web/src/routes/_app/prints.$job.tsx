import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { OneJob } from "../../features/prints/OneJob";

export const Route = createFileRoute("/_app/prints/$job")({
  validateSearch: z.object({ slot: z.string().optional() }),
  component: () => <OneJob id={Route.useParams().job} slot={Route.useSearch().slot} />,
});
