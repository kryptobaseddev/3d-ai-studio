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
      { name: "theme-color", media: "(prefers-color-scheme: light)", content: "#f7f6f3" },
      { name: "theme-color", media: "(prefers-color-scheme: dark)", content: "#121315" },
      { name: "apple-mobile-web-app-title", content: brand.name },
      { name: "mobile-web-app-capable", content: "yes" },
      { name: "apple-mobile-web-app-capable", content: "yes" },
    ],
    links: [
      { rel: "stylesheet", href: outfit }, { rel: "stylesheet", href: styles },
      { rel: "icon", href: "/favicon.ico", sizes: "16x16 32x32 48x48" },
      { rel: "icon", href: "/favicon-32.png", type: "image/png", sizes: "32x32" },
      { rel: "icon", href: "/favicon-16.png", type: "image/png", sizes: "16x16" },
      { rel: "apple-touch-icon", href: "/icon-180.png" }, { rel: "manifest", href: "/app.webmanifest" },
    ],
  }),
  component: () => (
    <html lang="en">
      <head><HeadContent /></head>
      <body><div id="root"><Outlet /></div><Scripts /></body>
    </html>
  ),
});
