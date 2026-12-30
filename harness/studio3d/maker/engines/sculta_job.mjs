// One Sculta script in, one STL out. Called as: node sculta_job.mjs <sculta folder> <job folder>
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [lib, dir] = process.argv.slice(2);
const job = JSON.parse(readFileSync(join(dir, "job.json"), "utf8"));
const done = (o) => writeFileSync(join(dir, "out.json"), JSON.stringify({ files: [], said: "", ...o }));
try {
  const { loadSculta, getSpec, getSpecTopic } = await import(pathToFileURL(join(lib, "lib", "index.mjs")).href);
  if (job.guide) {
    done({ said: job.guide === "short" ? await getSpec() : await getSpecTopic(job.guide) });
  } else {
    const s = (await loadSculta()).createSession();
    if (job.start) s.insertAsset("current.stl", readFileSync(join(dir, "current.stl")));
    const settings = Object.entries(job.params).map(([k, v]) => `${k} = ${typeof v === "string" ? JSON.stringify(v) : v}`);
    const head = ['units("mm")', ...settings];
    s.eval(head.join("\n"), { strict: false });
    const seen = s.eval(job.script, { strict: true });
    const o = typeof seen === "string" ? JSON.parse(seen) : seen;
    if (o.error || (o.errors ?? []).length) throw new Error(JSON.stringify(o.error ?? o.errors));
    writeFileSync(join(dir, "part0.stl"), s.exportSceneBytes("stl"));
    done({ files: ["part0.stl"], said: (o.warnings ?? []).map((w) => (typeof w === "string" ? w : JSON.stringify(w))).join("\n") });
  }
} catch (e) {
  done({ error: String(e?.message ?? e) });
}
