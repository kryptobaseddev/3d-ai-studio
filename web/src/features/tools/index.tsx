import { Wrench } from "@phosphor-icons/react";
import type { Feature } from "../../lib/feature";
import { Empty, Page } from "../../ui";

export default { id: "tools", title: "Tools", path: "/tools", icon: Wrench, order: 2, Screen: () => <Page title="Tools"><Empty icon={<Wrench />} title="Coming together" /></Page> } satisfies Feature;
