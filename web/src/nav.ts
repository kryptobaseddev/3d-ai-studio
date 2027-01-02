import { Books, Cube, Disc, House, MagnifyingGlass, Printer, type Icon } from "@phosphor-icons/react";
import type { LinkProps } from "@tanstack/react-router";

/** The main bar. A phone fits six short names; `wide` keeps an item for wider screens. */
export const nav: { to: LinkProps["to"]; title: string; icon: Icon; wide?: boolean; also?: string[] }[] = [
  { to: "/", title: "Home", icon: House, also: ["/chat", "/chats"] },
  { to: "/find", title: "Find", icon: MagnifyingGlass },
  { to: "/library", title: "Library", icon: Books, also: ["/tools"] },
  { to: "/prints", title: "My prints", icon: Cube, also: ["/print", "/plate"] },
  { to: "/printers", title: "Printers", icon: Printer },
  { to: "/spools", title: "Filament", icon: Disc, also: ["/s"] },
];
