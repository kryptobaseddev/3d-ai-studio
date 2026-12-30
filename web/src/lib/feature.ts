import type { Icon } from "@phosphor-icons/react";
import type { ComponentType } from "react";

/** One area of the app. Put it in src/features/<id>/index.tsx as the default export; it is found by itself. */
export interface Feature {
  id: string;
  title: string;
  /** Address of the screen. Everything below it (/spools/12) comes here too. */
  path: string;
  /** Other addresses this feature answers, such as "/s" for a scanned label. */
  also?: string[];
  icon: Icon;
  /** Place in the main navigation, left to right. Leave out to keep it off the bar. */
  order?: number;
  Screen: ComponentType;
  /** Shown on the Settings screen. */
  Settings?: ComponentType;
}

const found = import.meta.glob<{ default: Feature }>("../features/*/index.tsx", { eager: true });
export const features = Object.values(found).map((m) => m.default);
export const mainNav = features.filter((f) => f.order !== undefined).sort((a, b) => a.order! - b.order!);
const under = (path: string, base: string) => path === base || (base !== "/" && path.startsWith(base + "/"));
export const featureFor = (path: string) => features.find((f) => [f.path, ...(f.also ?? [])].some((b) => under(path, b)));
