# The exact engine (prototype)

`harness/engine` reads a template's recipe and makes exact solids: true curves, STEP, 3MF and STL. It is Rust only: no Python, no C++.
Nothing in the app uses it yet. Axiom decides that first.

```bash
cd harness/engine
cargo test --release
cargo run --release -- make ../studio3d/templates/shipped/wall-hook/template.json --out /tmp/hook
cargo run --release -- make examples/keepsake-box.json --set '{"text": "Tea", "soft": 8}' --out /tmp/box
```

The answer is one line of JSON: each part's size, volume and whether it is sound, and where the files are.

- **Format.** The one in `harness/studio3d/templates/GUIDE.md`, unchanged, plus three shapes: `round` (`from`, `by`, `edges`), `bevel` (the same) and
  `hollow` (`from`, `wall`, `open`: top, bottom or none). `edges` is all, top, bottom or upright. A recipe is data and is never run.
- **Kernel.** [springrep](https://crates.io/crates/springrep) 2.6.1, MIT or Apache-2.0, pinned. It is young (first release 2026-11-18), so all
  calls to it stay in this folder and no template mentions it. OpenCASCADE is the second opinion, outside the build.
- **STEP is for other CAD programs.** Bambu Studio 02.09.02.62 refuses STEP on its command line (error -6); its window opens it and turns it into
  triangles. Slicing keeps using 3MF or STL.

Not done: `hull` works for upright boxes and cylinders between one or two heights, and is a little leaner than today's at two heights. Of the named
outlines only circle, square, rounded, star, hexagon, octagon and shield are drawn. Lettering uses simple kerning, so some words come out about
1% wider or narrower than today. Threads have no lead-in. The 20 second limit is checked between shapes, not inside one.
