import { createFileRoute } from "@tanstack/react-router";
import { Prints } from "../../features/prints";

export const Route = createFileRoute("/_app/prints/")({ component: Prints });
