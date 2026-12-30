import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/_app/tools/")({ beforeLoad: () => { throw redirect({ to: "/library", search: { tab: "templates" }, replace: true }); } });
