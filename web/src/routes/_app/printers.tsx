import { createFileRoute } from "@tanstack/react-router";
import { Printers } from "../../features/printers";

export const Route = createFileRoute("/_app/printers")({ component: Printers });
