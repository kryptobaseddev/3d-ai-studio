import { createFileRoute } from "@tanstack/react-router";
import { OneModel } from "../../features/library/OneModel";

export const Route = createFileRoute("/_app/library/$id")({ component: () => <OneModel id={Route.useParams().id} /> });
