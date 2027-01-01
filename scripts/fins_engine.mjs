// Rebuild harness/studio3d/easy/vendor/support-fins.mjs from a checkout of github.com/gittrahan/support-fins (MIT).
//
// Usage: node scripts/fins_engine.mjs CHECKOUT      npx fetches esbuild. Update THIRD-PARTY.md beside it with the commit printed.
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const src = resolve(process.argv[2]), out = fileURLToPath(new URL('../harness/studio3d/easy/vendor', import.meta.url))
const commit = process.argv[3] ?? execFileSync('git', ['-C', src, 'rev-parse', '--short=12', 'HEAD'], { encoding: 'utf8' }).trim()
const from = (p) => JSON.stringify(join(src, p))
mkdirSync(out, { recursive: true })
const tmp = mkdtempSync(join(src, 'plugins', 'cli', 'ours-')) // inside, so its imports resolve
try {
  writeFileSync(join(tmp, 'entry.js'), `import { setManifoldWasm } from ${from('web/cut.js')};
import { setTurningWasm } from ${from('plugins/cli/project-turning-geometry.js')};
import wasm from ${from('web/vendor/manifold-3d-3.5.4/manifold.wasm')};
setManifoldWasm(wasm);
setTurningWasm(wasm);
if (process.argv[2] === "draw") {                       // ours: one fin for each line a person drew, as JSON on stdin and stdout
  const { drawWall } = await import(${from('plugins/shared/engine/draw_entry.js')});
  const { readFileSync } = await import("node:fs");
  const { part, lines, options } = JSON.parse(readFileSync(0, "utf8"));
  const buf = readFileSync(part), n = buf.readUInt32LE(80), at = new Float64Array(n * 9);
  for (let i = 0; i < n; i++) for (let k = 0; k < 9; k++) at[i * 9 + k] = buf.readFloatLE(84 + i * 50 + 12 + k * 4);
  process.stdout.write(JSON.stringify(lines.map(([a, b]) => {
    try {
      const r = drawWall(at, a, b, options);
      return r.ok ? { triangles: Array.from(r.triangles, (v, i) => +(v - [r.offset.x, r.offset.y, r.offset.z][i % 3]).toFixed(4)), ...r.stats } : { reason: r.reason };
    } catch (e) { return { reason: String(e.message) }; }
  })));
} else await import(${from('plugins/cli/support-fins.js')});
`)
  execFileSync('npx', ['--yes', 'esbuild@0.28', join(tmp, 'entry.js'), '--bundle', '--format=esm', '--platform=node', '--loader:.wasm=binary', '--target=es2022', '--minify-whitespace',
    `--define:SUPPORT_FINS_VERSION="${commit}"`, `--outfile=${join(out, 'support-fins.mjs')}`, '--log-level=warning'], { stdio: 'inherit' })
} finally { rmSync(tmp, { recursive: true, force: true }) }
console.log(commit)
