import { readFileSync } from "node:fs";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

// The app's name lives in one file, shared with the server.
const brand = JSON.parse(readFileSync(new URL("../harness/studio3d/app/brand.json", import.meta.url), "utf8")) as { name: string; tagline: string; repo: string };

/** What a phone or computer needs to install the app. */
function manifest(): Plugin {
  const icon = (src: string, sizes: string, purpose = "any") => ({ src, sizes, type: src.endsWith("svg") ? "image/svg+xml" : "image/png", purpose });
  const text = JSON.stringify({
    id: "/", name: brand.name, short_name: brand.name, description: brand.tagline, start_url: "/", scope: "/", display: "standalone",
    background_color: "#121315", theme_color: "#121315",
    icons: [icon("/icon-192.png", "192x192"), icon("/icon-512.png", "512x512"), icon("/icon-maskable.png", "512x512", "maskable"), icon("/icon-mono.png", "512x512", "monochrome"), icon("/icon.svg", "any")],
    shortcuts: [{ name: "Printing", url: "/printing" }, { name: "Find a model", url: "/find" }, { name: "Printers", url: "/printers" }],
  });
  return {
    name: "manifest",
    applyToEnvironment: (e) => e.name === "client",
    generateBundle() { this.emitFile({ type: "asset", fileName: "app.webmanifest", source: text }); },
    configureServer(s) { s.middlewares.use("/app.webmanifest", (_q, r) => r.end(text)); },
  };
}

export default defineConfig({
  plugins: [tanstackStart(), react(), manifest()],
  define: { __BRAND__: JSON.stringify(brand), __BUILD__: JSON.stringify(process.env.BUILD_ID ?? "dev") },
  // everything the server needs goes into dist, so the finished app runs without node_modules
  environments: { ssr: { resolve: { noExternal: true } } },
  server: { port: 5173 },
  build: { outDir: process.env.OUT_DIR ?? "dist", chunkSizeWarningLimit: 1100 },
});
