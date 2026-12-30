import { ChatCircleDots } from "@phosphor-icons/react";
import type { Feature } from "../../lib/feature";
import { Empty, Page } from "../../ui";

export default { id: "make", title: "Make", path: "/", icon: ChatCircleDots, order: 1, Screen: () => <Page title="Make"><Empty icon={<ChatCircleDots />} title="Coming together" /></Page> } satisfies Feature;
