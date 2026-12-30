import { Cube } from "@phosphor-icons/react";
import type { Feature } from "../../lib/feature";
import { Empty, Page } from "../../ui";

export default { id: "prints", title: "Prints", path: "/prints", icon: Cube, order: 3, Screen: () => <Page title="Prints"><Empty icon={<Cube />} title="Coming together" /></Page> } satisfies Feature;
