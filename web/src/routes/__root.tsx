import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, HeadContent, Outlet, Scripts } from "@tanstack/react-router";
import outfit from "@fontsource-variable/outfit/index.css?url";
import { brand } from "../lib/api";
import styles from "../styles.css?url";

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover, interactive-widget=resizes-content" },
      { title: brand.name },
      { name: "description", content: brand.tagline },
      { name: "theme-color", media: "(prefers-color-scheme: light)", content: "#f3f4f6" },
      { name: "theme-color", media: "(prefers-color-scheme: dark)", content: "#121417" },
      { name: "apple-mobile-web-app-title", content: brand.name },
      { name: "mobile-web-app-capable", content: "yes" },
      { name: "apple-mobile-web-app-capable", content: "yes" },
    ],
    links: [
      { rel: "stylesheet", href: outfit }, { rel: "stylesheet", href: styles },
      { rel: "icon", href: "/icon.svg", type: "image/svg+xml" }, { rel: "apple-touch-icon", href: "/icon-180.png" }, { rel: "manifest", href: "/app.webmanifest" },
    ],
  }),
  component: () => (
    <html lang="en">
      <head><HeadContent /></head>
      <body><div id="root"><Outlet /></div><Scripts /></body>
    </html>
  ),
});
