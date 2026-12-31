import { createFileRoute } from "@tanstack/react-router";
import { SettingsFrame } from "../../features/settings/Frame";

export const Route = createFileRoute("/_app/settings")({ component: SettingsFrame });
