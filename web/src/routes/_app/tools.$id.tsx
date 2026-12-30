import { createFileRoute } from "@tanstack/react-router";
import { Tools } from "../../features/tools";

export const Route = createFileRoute("/_app/tools/$id")({ component: () => <Tools id={Route.useParams().id} /> });
