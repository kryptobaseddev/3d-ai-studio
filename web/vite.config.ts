import { readFileSync } from "node:fs";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

// The app's name lives in one file, shared with the server.
const brand = JSON.parse(readFileSync(new URL("../harness/studio3d/app/brand.json", import.meta.url), "utf8")) as { name: string; tagline: string };

/** What a phone or computer needs to install the app. */
function manifest(): Plugin {
  const icon = (src: string, sizes: string, purpose = "any") => ({ src, sizes, type: src.endsWith("svg") ? "image/svg+xml" : "image/png", purpose });
  const text = JSON.stringify({
    id: "/", name: brand.name, short_name: brand.name, description: brand.tagline, start_url: "/", scope: "/", display: "standalone",
    background_color: "#121417", theme_color: "#121417",
    icons: [icon("/icon-192.png", "192x192"), icon("/icon-512.png", "512x512"), icon("/icon-maskable.png", "512x512", "maskable"), icon("/icon.svg", "any")],
    shortcuts: [{ name: "Find a model", url: "/find" }, { name: "Printers", url: "/printers" }],
  });
  return {
    name: "manifest",
    applyToEnvironment: (e) => e.name === "client",
    generateBundle() { this.emitFile({ type: "asset", fileName: "app.webmanifest", source: text }); },
    configureServer(s) { s.middlewares.use("/app.webmanifest", (_q, r) => r.end(text)); },
  };
}

const target = process.env.APP_SERVER ?? "http://127.0.0.1:8765";
export default defineConfig({
  // `spa` builds plain files. The Python server sends them, so nothing here needs Node once built.
  plugins: [tanstackStart({ spa: { enabled: true, prerender: { outputPath: "/index.html" } } }), react(), manifest()],
  define: { __BRAND__: JSON.stringify(brand) },
  server: { port: 5173, proxy: { "/api": target, "/files": target } },
  build: { chunkSizeWarningLimit: 1100 },
});
