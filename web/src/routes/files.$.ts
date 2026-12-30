import { createFileRoute } from "@tanstack/react-router";
import { proxy } from "../server/proxy.server";

export const Route = createFileRoute("/files/$")({ server: { handlers: { GET: proxy } } });
