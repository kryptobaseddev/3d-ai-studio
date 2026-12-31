import { createFileRoute } from "@tanstack/react-router";
import { SettingsStart } from "../../features/settings/Frame";

export const Route = createFileRoute("/_app/settings/")({ component: SettingsStart });
