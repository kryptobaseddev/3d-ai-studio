import { createFileRoute } from "@tanstack/react-router";
import { z } from "zod";
import { Guide } from "../../features/know";

export const Route = createFileRoute("/_app/guide")({ validateSearch: z.object({ tab: z.enum(["filament", "together", "settings", "problems", "printers"]).optional() }).catch({}), component: Shown });

function Shown() {
  const navigate = Route.useNavigate();
  return <Guide tab={Route.useSearch().tab} onTab={(tab) => void navigate({ search: { tab }, replace: true })} />;
}
