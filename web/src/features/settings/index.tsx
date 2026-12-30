import { GearSix } from "@phosphor-icons/react";
import type { Feature } from "../../lib/feature";
import { Empty, Page } from "../../ui";

export default { id: "settings", title: "Settings", path: "/settings", icon: GearSix,  Screen: () => <Page title="Settings"><Empty icon={<GearSix />} title="Coming together" /></Page> } satisfies Feature;
