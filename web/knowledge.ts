/** Makes docs/knowledge/pack.json from the files beside it: node web/knowledge.ts. With --check it only says whether that was done.
 * AKB checks every entry on the way in. docs/KNOW.md */
import { readFileSync, writeFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { Akb, sqlite } from "@cleocode/akb-core";
import { type Files, FORMAT, install, NAMES, schema, shared, toBundle, toFiles } from "./src/server/knowledge/pack.ts";

const at = (n: string) => new URL(`../docs/knowledge/${n}.json`, import.meta.url);
const read = (n: string) => JSON.parse(readFileSync(at(n), "utf8")) as unknown;
const files = Object.fromEntries(NAMES.map((n) => [n, read(n)])) as unknown as Files;
const [{ version, say }] = (read("about") as { news: { version: string; say: string }[] }).news as [{ version: string; say: string }];
if (!/^\d{4}\.\d{1,2}\.\d{1,2}(\.\d{1,3})?$/.test(version)) throw new Error("a version is a date, such as 2026.12.31, or 2026.12.31.2 for the second that day");

const low = (v: unknown): v is [number, number] => Array.isArray(v) && Number(v[0]) > Number(v[1]);
for (const l of files.lines) if (low(l.bed_c) || (l.nozzle as { c: unknown; speed: unknown }[]).some((n) => low(n.c) || low(n.speed))) throw new Error(`${String(l.brand)} ${String(l.line)}: the lower number comes first`);
for (const x of [...files.rules, ...files.guide, ...files.pairs, ...files.materials.materials, ...files.problems, ...files.care, ...files.printers, ...files.parts]) for (const s of (x.sources ?? []) as string[]) if (!files.sources[s]) throw new Error(`there is no source ${s}`);

const kb = await Akb.open(sqlite(":memory:"), { schema });
const { digest: _, ...bare } = toBundle(files, version, say);
const { bundleDigest } = await import("@cleocode/akb-core");
await install(kb, { ...bare, digest: bundleDigest(bare) });
const back = toFiles(await shared(kb, version));
for (const n of NAMES) if (!isDeepStrictEqual(back[n], files[n])) { throw new Error(`${n}.json doesn't come back out as it went in`); }
await kb.close();

const pack = `${JSON.stringify({ ...bare, digest: bundleDigest(bare), bambuly: { format: FORMAT } }).replaceAll('{"key":', '\n{"key":')}\n`;
let was = "";
try { was = readFileSync(at("pack"), "utf8"); } catch { /* the first one */ }
if (process.argv.includes("--check")) { if (was !== pack) { console.error("docs/knowledge/pack.json is old: run node web/knowledge.ts"); process.exit(1); } }
else {
  const before = was ? (JSON.parse(was) as { package: { version: string } }).package.version : "";
  if (was && was !== pack && before === version) console.error(`Version ${version} is already in pack.json. If it was published, add a newer one to about.json, or servers won't take it.`);
  writeFileSync(at("pack"), pack);
}
console.log(JSON.stringify({ version, entries: bare.entries.length, bytes: pack.length }));
