// A pack of knowledge as docs/knowledge/pack.json would be, from the files on stdin: node pack.ts 2027.1.1 [format]
import { readFileSync } from "node:fs";
import { bundleDigest } from "../../web/node_modules/@cleocode/akb-core/dist/index.js";
import { type Files, toBundle } from "../../web/src/server/knowledge/pack.ts";

const b = toBundle(JSON.parse(readFileSync(0, "utf8")) as Files, process.argv[2]!, "Made for a test.");
process.stdout.write(JSON.stringify({ ...b, digest: bundleDigest(b), bambuly: { format: Number(process.argv[3] ?? 2) } }));
