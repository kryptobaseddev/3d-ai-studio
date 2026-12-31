import { createFileRoute, redirect } from "@tanstack/react-router";
import { ActivitySearch } from "../../features/settings/Activity";

/** Where this page was before. */
export const Route = createFileRoute("/_app/log")({ validateSearch: ActivitySearch, beforeLoad: ({ search }) => { throw redirect({ to: "/settings/activity", search, replace: true }); } });
