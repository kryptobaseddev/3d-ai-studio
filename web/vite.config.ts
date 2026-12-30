import { cpSync, existsSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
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
    shortcuts: [{ name: "Printing", url: "/printing" }, { name: "Find a model", url: "/find" }, { name: "Printers", url: "/printers" }],
  });
  return {
    name: "manifest",
    applyToEnvironment: (e) => e.name === "client",
    generateBundle() { this.emitFile({ type: "asset", fileName: "app.webmanifest", source: text }); },
    configureServer(s) { s.middlewares.use("/app.webmanifest", (_q, r) => r.end(text)); },
  };
}

/** Pages left open during an update still ask for the files they were built with, so those stay for two weeks. */
function keepOldFiles(): Plugin {
  const at = (p: string) => new URL(p, import.meta.url).pathname, live = at("./dist/client/assets/"), kept = at("./node_modules/.old-assets/");
  return {
    name: "keep-old-files", apply: "build",
    applyToEnvironment: (e) => e.name === "client",
    buildStart() { rmSync(kept, { recursive: true, force: true }); if (existsSync(live)) cpSync(live, kept, { recursive: true, preserveTimestamps: true }); },
    closeBundle() {
      if (!existsSync(kept) || !existsSync(live)) return;
      for (const f of readdirSync(kept)) if (!existsSync(live + f) && Date.now() - statSync(kept + f).mtimeMs < 14 * 864e5) cpSync(kept + f, live + f, { preserveTimestamps: true });
      rmSync(kept, { recursive: true, force: true });
    },
  };
}

export default defineConfig({
  plugins: [tanstackStart(), react(), manifest(), keepOldFiles()],
  define: { __BRAND__: JSON.stringify(brand), __BUILD__: JSON.stringify(Date.now().toString(36)) },
  // everything the server needs goes into dist, so the finished app runs without node_modules
  environments: { ssr: { resolve: { noExternal: true } } },
  server: { port: 5173 },
  build: { chunkSizeWarningLimit: 1100 },
});
