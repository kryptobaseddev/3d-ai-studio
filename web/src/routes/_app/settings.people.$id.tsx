import { createFileRoute } from "@tanstack/react-router";
import { ready } from "../../features/settings/access";
import { Person } from "../../features/settings/Person";

export const Route = createFileRoute("/_app/settings/people/$id")({ beforeLoad: ready, component: () => { const { id } = Route.useParams(); return <Person key={id} id={id} />; } });
