import { MagnifyingGlass } from "@phosphor-icons/react";
import type { Feature } from "../../lib/feature";
import { go, useRoute } from "../../lib/hooks";
import { FindSettings } from "./Connect";
import { Find, type Sort } from "./Find";

function Screen() {
  const { query } = useRoute();
  return <Find q={query.get("q") ?? ""} sort={(query.get("sort") as Sort) ?? "relevant"} search={(q, sort) => go(`/find?${new URLSearchParams({ q, sort })}`)} />;
}

export default { id: "find", title: "Find", path: "/find", icon: MagnifyingGlass, order: 1.5, Screen, Settings: FindSettings } satisfies Feature;
