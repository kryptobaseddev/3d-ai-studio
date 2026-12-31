import { createFileRoute } from "@tanstack/react-router";
import { SettingsSection } from "../../features/settings";

export const Route = createFileRoute("/_app/settings/$section")({ component: () => <SettingsSection section={Route.useParams().section} /> });
