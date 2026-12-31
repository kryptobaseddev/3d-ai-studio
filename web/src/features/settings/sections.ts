import { Bell, Desktop, HardDrives, Lifebuoy, PlugsConnected, Sparkle, User, UsersThree, type Icon } from "@phosphor-icons/react";

/** The sections of Settings, in the order they are shown. Each has its own address, /settings/<id>. */
export const SECTIONS = [
  { id: "account", title: "Account", holds: "Password, two-step", icon: User },
  { id: "notifications", title: "Notifications", holds: "What you hear, and when", icon: Bell },
  { id: "devices", title: "Devices", holds: "Add a phone, install", icon: Desktop },
  { id: "ai", title: "AI and tools", holds: "Claude, Meshy, memory", icon: Sparkle },
  { id: "connections", title: "Connections", holds: "Agents (MCP), sign-ins", icon: PlugsConnected },
  { id: "people", title: "People", holds: "Who can do what", icon: UsersThree, admin: true },
  { id: "system", title: "System", holds: "Updates, backups", icon: HardDrives },
  { id: "help", title: "Help", holds: "Activity, what's new", icon: Lifebuoy },
] as const satisfies readonly { id: string; title: string; holds: string; icon: Icon; admin?: true }[];
export type Section = (typeof SECTIONS)[number]["id"];

/** Pages one step below a section. */
const UNDER: Record<string, Section> = { activity: "help", "whats-new": "help" };
export const sectionOf = (path: string) => { const at = path.split("/")[2] ?? ""; return SECTIONS.find((s) => s.id === (UNDER[at] ?? at)); };
