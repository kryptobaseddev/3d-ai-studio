# CLAUDE.md: Bambuly

Guidance for Claude Code working in this repository.

## What this is
Bambuly: a self-hosted app that runs Bambu Lab printers, print jobs, filament and 3D models, for people (web and phone) and agents (MCP).
It grew out of an older Claude Code plugin, 3D Studio, whose name the program still has: `studio3d`.

`docs/DECISIONS.md` lists everything that was asked for and decided, with where it stands. Read it before planning work, and change the line a pull request changes.

## Layout
Everything that works runs in two programs: `web/` (TanStack Start on Node, the only public door) and `studio3d` (Rust, `rust/`), which is the private engine, the terminal's
commands and the agents' tools at once. There is no Python, except the short files that run inside Blender. Read docs/APP.md before changing anything; it says how the parts fit.

- `rust/` — one Cargo workspace, `unsafe` forbidden. What each package does is in the table in docs/APP.md, "The engine, in Rust".
  - `app/src/features/` — one file per area with `route` (the screens' addresses) and `tool` (agents). Every new feature gives agents what it gives people. What tools are called, say and take is
    `harness/studio3d/app/tools.json`. Who may do what: `Desk` is always the right person's folder; a new changing route or tool must say which right it needs (docs/APP.md, "Who can do what").
  - `cli/` — every `studio3d` command. `studio3d use TOOL` runs any agent's tool. One JSON object on stdout, words on stderr.
  - `chat/`, `maker/` — words, photos and sliders to a printable model, with optional Meshy and Blender. Read docs/MAKER.md. Paid steps need the person's yes; never give an agent a way to answer.
    The conversation itself is TanStack AI in `web/src/server/ai/`. The chat's tools are listed in `maker/chat.json`.
  - `printers/` — our own printer link (MQTT, FTPS, camera, certificate pinning), saved printers, controls and print tickets. `approve` and `start` may only be called from the page, and in the
    `print_request` tool behind `may("prints")`, a switch only a signed-in person can flip. Never from the terminal or the chat. `hands_on` (heat, fans, moving, loading) is for a person at the page only.
    Never open a second connection to a printer. Bambuddy, bambu-printer-mcp and Bambu Studio are GPL/AGPL: use facts, never code.
  - `job/`, `ready/`, `settings/` — one-button printing (H3C, A1): files, colors, print direction, fins, settings, slicing. `ready/src/open.rs` opens every model file; use it for anything a person brings.
    The two slicers: docs/APP.md, "The two slicers", before changing a version or the printers.
  - `calibrate/` — setting up a printer or a filament with test prints. Words and order are in `harness/studio3d/data/calibrate.json`. Read docs/CALIBRATE.md, also before adding a printer.
  - `know/` with `docs/knowledge/` and `web/src/server/knowledge/` — what the app knows about printing, each with its source, and what each person and agent learned. Read docs/KNOW.md before adding a
    rule. A person's own setting always wins. New knowledge reaches installed apps without a new version: change the JSON, add to `about.json`, run `node web/knowledge.ts`.
  - `plate/` — the build plate. Painting and packing are `harness/plate-core`, built to `plate/core.wasm` by `bin/build-plate`; the browser runs the same file.
  - `designs/`, `tools/`, `script/`, `shape/`, `models/` — templates, 96 design tools (docs/TOOLS.md), scripts, joining and measuring, and the commands for one model file. How each model was made is
    kept beside it (`designs/src/origin.rs`); any new way of making a file must do that too. Template files are untrusted: never run anything from one.
  - `joints/` — opens and closes hinges, snaps and latches thousands of times before they are printed. Read docs/JOINTS.md. Its answers are estimates; always say so.
  - `shelf/` — the Library: whose models and templates are whose. It alone opens `library.db`. `spools/` — filament, `follow/` — following prints and notices, `prints/` — My Prints, `find/` — model sites (docs/FIND.md).
  - `updater/` — the Update button's helper, a container of its own and the only part with the Docker socket. The app may only say "fetch", "install", "copy" and "restore" to it. Never give the app or an agent
    more. Anything new that must not be cut off goes in `waiting_for` (`features/updates.rs`). A new version must run with an old `compose.yaml`. Read docs/UPDATES.md.
- `harness/engine/` — the exact engine for template recipes and STEP files (docs/ENGINE.md).
- `harness/studio3d/` — data the engine reads: lists of tools, settings, printers, filament, fonts, shipped templates, the log's codes. The displayed name is only in `app/brand.json`.
- `web/` — screens in `src/features/`, addresses in `src/routes/`, server code in `src/server/` (`*.server.ts` never reaches the browser). Versions are pinned and coupled: fiber@9 needs react ≥19 <19.3.
- `registry/skills/` and `registry/agents/` — guides, served to agents on demand and searched by `studio3d kb`.
- `examples/` — print-safe scripts. `scripts/` — what refreshes the data files. `docs/site/` — the website.

## Rules for every change
- What people notice goes in `CHANGELOG.md`, in the same pull request, in plain words. Never write a version number: `bin/version.mjs` makes them.
- **Restarts:** the app may be killed at any moment. Write files with `keep`, start other programs with `program`, never repeat a printer command, paid step or chat tool by itself (docs/APP.md, "Restarts").
- **Costs:** whatever calls Claude or spends Meshy credits writes a line (`maker/src/costs.rs`; docs/APP.md, "Costs"). Prices are in `maker/prices.json`.
- **The activity log:** what goes to stderr also gets a `journal::line(code, …)`. Codes and fields come from `app/log.json` and there is no free text, so nothing private can be written.
- **Notifications:** `printers/src/notices.rs` decides what to tell, `follow/src/told.rs` keeps it, `web/src/lib/kinds.ts` lists the kinds (docs/APP.md, "Notifications").
- **Filament:** never guess an unnamed spool; ask. Temperatures belong to `settings/src/brands.rs`, not the catalog (`spools/catalog/`, built by `scripts/build_filament_catalog.mjs`, corrections in `fixes.json`).
- **Everything is millimeters.** Z up, models sit on the plate (lowest point 0) before slicing.
- A shape that isn't closed is usually a **degenerate cut** (exactly touching faces, zero thickness): move one size by 0.01 mm. Don't turn the check off.
- STL files lose which corners are shared; `open.rs` joins them again.

## Run things
```bash
cargo build --release --manifest-path rust/Cargo.toml         # the engine and commands (needs cmake and a C++ compiler)
cd web && npm ci && npm run build && cd ..                    # the screens
./bin/studio3d app serve                                      # the app (port 8765)
./bin/studio3d doctor                                         # what is there and what is missing
./bin/studio3d gen-script --script examples/cable_clip.py --name clip --out output
./bin/studio3d render output/clip/model.stl                   # pictures from several sides
./bin/studio3d use --find "filament"                          # the agents' tools, from the terminal
```

Tests (docs/APP.md, "Tests"):
```bash
cd rust && cargo build --profile tests --bins --example engine && cargo test --profile tests && cd ..
node --test tests/plate.test.mjs                              # one file, tests/*.test.mjs for all
```

## The fidelity loop
Generate → `studio3d render` → **look at the pictures** → compare with what was asked (features, proportions, function, outline, print-readiness) → change the script → generate again under the same
`--name` → stop when it is right, or after 4 rounds with the best so far. The `design-critic` agent does this blind. **A model that passes the check can still miss what was meant: always look.**
