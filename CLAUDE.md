# CLAUDE.md: Bambuly

Guidance for Claude Code working in this repository.

## What this is
Bambuly: a self-hosted app that runs Bambu Lab printers, print jobs, filament and 3D models, for people (web and phone) and agents (MCP).
It grew out of an older Claude Code plugin, 3D Studio, whose modeling, checking and export code it still uses; the package is still called
`studio3d`.

`docs/DECISIONS.md` lists everything that was asked for and decided, with where it stands. Read it before planning work, and change the line a pull request changes.

## Layout
- `harness/studio3d/` — the Python harness (the real engine). Package home; run via
  `PYTHONPATH=harness ./.venv/bin/python -m studio3d.cli …` or `./bin/studio3d …`.
  - `dsl/__init__.py` — the CSG DSL. Primitives: box/cube/rounded_box/cylinder/cone/
    sphere/**ellipsoid**/capsule/torus/prism/**tube**/**slot**/**teardrop**/wedge +
    extrude/revolve/**twist_extrude**/**loft**/text/hull + booleans + transforms +
    **load_mesh** (import existing STL/3MF/GLB to modify). twist_extrude/loft cap with
    a centroid fan (`_centroid_cap`) so lobed profiles stay watertight.
  - `sandbox.py` — runs authored scripts in a program of its own. Rust twin, which is what runs: `rust/script` (RustPython without files or internet; `words.py` has
    the words of the DSL and a small numpy), started by `rust/designs/src/script.rs`. Change both. Tests: `tests/test_script_match.py`.
  - `validate.py` — D1–D4 validator. Wall thickness uses `proximity.thickness(method="ray")` (NOT max_sphere — that's edge-polluted). Overhang excludes bed-contact faces.
  - `render.py` + `_blender_render.py` — multi-view renders for the **visual-critique
    loop** (Blender Workbench headless; matplotlib fallback). `studio3d render <stl>`.
  - `profiles.py` + `data/printers.json` — printer DB (29 machines) + user profiles
    (YAML in XDG config). Active profile drives bed-fit, wall mins, AMS color.
  - `exporters.py` — STL/3MF/GLB/thumbnail/manifest. 3MF is a hand-authored OPC zip (mm units + color) so it carries AMS color; trimesh's 3MF can't.
  - `spec.py` — `ModelSpec` + `PRINTER_PROFILES`
  - `maker/` — the chat: words, photos and sliders to a printable model, with optional Meshy and Blender. Read
    `docs/MAKER.md` first. Paid steps need the person's yes; never give an agent a way to answer. The conversation itself is
    TanStack AI in `web/src/server/ai/`. `maker/engines/` runs Sculta and Blender with no window; the app fetches both.
    `keys`, `meshy`, `asks`, `engines` and the connection in `extras` have a Rust twin (`rust/maker`), `incoming` too (`rust/find/src/attach.rs`), `measure` and most of `shape` too (`rust/shape`): change both.
    The tools (`tools.py`, `shop.py`) and the chat's room run in Rust (`rust/chat`): change both. What the tools are called and take is `maker/chat.json`: run `scripts/print_tables.py` after changing one.
    Tests: `tests/test_maker.py`, `tests/test_maker_match.py`, `tests/test_find_match.py`, `tests/test_shape_match.py`, `tests/test_engines.py`, `tests/test_chat_match.py`, `tests/test_chat.py` (needs the built screens).
  - `tools/` — 96 ready-made design tools (signs, charms, boxes, threads, toys, model changes, shop sums). One `@tool`
    definition feeds the app's form, `studio3d tools` and the MCP `design_*` tools. Read `docs/TOOLS.md`. Tests: `tests/test_tools.py`.
    All of them, with `shapes.py`, `pictures.py` and `onto.py`, have a Rust twin (`rust/tools`), which is what runs: change both. Tests: `tests/test_tools_match.py`.
    The list of tools with their settings is `tools/tools.json`: run `scripts/print_tables.py` after changing one. Finding, reading and
    making designs is Rust too (`rust/designs`, twin of `core.py`): change both. Tests: `tests/test_designs_match.py`.
    `tools/onto.py` puts words and pictures on any finished model; its screen is `/add` (docs/APP.md). Tests: `tests/test_onto.py`.
  - `templates/` — designs kept as data (shipped, saved, brought in). Template files are untrusted: never run anything from one. Format: `templates/GUIDE.md`. Rust twin, which is what runs: `rust/designs`, change both. Tests: `tests/test_templates.py`, `tests/test_designs_match.py`.
  - `../engine/`: the exact Rust engine that builds template recipes and STEP files. Read `docs/ENGINE.md`. Tests: `tests/test_exact.py`.
  - `shelf/` — the Library: whose models and templates are whose, private until shared. `store.py` alone opens `library.db` (Rust twin `rust/shelf`, which is what runs: change both). `__init__.py` and `carry.py` have theirs in `rust/designs`. Read docs/APP.md, "The Library". Tests: `tests/test_shelf.py`.
  - `opened.py`: opens every model file (STL, 3MF, OBJ, PLY, GLB). Rust twin: `rust/ready/src/open.rs`, change both. Never call `trimesh.load` on a person's file. Tests: `tests/test_opened_match.py`.
    The fins (`easy/fins.py`) have a Rust twin too (`rust/shape/src/fins.rs`), except the engine that draws them, which is another maker's JavaScript, and `add_fins`, for a computer without Node. Tests: `tests/test_fins_match.py`.
  - `origin.py` — how each model file was made (design + settings, or script + settings), kept beside it, so prints can be reopened and changed (Rust twin: `rust/designs/src/origin.rs`). Any new way of making a file must call `origin.note`. Tests: `tests/test_adjust.py`.
  - `easy/` — one-button Bambu printing (H3C, A1): `settings` (tuned presets), `strength` (print direction),
    `fins` (snap-off supports), `pipeline` (the job; Rust twin `rust/job`, which is what runs: change both, tests `tests/test_job_match.py`), `colors` (prints in several colors), `sources`, `printer` (saved printers, controls,
    print tickets). Screens and API are in `app/`. `settings`, `options` and `brands` have a Rust twin (`rust/settings`), and
    so have the My Prints list with `about` (`rust/prints`) and `printer` (`rust/printers`): change both. `printer.approve` and `start` may only be called
    from the page, and in the `print_request` tool behind `call.may("prints")`, a switch only a signed-in person can flip. Never from the CLI or the chat.
    `printer.hands_on` (heat, fans, moving, loading) is for a person at the page only: no tool, no private route. Tests: `tests/test_easy.py`.
  - `bambu/` — our own printer link: `state` (reports → one dict), `video` (H family camera), `link` (MQTT, FTPS, camera, certificate
    pinning), `discover`. Other code gets the live connection with `easy.printer.link(name)`: `.raw` is the merged
    `print` report, `.summary()` the tidy one, `.wait_change(version)` blocks until news. Never open a second
    connection. Has a Rust twin that is used when it is there (`rust/printers`): change both. Bambuddy, bambu-printer-mcp and Bambu Studio are GPL/AGPL: use facts, never code.
    Tests: `tests/test_bambu.py` (simulated printer), `tests/test_printers_match.py`.
  - `plate/` — the build plate editor's engine: arrange, cut, paint, and slice what's on it. `plate.change(out, id, ops)` does every change. Painting
    and packing are Rust in `harness/plate-core`, built to `plate/core.wasm` by `bin/build-plate`; the browser runs the same file. The rest has a Rust twin, which is what runs (`rust/plate`): change both. Screen:
    `web/src/features/plate`. See docs/APP.md. Tests: `tests/test_plate.py`, `tests/test_plate_match.py`, and `tests/test_plate_more.py` for what only Rust does (settings for one model, painted supports and seams).
  - `know.py` + `docs/knowledge/` + `rust/know` + `web/src/server/knowledge/`: what the app knows about printing (rules, filaments, makers' numbers, each with its source) and what each person and their agent learned. Kept in AKB (`knowledge.db`), opened only by the web server. New knowledge reaches installed apps without a new version: change the JSON, add to `about.json`, run `node web/knowledge.ts`.
    Read `docs/KNOW.md` before adding a rule. A person's own setting always wins. Tests: `tests/test_know.py`, `tests/test_akb.py`.
  - `find/`: search model sites and bring a model in with its creator and license (docs/FIND.md). Has a Rust twin (`rust/find`): change both
- `rust/cli/`: every `studio3d` command, which is what `bin/studio3d` runs (`cli.py` is its Python twin: change both). Read docs/APP.md, "The Rust engine". Tests: `tests/test_commands.py`.
- `registry/skills/` + `registry/agents/`: the reference skills (print-readiness, cad-authoring, 3d-modeling-foundations, printer-setup, easy-printing)
  and specialist agents, served on demand by the MCP server and searched by `kb.py`.
- `mcp/server.py` only starts `studio3d mcp`: the app's tools over stdio. The running app serves the same list at
  `/mcp`. Tools are declared per feature in `harness/studio3d/app/features/` (`Feature(tools=[…])`); the protocol is in
  `app/agents.py`. Every new feature adds its own. Read `docs/MCP.md`. Tests: `tests/test_mcp.py`, and `tests/test_connect.py` for agents that sign in.
- `harness/studio3d/app/` — the app's private engine: API and `/mcp`, one module per area in `features/`. Rust twin, which is what runs: `rust/app` (change both; tests `tests/test_app_match.py`, and `TEST_APP=rust` for the others). Only the web server
  can reach it. Contract and rules in `docs/APP.md`. The displayed name is only in `app/brand.json`.
  Who may do what (`app/people.py`, `web/src/server/{people.server,rights}.ts`): every person has their own folder, always `req.app`. A new changing route or
  tool must say which right it needs. Tests: `tests/test_people.py`.
- Phone notifications: `notices.py` (Rust twin, which is what runs: what to tell in `rust/printers/src/notices.rs`, what is kept in `rust/follow/src/told.rs`: change both) notices (called by `spools/track.py` and others), `web/src/lib/kinds.ts` lists the kinds, `web/src/server/{notices,notify,push}.server.ts` keeps what people chose and sends. Read docs/APP.md, "Notifications". Tests: `tests/test_notices.py`.
- The activity log (`journal.py`, screen `/settings/activity`, tool `activity_log`): what goes to stderr also gets a `journal.note(code, …)`. Codes and fields come from one table and there is no free text, so nothing private can be written. Read docs/APP.md, "The activity log". Tests: `tests/test_log.py`.
- Restarts and being offline (`keep.py`, `app/work.py`, `web/src/lib/{reach,kept,draft}.ts`, `web/shell.mjs`): the app may be killed at any moment.
  Write files with `keep`, start other programs with `helper`, never repeat a printer command, paid step or chat tool by itself. Read docs/APP.md, "Restarts, crashes and being away". Tests: `tests/test_restart.py`.
- `rust/updater/` — the Update button's helper, a container of its own and the only part with the Docker socket. The app may only say "fetch" and "install", and "copy" and "restore" for backups, to it
  (`app/features/updates.py`, `backups.py`). Never give the app or an agent more. Anything new that must not be cut off goes in `waiting_for`; running prints carry on and are not in it. A new version must run
  with an old `compose.yaml`: no new required setting, volume or port, and the helper's path stays. Read `docs/UPDATES.md`.
  What people notice goes in `CHANGELOG.md`, in the same pull request, in plain words. The app shows it. Version numbers come from `bin/version.mjs` by themselves: never write one.
  Tests: `tests/test_updates.py`, `tests/test_backups.py`, and `tests/test_updater.py` with real containers.
- `web/` — the public server and screens: TanStack Start, Router, Query and AI, Better Auth, React 19, three.js. Screens in
  `src/features/`, addresses in `src/routes/`, server code in `src/server/` (`*.server.ts` never reaches the browser). Versions are
  pinned & coupled: fiber@9 needs react ≥19 <19.3. Tests of the running app: `tests/test_app.py`, `tests/test_chat.py` (build first).
- `examples/` — print-safe DSL scripts (also used as test fixtures)
- `tests/test_studio3d.py` — pytest end-to-end

## Environment (verified)
CPython **3.14**. `.venv/` at repo root has the full stack: trimesh 4.12, manifold3d,
numpy 2.4, scipy 1.17, shapely 2.1, rtree, matplotlib, Pillow, lxml, networkx.
**CadQuery/build123d were intentionally NOT used** — they lack 3.14 wheels (OCP).
The trimesh + manifold3d CSG path is the deliberate, verified choice.

## Run things
```bash
PYTHONPATH=harness ./.venv/bin/python -m pytest tests -q     # tests
./bin/studio3d doctor                                         # env + blender + profile
./bin/studio3d gen-script --script examples/cable_clip.py --name clip --out output
./bin/studio3d render output/clip/model.stl                   # multi-view (visual loop)
./bin/studio3d printers --search "bambu a1"                   # printer DB
./bin/studio3d profile add --name my-a1 --printer "Bambu Lab A1" --ams true --colors "#000,#fff"
./bin/studio3d import some.stl --name thing                   # import to modify
cd web && npm install && npm run build && cd .. && ./bin/studio3d app serve   # the app (port 8765)
```

## CLI commands
`gen-script` (`--params`/`--no-slice`) · `run-script` · `validate` (`--slice`/`--parts`) ·
`slice` · `slicer {status,install,profiles}` · `step` · `orient` · `kb` · `render` · `manifest` · `history` (Rust only) · `printers` · `profile {list,show,use,add}` · `import` · `examples` · `reference` · `styles` · `doctor` ·
`tools {list,show,make}` · `templates {list,guide,save,add,share,delete}` · `easy {prepare,serve,open,downloads,printers,status,filaments,camera,discover,pause,resume,cancel,speed,light,dry,set-filament,request-print}`

## More modeling modules
- `slicer.py` — real headless slice for D2 (Orca/Bambu/Prusa/Super/Cura; native/AppImage/.app/flatpak),
  correct per-slicer CLI (Bambu/Orca `--load-settings`+`--load-filaments`+`--slice`; Prusa `-g --load`),
  Bambu/Orca gcode-header parsing (verified real slice on Bambu 2.7.1). Cross-OS detect + install
  (`studio3d slicer`). NOTE: do NOT pass `--outputdir` with an absolute `--export-3mf` (Bambu doubles the path).
- The two slicers the app uses (Bambu Studio, and OrcaSlicer for the A1, set up by a person): `rust/ready/src/{slice,orca}.rs`, `rust/maker/src/orca.rs`, `rust/settings/src/orca.rs`, `data/slicers.json`. Rust only. Read docs/APP.md, "The two slicers", before changing the version or the printers.
- `kb.py` + `data/kb/` — offline BM25 DFAM/CSG domain-RAG over bundled rules + registry skills.
- `validate.heal()` (meshes from outside), `validate.orient_for_print()` (SEG), `metrics.kernel_metrics`.
- `dsl.interference()` / `dsl.arrange_on_bed()` — assemblies. `P` dict = named params (sandbox).
- AMS multicolor: `dsl.paint()` + `dsl.multicolor_union()` keep parts SEPARATE (merged mesh can
  only take one filament); the parts ride through the sandbox in `mesh.metadata['studio3d_parts']`;
  `exporters.export_3mf_bbs` writes Bambu/Orca native format (per-object `extruder` in
  model_settings.config + N-filament project_settings.config from `data/bbs/project_template_a1.json`).
  Per-object routing verified to survive a Bambu round-trip. `step.py` = dependency-free faceted
  AP214 STEP (no OCP on 3.14; structurally verified, CAD import not round-trip-confirmed).
- `spools/` — filament inventory (SQLite in the config dir, or `STUDIO3D_SPOOLS_DB`). Runs in Rust (`rust/spools`), with this Python as the
  reference: change both, see docs/APP.md "The Rust engine". Printer data comes only from
  `easy.printer.link()`; `track.py` follows prints while the app runs (the loop's Rust twin, which is what runs, is `rust/follow`: change both, tests `tests/test_follow.py`). Never guess an unnamed spool; ask.
  `spools/catalog/`: SUNLU, ELEGOO and Bambu Lab types, named colors, spool weights, barcodes. The three brand files are built by
  `scripts/build_filament_catalog.mjs`; corrections go in `fixes.json`. Temperatures are not there: they belong to `easy/brands.py`.
- `print_ready` now fails when `n_components > expected_components` (detached/levitating parts).

## The fidelity loop (how 99% intent-match is reached)
Generate → `studio3d render` → **Read the view PNGs** → score on the intent rubric
(feature presence, proportion, function, silhouette, print-readiness) → revise the
script → regenerate (same `--name` = overwrite in place) → stop at
≥~95 + print_ready or after 4 passes keeping best-so-far. The `design-critic` agent
does this blind. **A model that validates can still miss intent — always look.**

## Conventions / gotchas
- **Everything is millimeters.** Z up. Models `.on_bed()` (min-z = 0) before slicing.
- The CSG kernel is manifold-by-construction; a non-watertight result usually means a
  **degenerate boolean** (exactly coplanar faces / zero-thickness cut) — nudge a dim
  by 0.01mm. Don't "fix" by disabling validation.
- STL loses vertex sharing (triangle soup) → looks non-watertight on reload; always
  `merge_vertices()` after loading STL, or hand meshes around as PLY/GLB.
- `output/manifest.json` is **our** schema, not Vite's build manifest.
- CLI emits one JSON object on stdout (logs → stderr) so agents can parse results.
