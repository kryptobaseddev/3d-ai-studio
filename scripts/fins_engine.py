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
await import({os.path.join(src, "plugins/cli/support-fins.js")!r});
""")
    subprocess.run(["npx", "--yes", "esbuild@0.28", entry, "--bundle", "--format=esm", "--platform=node", "--loader:.wasm=binary",
                    "--target=es2022", "--minify-whitespace", f"--define:SUPPORT_FINS_VERSION=\"{commit}\"",
                    f"--outfile={os.path.join(out, 'support-fins.mjs')}", "--log-level=warning"], check=True)
print(commit)
