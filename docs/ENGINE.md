# The exact engine

`harness/engine` reads a template's recipe and makes exact solids: true curves, STEP, 3MF and STL. It is Rust only, without any C++.
Axiom chose it on 2026-12-30, with the recipe format in `harness/studio3d/templates/GUIDE.md` as the source of every Custom model.

- **In the app.** `rust/designs` asks it first. What it can't make goes to the older triangle engine, `rust/tools/src/older.rs`. The log says why.
- **STEP.** A design made here also gets `model.step`, with every part in its place on the plate. It is for other CAD programs: Bambu Studio
  02.09.02.62 refuses STEP on its command line (error -6). Slicing keeps using 3MF or STL.
- **Kernel.** [springrep](https://crates.io/crates/springrep) 2.6.1, MIT or Apache-2.0, pinned. It is young (first release 2026-11-18), so all calls to
  it stay in this folder and no template mentions it. Move the version only when `cargo test` here and `tests/models.test.mjs` still pass.
- **Speed.** Most templates take under 0.1 s. A shape that took a while is remembered, so moving one slider rebuilds only what it changes.
- **Limit.** 20 seconds, also in the middle of one shape, and 400,000 triangles.

```bash
cd harness/engine
cargo test --release
cargo run --release -- make examples/keepsake-box.json --set '{"text": "Tea", "soft": 8}' --out /tmp/box
```

Goes to the older engine: `hull` round anything but upright boxes and cylinders, or at more than two heights. Made of fine steps instead of a true round,
as before: the top edge of outlines with inner corners or many curves (heart, cloud, bear, paw). Lettering whose outlines cross themselves is drawn with
short straight lines. The flower is about 1% smaller than the older one. Threads have no lead-in.
