import { createFileRoute, redirect } from "@tanstack/react-router";

/** Where this page was before. Notifications that were already sent still lead here. */
export const Route = createFileRoute("/_app/notifications")({ beforeLoad: () => { throw redirect({ to: "/settings/notifications", replace: true }); } });
