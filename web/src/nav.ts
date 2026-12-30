import { Cube, Disc, House, MagnifyingGlass, Printer, Shapes, type Icon } from "@phosphor-icons/react";
import type { LinkProps } from "@tanstack/react-router";

/** The main bar. A phone fits six short names; `wide` keeps an item for wider screens. */
export const nav: { to: LinkProps["to"]; title: string; icon: Icon; wide?: boolean; also?: string[] }[] = [
  { to: "/", title: "Home", icon: House, also: ["/chat"] },
  { to: "/find", title: "Find", icon: MagnifyingGlass },
  { to: "/tools", title: "Templates", icon: Shapes },
  { to: "/prints", title: "My prints", icon: Cube, also: ["/print", "/plate"] },
  { to: "/printers", title: "Printers", icon: Printer },
  { to: "/spools", title: "Filament", icon: Disc, also: ["/s"] },
];
