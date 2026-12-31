import { createFileRoute } from "@tanstack/react-router";
import { connected } from "../../server/connected.server";

export const Route = createFileRoute("/api/connected")({ server: { handlers: { GET: connected, POST: connected } } });
