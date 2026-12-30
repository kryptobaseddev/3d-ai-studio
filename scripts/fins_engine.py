"""Rebuild harness/studio3d/easy/vendor/support-fins.mjs from a checkout of github.com/gittrahan/support-fins (MIT).

Usage: fins_engine.py <checkout>      Needs Node (npx fetches esbuild). Update THIRD-PARTY.md beside it with the commit printed.
"""
import os
import subprocess
import sys
import tempfile

src = os.path.abspath(sys.argv[1])
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "harness", "studio3d", "easy", "vendor")
commit = subprocess.run(["git", "-C", src, "rev-parse", "--short=12", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()
os.makedirs(out, exist_ok=True)
with tempfile.TemporaryDirectory(dir=os.path.join(src, "plugins", "cli")) as tmp:       # inside, so its imports resolve
    entry = os.path.join(tmp, "entry.js")
    with open(entry, "w") as f:
        f.write(f"""import {{ setManifoldWasm }} from {os.path.join(src, "web/cut.js")!r};
import {{ setTurningWasm }} from {os.path.join(src, "plugins/cli/project-turning-geometry.js")!r};
import wasm from {os.path.join(src, "web/vendor/manifold-3d-3.5.4/manifold.wasm")!r};
setManifoldWasm(wasm);
setTurningWasm(wasm);
if (process.argv[2] === "draw") {{                       // ours: one fin for each line a person drew, as JSON on stdin and stdout
  const {{ drawWall }} = await import({os.path.join(src, "plugins/shared/engine/draw_entry.js")!r});
  const {{ readFileSync }} = await import("node:fs");
  const {{ part, lines, options }} = JSON.parse(readFileSync(0, "utf8"));
  const buf = readFileSync(part), n = buf.readUInt32LE(80), at = new Float64Array(n * 9);
  for (let i = 0; i < n; i++) for (let k = 0; k < 9; k++) at[i * 9 + k] = buf.readFloatLE(84 + i * 50 + 12 + k * 4);
  process.stdout.write(JSON.stringify(lines.map(([a, b]) => {{
    try {{
      const r = drawWall(at, a, b, options);
      return r.ok ? {{ triangles: Array.from(r.triangles, (v, i) => +(v - [r.offset.x, r.offset.y, r.offset.z][i % 3]).toFixed(4)), ...r.stats }} : {{ reason: r.reason }};
    }} catch (e) {{ return {{ reason: String(e.message) }}; }}
  }})));
}} else await import({os.path.join(src, "plugins/cli/support-fins.js")!r});
""")
    subprocess.run(["npx", "--yes", "esbuild@0.28", entry, "--bundle", "--format=esm", "--platform=node", "--loader:.wasm=binary",
                    "--target=es2022", "--minify-whitespace", f"--define:SUPPORT_FINS_VERSION=\"{commit}\"",
                    f"--outfile={os.path.join(out, 'support-fins.mjs')}", "--log-level=warning"], check=True)
print(commit)
