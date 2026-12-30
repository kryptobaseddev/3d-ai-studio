// Builds into dist-next and puts it in place only when everything worked, so a failed build never touches the app that is running.
import { execSync } from "node:child_process";
import { cpSync, existsSync, readdirSync, renameSync, rmSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL(".", import.meta.url)));
const gone = (p) => rmSync(p, { recursive: true, force: true });
const id = Date.now().toString(36);          // the same in the browser and the server, or every page would load twice
const run = (c) => execSync(c, { stdio: "inherit", env: { ...process.env, OUT_DIR: "dist-next", BUILD_ID: id } });
gone("dist-next");
try { run("npx vite build"); run("npx tsc --noEmit"); run("node --disable-warning=ExperimentalWarning shell.mjs dist-next"); } catch { gone("dist-next"); process.exit(1); }

// pages left open during an update still ask for the files they were built with, so those stay for two weeks
for (const [old, next] of ["client", "server"].map((x) => [`dist/${x}/assets/`, `dist-next/${x}/assets/`]))
  if (existsSync(old)) for (const f of readdirSync(old))
    if (!existsSync(next + f) && Date.now() - statSync(old + f).mtimeMs < 14 * 864e5) cpSync(old + f, next + f, { preserveTimestamps: true });

gone("dist-old");
if (existsSync("dist")) renameSync("dist", "dist-old");
renameSync("dist-next", "dist");
gone("dist-old");
