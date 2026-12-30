import { createFileRoute } from "@tanstack/react-router";
import { Printing } from "../../features/printers/Printing";

export const Route = createFileRoute("/_app/printing")({ component: Printing });
