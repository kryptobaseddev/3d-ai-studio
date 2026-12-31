// Runs the built app: its files from dist/client, everything else from TanStack Start.
import { createReadStream, readFileSync, statSync } from "node:fs";
import { BlockList } from "node:net";
import { extname, join, resolve, sep } from "node:path";
import { Readable } from "node:stream";
import { fileURLToPath } from "node:url";
import { serve } from "srvx";
import app from "./dist/server/server.js";

process.env.STUDIO3D_KNOWLEDGE_PACK ??= fileURLToPath(new URL("../docs/knowledge/pack.json", import.meta.url));      // what the app knows about printing

const root = resolve(fileURLToPath(new URL("./dist/client", import.meta.url)));
const TYPES = { ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".jpg": "image/jpeg", ".ico": "image/x-icon", ".woff2": "font/woff2", ".webmanifest": "application/manifest+json", ".json": "application/json", ".wasm": "application/wasm" };

function file(path) {
  let f;
  try { f = resolve(join(root, decodeURIComponent(path))); } catch { return; }
  if (!f.startsWith(root + sep)) return;
  let s;
  try { s = statSync(f); } catch { return; }
  if (!s.isFile()) return;
  return new Response(Readable.toWeb(createReadStream(f)), { headers: {
    "content-type": TYPES[extname(f)] ?? "application/octet-stream", "content-length": String(s.size), "x-content-type-options": "nosniff",
    "cache-control": path.startsWith("/assets/") ? "public, max-age=31536000, immutable" : "no-cache",
  } });
}

// A reverse proxy in front (Nginx Proxy Manager, Traefik) hides who is calling. Only when the call comes from an address in
// STUDIO3D_PROXIES is its word taken, and then only the last name it wrote down: a caller can invent the ones before it.
const proxies = new BlockList();
for (const x of (process.env.STUDIO3D_PROXIES ?? "").split(",").map((x) => x.trim()).filter(Boolean)) {
  const [ip, bits] = x.split("/"), kind = ip.includes(":") ? "ipv6" : "ipv4";
  proxies.addSubnet(ip, Number(bits ?? (kind === "ipv4" ? 32 : 128)), kind);
}
function caller(request) {
  const from = (request.ip ?? "unknown").replace(/^::ffff:/, "");
  const known = from !== "unknown" && proxies.check(from, from.includes(":") ? "ipv6" : "ipv4");
  return (known && request.headers.get("x-forwarded-for")?.split(",").pop().trim()) || from;
}

/** The same as `report` in src/server/engine.server.ts, for what goes wrong out here. */
const report = (e) => void fetch(`${process.env.ENGINE_URL}/private/log`, { method: "POST", body: JSON.stringify({ code: "server.web_error", fields: { error: e?.name } }), signal: AbortSignal.timeout(5000),
  headers: { "x-engine-secret": process.env.ENGINE_SECRET ?? "", "x-private": "1", "x-home": "nobody" } }).catch(() => {});

const { APP_TLS_CERT: cert, APP_TLS_KEY: key, APP_HOST: hostname = "127.0.0.1", APP_PORT: port = "8765" } = process.env;
const server = serve({
  hostname, port: Number(port), silent: true, gracefulShutdown: false, maxRequestBodySize: 210 * 1024 * 1024,
  ...(cert && key ? { tls: { cert: readFileSync(cert, "utf8"), key: readFileSync(key, "utf8") } } : {}),
  error(e) { console.error(e); report(e); return Response.json({ error: "Something went wrong." }, { status: 500 }); },
  fetch(request) {
    const { pathname } = new URL(request.url);
    const found = request.method === "GET" && file(pathname);
    if (found) return found;
    request.headers.set("x-client-ip", caller(request));       // for slowing down password guesses
    return app.fetch(request);
  },
});
await server.ready();
console.log(JSON.stringify({ ok: true, url: process.env.STUDIO3D_URL || `${cert ? "https" : "http"}://localhost:${port}/` }));
for (const s of ["SIGTERM", "SIGINT"]) process.on(s, () => process.exit(0));
if (process.env.APP_PARENT) process.stdin.on("end", () => process.exit(0)).on("error", () => process.exit(0)).resume();      // the engine is gone, so there is nothing to serve
// a phone that drops its connection mid-answer must never stop the app for everyone else
const left = (e) => e?.code === "ECONNRESET" || e?.name === "AbortError" || e?.code === "ERR_STREAM_PREMATURE_CLOSE";
process.on("unhandledRejection", (e) => { if (!left(e)) { console.error(e); report(e); } });
process.on("uncaughtException", (e) => { if (left(e)) return; console.error(e); process.exit(1); });
