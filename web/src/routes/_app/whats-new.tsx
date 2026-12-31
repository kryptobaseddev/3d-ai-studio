import { createFileRoute, redirect } from "@tanstack/react-router";

/** Where this page was before. */
export const Route = createFileRoute("/_app/whats-new")({ beforeLoad: () => { throw redirect({ to: "/settings/whats-new", replace: true }); } });
