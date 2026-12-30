import { createFileRoute } from "@tanstack/react-router";
import { notify } from "../../server/notify.server";

export const Route = createFileRoute("/api/notify")({ server: { handlers: { GET: notify, POST: notify } } });
