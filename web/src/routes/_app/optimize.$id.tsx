import { createFileRoute } from "@tanstack/react-router";
import { OneRun } from "../../features/optimize/OneRun";

export const Route = createFileRoute("/_app/optimize/$id")({ component: () => <OneRun id={Route.useParams().id} /> });
