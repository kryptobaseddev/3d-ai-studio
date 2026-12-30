import { readFileSync } from "node:fs";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

// The app's name lives in one file, shared with the server.
const brand = JSON.parse(readFileSync(new URL("../harness/studio3d/app/brand.json", import.meta.url), "utf8")) as { name: string; tagline: string };

function branding(): Plugin {
  const manifest = JSON.stringify({
    name: brand.name, short_name: brand.name, description: brand.tagline, start_url: "/", display: "standalone",
    background_color: "#121417", theme_color: "#121417",
    icons: [{ src: "/icon.svg", sizes: "any", type: "image/svg+xml", purpose: "any" }],
  });
  return {
    name: "branding",
    transformIndexHtml: (html) => html.replace("%APP_NAME%", brand.name).replace("%APP_TAGLINE%", brand.tagline),
    generateBundle() { this.emitFile({ type: "asset", fileName: "app.webmanifest", source: manifest }); },
    configureServer(s) { s.middlewares.use("/app.webmanifest", (_q, r) => r.end(manifest)); },
  };
}

const target = process.env.APP_SERVER ?? "http://127.0.0.1:8765";
export default defineConfig({
  plugins: [react(), branding()],
  define: { __BRAND__: JSON.stringify(brand) },
  server: { port: 5173, proxy: { "/api": target, "/files": target } },
  build: { chunkSizeWarningLimit: 1100 },
});
