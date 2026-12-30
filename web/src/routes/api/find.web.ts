import { createFileRoute } from "@tanstack/react-router";
import { findPages } from "../../server/find.server";

export const Route = createFileRoute("/api/find/web")({ server: { handlers: { POST: findPages } } });
