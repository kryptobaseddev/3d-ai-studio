import { Printer } from "@phosphor-icons/react";
import type { Feature } from "../../lib/feature";
import { Empty, Page } from "../../ui";

export default { id: "printers", title: "Printers", path: "/printers", icon: Printer, order: 4, Screen: () => <Page title="Printers"><Empty icon={<Printer />} title="Coming together" /></Page> } satisfies Feature;
