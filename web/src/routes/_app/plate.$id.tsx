import { createFileRoute } from "@tanstack/react-router";
import { PlatePage } from "../../features/plate";

export const Route = createFileRoute("/_app/plate/$id")({ component: () => <PlatePage id={Route.useParams().id} /> });
