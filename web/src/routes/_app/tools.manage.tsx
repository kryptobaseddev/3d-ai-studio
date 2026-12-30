import { createFileRoute } from "@tanstack/react-router";
import { Manage } from "../../features/tools/Manage";

export const Route = createFileRoute("/_app/tools/manage")({ component: Manage });
