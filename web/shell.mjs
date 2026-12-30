// The last step of a build: writes down the page that opens when the server can't be reached, and the list of files the installed app keeps.
// Run by build.mjs with the folder of the finished build.
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const out = resolve(process.argv[2]), config = mkdtempSync(join(tmpdir(), "shell-"));
Object.assign(process.env, { NODE_ENV: "production", TSS_PRERENDERING: "true", APP_CONFIG: config, ENGINE_URL: "http://127.0.0.1:9", ENGINE_SECRET: "none" });
const { default: app } = await import(pathToFileURL(join(out, "server/server.js")));
const r = await app.fetch(new Request("http://localhost/", { headers: { host: "localhost", "X-TSS_SHELL": "true" } }));
const shell = await r.text(), csp = r.headers.get("content-security-policy");
rmSync(config, { recursive: true, force: true });
if (r.status !== 200 || !csp || !shell.includes("/assets/")) throw new Error(`the page for opening without the server was not made: ${r.status} ${shell.slice(0, 300)}`);

const client = join(out, "client");
const files = [...readdirSync(join(client, "assets")).map((f) => `/assets/${f}`), "/icon.svg", "/icon-192.png", "/favicon.ico", "/favicon-32.png", "/app.webmanifest"];
const sw = join(client, "sw.js");
writeFileSync(sw, `const BUILD = ${JSON.stringify(process.env.BUILD_ID)}, SHELL = ${JSON.stringify({ html: shell, csp })}, FILES = ${JSON.stringify(files)};\n${readFileSync(sw, "utf8")}`);
process.exit(0);                       // the server just loaded may hold a database open
