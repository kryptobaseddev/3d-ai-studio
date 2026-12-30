# 3D Studio — natural language → print-ready 3D

A **Claude Code plugin** + **agent harness** that turns a natural-language
description (and optional reference images) into **print-ready 3D files**
(STL · 3MF · GLB) you can drop straight into Bambu Studio, OrcaSlicer, PrusaSlicer,
or MakerWorld — validated against the 2026 *AI 3D Print-Readiness Benchmark*, with a
React + three.js preview UI.

> **The agent does the modeling.** The primary engine is a local, *manifold-by-
> construction* CSG kernel that the agent writes geometry against — deterministic,
> free, needs no GPU or API key, and produces watertight solids by construction
> (~100% slicer pass). An optional generative backend (Meshy / local models) handles
> genuinely organic shapes, always followed by validate → repair.

![3D Studio example output — a revolved vase generated from "a small curved vase"](docs/example-render.png)

---

## Easy printing for Bambu H3C and A1

**With Docker** (nothing else to install; Bambu Studio's slicer is inside):

```bash
docker compose up -d --build
```

Open http://localhost:8765 and make your account. The app then looks for your printers and takes you from there. Apple silicon
Macs run the image through Rosetta: OrbStack does this by itself, and Docker Desktop has a switch for it. To use it from a phone,
copy `.env.example` to `.env` and set `APP_BIND` and `STUDIO3D_URL`. On a NAS, including ARM ones: [docs/NAS.md](docs/NAS.md).

**Without Docker** (uses the Bambu Studio on this computer, and can open it for you). Needs Python and Node 22.13 or newer:

```bash
cd web && npm ci && npm run build && cd ..
./bin/studio3d app serve                       # add --host 0.0.0.0 for phones
./bin/studio3d easy prepare hook.stl --printer h3c --material PETG --goal strong
```

Don't put the app on the open internet; for use away from home, reach it through a private network such as Tailscale. **Agents:**
Agents such as Claude Code can use everything in the app over MCP: Settings gives each its own key and the setup to copy ([docs/MCP.md](docs/MCP.md)). How the app is put together: [docs/APP.md](docs/APP.md).
How finding models works: [docs/FIND.md](docs/FIND.md).

Pick a model, pick what matters (everyday, strong, fast, good looking), press one button. It turns the part to its
strongest low-support direction, adds thin snap-off fins under overhangs, writes tuned Bambu Studio presets,
slices if Bambu Studio is installed, and opens the result there. Agents get the same through the MCP tools
`print_prepare`, `find_models`, `find_import`, `print_open`, `printer_status`, `printer_control` and `print_request`.

- **Printer link.** The app talks to your printers directly over your own network: live status, filament slots,
  camera, light, speed, pause, resume, cancel, PETG drying in the H3C, and telling the printer what is loaded.
  You type the access code on the local page; it stays on your computer, readable only by you, and is sent only to
  the exact printer you saved.
- **What each printer setting allows.** Status and filaments work in normal cloud mode. The H3C camera also needs
  *LAN Only Liveview* on its screen, which keeps the cloud working. Every control, and starting prints, needs
  *Developer Mode*, which turns off Bambu's cloud and phone app for that printer.
- **Starting a print** is off until you allow it for that printer, and asks every time. Agents can ask for a print
  but have no way to approve one.
- **Build plate:** assumes the textured PEI plate; the bed temperature depends on it.
- **Not tested yet:** slicing works for both printers, but the fins and presets have not been checked with real prints, and the printer link has only
  been tested against a simulated printer. Print something small first.
- Model search opens MakerWorld, Printables, Thingiverse and STL Buddy; it does not scrape them.

## Design tools

94 ready-made tools and 16 templates for signs, keychains, picture charms, boxes, jars, drawers, threads, toys, costume parts, changes to a
model and shop sums. Use them on the app's **Templates** screen, where you can also save, share and bring in your own, ask an agent (`design_tools`, `design_make`), or run
`./bin/studio3d tools list`. The full list is in [docs/TOOLS.md](docs/TOOLS.md).

## Filament and spools

The Spools screen shows what is in each printer slot, every spool you own and how much is left. It needs no extra hardware.

- **Bambu spools with a tag** add themselves and count down by themselves.
- **Adding spools:** scan or type the barcode, or pick brand, type and color from the built-in list for SUNLU, ELEGOO and Bambu Lab.
  A code it doesn't know is remembered after you fill it in once. Scanning with a live camera needs `localhost` or HTTPS; elsewhere
  Scan takes a photo. Filament data from [Open Filament Database](https://openfilamentdatabase.org) and
  [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), both MIT; corrections go in `harness/studio3d/spools/catalog/fixes.json`.
- **Any other brand** (or none known): tell it once which spool is in a slot. If the printer reports a different filament there,
  it asks again. Two identical spools swapped while the app is not looking can't be told apart.
- **Prints started from this app** are subtracted when they end. Prints started in Bambu Studio with an untagged spool leave a
  question for you, because the printer never says how many grams it used. A kitchen scale corrects any spool.
- **Labels:** print QR labels and scan them with any phone camera.
- **NFC tags (optional):** NTAG215 stickers holding the same link. iPhone XS and later and most Android phones open them with no
  app. The app can write them itself only in Chrome on Android over HTTPS; elsewhere use a free tag-writing app. Bambu signs its
  own tags, so home-made ones never make the AMS recognise a spool.
- **Agents** use `filament_catalog`, `filament_find_code`, `spools_list`, `spools_save`, `spools_place`, `spools_log` and `spools_print_done`.
- **Not tested yet:** real printers and real NFC tags. Slot reading follows published H3C and A1 sample reports.

Ideas came from [SpoolEase](https://github.com/yanshay/SpoolEase) and [Bambuddy](https://github.com/maziggy/bambuddy). Their licenses
(Apache 2.0 with Commons Clause, and AGPL-3.0) do not fit this project, so none of their code is used.

## New in v0.4 — the print-readiness moat (beat Meshy where it's structurally weak)

3D Studio competes with generative-mesh tools (Meshy/Tripo) not on organic mesh
aesthetics — their saturated home turf — but on the properties a diffusion-mesh cloud
tool is *architecturally barred* from matching. See `docs/V3-COMPETE-WITH-MESHY.md`.

- **Real slice-to-G-code D2 (verified).** `studio3d slice` / `validate --slice` drives a
  detected OrcaSlicer/Bambu/PrusaSlicer/Cura headless to produce real G-code with **real
  print time + filament grams** — verified end-to-end against Bambu Studio 2.7.1 (e.g.
  "25m 43s, 3.5 g"). With no slicer it falls back to an **explicitly labeled** proxy
  (`d2_method`), so "print-ready" is never silently self-certified.
- **Packaged cross-OS slicer setup.** `studio3d slicer status` detects the OS/arch and any
  installed slicer (native / AppImage / .app / flatpak); `studio3d slicer install` gives the
  exact per-OS recipe (OrcaSlicer AppImage on Linux, `brew --cask` on macOS, `winget` on
  Windows) and performs it with `--yes`.
- **Forever-editable parametric source.** Every bundle ships `model.py` + `params.json`.
  Change one knob (`studio3d tweak --set wall=3`) and regenerate deterministically. A
  Meshy mesh has no knobs to turn.
- **Print-Readiness Certificate.** `certificate.json` — prompt → script/file hashes →
  D1–D4 → slice result → human-approval slot — an auditable provenance chain.
- **Kernel-metrics-fused critique.** The `design-critic` runs on a stronger model and
  reads genus / component-count / wall-p05 / overhang alongside the renders (catches
  defects invisible in a 4-view image), with an anti-stagnation `escalate` verdict.
- **Heal-the-generative-path.** Any generative mesh is forced through repair + a
  manifold round-trip toward a watertight solid before validation.
- **Per-part AMS multicolor from one CSG union.** `paint()` each part and combine with
  `multicolor_union(...)`. The exporter writes the **Bambu/Orca native format** — separate
  objects with per-object `extruder` (filament) assignment in `model_settings.config` plus
  an N-filament `project_settings.config` built from Bambu's own template — **not** core-3MF
  colorgroups (which Bambu ignored: "no filament colors found"). The per-object filament
  routing is **verified to survive a Bambu Studio round-trip** (objects → deduped slots
  1,2,3…). Open in Bambu/Orca with a printer selected to map parts to AMS slots; identical
  part colors dedupe to one slot. (Headless GUI color *display* isn't scriptable here, so
  that last visual step is confirmed by opening the file, not in CI.)
- **Faceted STEP export** (`studio3d step`, or `--formats …,step`) — a dependency-free
  AP214 `MANIFOLD_SOLID_BREP` (no OCP kernel needed on CPython 3.14). The output is
  **structurally verified** (sewn closed shell, consistent orientation, coplanar faces);
  acceptance by a specific CAD kernel is best-effort and not yet round-trip-confirmed in
  Fusion/SolidWorks here.
- **Assemblies.** Multi-part design plans with `mates`, a single `clearance_mm` knob,
  and an automated `interference()` collision check.
- **DFAM/CSG domain knowledge base** (`studio3d kb`) grounds authoring in documented rules.
- **Disconnected-part gate.** `print_ready` fails when a model that should be one solid
  comes out in detached/levitating pieces (`n_components` > expected) — a watertight-per-
  piece model is *not* print-ready if it's in fragments.
- **Internal fabrication-reliability self-check** (`studio3d muse`). **This is NOT the MUSE
  benchmark** and its number is not comparable to it: it runs *bundled reference scripts*
  (the answer key) through fabricate→validate and reports how reliably the deterministic
  kernel + validator produce print-passing solids. It measures *pipeline reliability*, not
  text→CAD generation quality (the hard part — turning a prompt into geometry — is done by
  the agent, and a blind held-out eval is the honest measure of that).
- **Browser Customizer.** The viewer surfaces the parametric knobs, the certificate, the
  source, palette, and the real-slice result; regenerate and watch it update live.

## Why this design

There are two ways to make 3D with AI:

| Path | Best for | Watertight? | Needs |
|---|---|---|---|
| **Local CSG** (this project's default) | mechanical / functional parts — brackets, enclosures, holders, knobs, gears, fixtures, signs | **~100% by construction** | nothing — pure Python |
| **Generative neural** (Meshy / Hunyuan3D / TRELLIS) | organic shapes — figurines, characters, animals | ~55% out-of-box, ~97% slicer-pass | API key or GPU |

The local CSG path is the headline feature: the agent reasons about geometry and
**writes a small script** in a curated DSL; the harness executes it in a sandbox and
the `manifold3d` boolean kernel guarantees a watertight, 2-manifold solid. Generative
output is great for shapes you can't express parametrically, but **no** generative
model is print-ready by default — so every generated mesh is forced through the same
validation/repair gate.

## Architecture

```
 natural language + images
            │
            ▼
   ┌───────────────────┐     spec-analyst (subagent)
   │     ModelSpec      │◀──  category · dims(mm) · profile · engine
   └───────────────────┘
            │  engine router (auto)
   ┌────────┴─────────────────────────────┐
   ▼ csg (default)                          ▼ generative (organic)
 cad-author writes DSL script        Meshy API (test-key/mock fallback)
   │                                         │ → GLB
 sandbox (isolated subprocess,              │
   restricted builtins, rlimits,            │
   timeout) → trimesh + manifold3d          │
   └──────────────┬──────────────────────────┘
                  ▼
        validate()  ── Meshy 4-Dimension Benchmark ──
        D1 mesh integrity · D2 slicer pass · D3 print geometry · D4 workflow
        (watertight/manifold, wall thickness via ray cast, overhangs, bed fit)
                  │
                  ▼  repair if needed (merge, fix normals, fill holes)
        exporters → output/<slug>-NNN/
            model.stl · model.3mf(mm+color) · model.glb · thumb.png
            report.json · spec.json · provenance.json
                  │
                  ▼
        output/manifest.json  →  the app's Prints screen
```

## Components

```
.claude-plugin/plugin.json     plugin manifest (+ marketplace.json)
skills/                        NATIVE entry points (always-on, user-invocable):
  model3d/                     interactive design-session orchestration + fidelity loop
  grill-me/                    interactive Q&A → validated design plan
mcp/server.py + .mcp.json      the app's tools for agents, over stdio (docs/MCP.md)
                               (~0 always-on cost): list_skills/load_skill, list_agents/
                               load_agent, design_reference and the rest
registry/skills/               on-demand reference knowledge:
  print-readiness/ cad-authoring/ printer-setup/ 3d-modeling-foundations/
registry/agents/               on-demand specialists:
  spec-analyst.md cad-author.md mesh-validator.md design-critic.md
bin/studio3d                   CLI wrapper (resolves the plugin-data venv)
hooks/                         SessionStart venv bootstrap
harness/studio3d/              the Python harness
  dsl/                         manifold CSG DSL (+ twist/ellipsoid/loft/load_mesh)
  sandbox.py                   safe execution of authored scripts
  validate.py                  print-readiness validator (D1–D4)
  render.py · _blender_render.py   multi-view renders (visual-critique loop)
  profiles.py · data/printers.json  printer DB + user profiles (XDG, YAML)
  history.py                   git-tracked design history (isolated store)
  exporters.py                 STL / 3MF / GLB / thumbnail / manifest
  generative.py                Meshy backend + mock fallback
  spec.py · cli.py
examples/                      print-safe DSL example parts (owl, twist-vase, …)
web/                           React 19 + Vite + three.js app screens (see docs/APP.md)
tests/                         pytest end-to-end suite (48 tests)
output/                        generated bundles (one evolving folder per design)
```

## Install (as a Claude Code plugin)

```bash
# add the marketplace, then install the 3d-studio plugin
claude plugin marketplace add kryptobaseddev/3d-ai-studio
claude plugin install 3d-studio@studio3d-tools
```

Or with the in-session slash commands:

```
/plugin marketplace add kryptobaseddev/3d-ai-studio
/plugin install 3d-studio@studio3d-tools
```

For development / local use, clone and point Claude Code at the directory:

```bash
git clone https://github.com/kryptobaseddev/3d-ai-studio
claude --plugin-dir 3d-ai-studio
```

**Requirements:** Python 3 (the SessionStart bootstrap hook auto-provisions the
harness venv with its deps — falls back to a local `.venv` in dev). Blender is
**optional** (renders fall back to matplotlib). Node is only needed for the web
viewer. Verify with `studio3d doctor`.

## Use it

Just ask, in natural language:

> "Model a wall bracket with two screw holes, 70mm wide."
> "Design a hexagonal pen holder, 90mm tall."
> "Make me a printable cable clip for two cables."

The `/model3d` skill orchestrates spec-analyst → cad-author → validate → export, then
reports the print-readiness score and the output bundle.

### CLI directly

```bash
# from a DSL script
studio3d gen-script --script part.py --name my-part --out output

# multi-view render for the visual-critique loop (Blender; matplotlib fallback)
studio3d render output/my-part/model.stl

# printer profiles (XDG config; drives bed-fit, wall mins, AMS color)
studio3d printers --search "bambu a1"
studio3d profile add --name my-a1 --printer "Bambu Lab A1" --ams true \
  --colors "#1a1a1a,#f5f5f5,#e23b3b,#2b6cd4"
studio3d profile use my-a1

# import an existing STL/3MF/GLB to modify, then edit it with load_mesh(...)
studio3d import ~/Downloads/box.stl --name box --reorient

# git-tracked change history (point-in-time recovery; one evolving bundle)
studio3d history --bundle my-part
studio3d history --bundle my-part --revert <sha>

studio3d validate model.stl    # print-readiness report (D1–D4 + kernel metrics)
studio3d validate model.3mf --slice   # validate WITH a real headless slice (D2 ground truth)
studio3d slice model.3mf       # real slice-to-G-code: print time + filament grams
studio3d orient model.stl --out reoriented.stl   # support-minimizing print pose (SEG)
studio3d step model.stl        # faceted STEP (AP214) for CAD interchange (Fusion/FreeCAD/SolidWorks)
studio3d gen-script --script owl.py --formats stl,3mf,glb,step   # include STEP in a bundle
studio3d doctor                # env + blender + active profile
studio3d examples              # list bundled example scripts

# forever-editable: change one knob and regenerate deterministically
studio3d tweak --plan my-part.design.json --set wall=3 --script model.py
studio3d certify output/my-part --approve     # human sign-off in the certificate

# knowledge + benchmark
studio3d kb "overhang limit and supports"      # DFAM/CSG domain knowledge base
studio3d muse                                   # internal fabrication-reliability self-check (NOT the MUSE benchmark)
```

### Design sessions, styles & reference library (v3)

Generation is grounded so models actually look like the subject and carry a chosen
**artistic style** (clean / realistic / cartoonish / chibi / anime / low-poly / geometric):

```bash
studio3d styles                       # the 7 styles + their geometry params
studio3d reference owl --style cartoonish   # grounded BRIEF: silhouette cues + head-unit-H
                                            # proportions + CSG recipe (20 subjects packaged)
studio3d plan new --subject owl --style cartoonish --height 88 --out owl.design.json
studio3d gen-script --script owl.py --plan owl.design.json --out output   # fabricate from the plan
```

- **Reference library** (`data/reference_library.json`, 20 subjects) gives the agent the
  essential silhouette cues + numeric proportions, so it **authors by proportion** (a
  head-unit `H`) instead of guessing — this is what makes the owl read as an owl.
- **Style system** (`data/styles.json`) carries concrete params (head:body ratio, eye-size
  multiplier, facet level…) per style.
- **Design plan** (`design.json`) is the regenerable **base design** produced by the
  **`/grill-me`** interactive session (text + reference images → a validated spec of subject,
  style, dimensions, wall thickness, colors, characteristics, parts). Tweak a field and
  regenerate; the plan is persisted into each bundle and tracked in history.
- **Vision-grounded critique**: the `design-critic` renders the model and scores it against
  the reference cues, the style params, **and any user-supplied 2D reference images**.

### The fidelity loop (99% intent-match)

Generation is not one-shot. The agent **generates → renders → looks → critiques →
revises** until the model both matches the request and is print-ready:

1. `studio3d gen-script …` builds + validates.
2. `studio3d render …` produces front/right/top/iso PNGs (Blender Workbench).
3. The agent (or the `design-critic` subagent) **reads the renders** and scores intent
   on a 5-criterion rubric (feature presence, proportion, function, silhouette,
   print-readiness).
4. It revises the script and regenerates with the **same name** (overwrite in place —
   git history captures the change) until intent-match ≥ ~95 and `print_ready` is true,
   bounded to ≤4 passes (best-so-far kept). *A model that validates can still miss the
   intent — so it always looks before shipping.*

### Printer profiles (XDG, cross-platform)

`studio3d profile` manages YAML profiles in the OS config dir (`~/.config/studio3d/`
on Linux, `~/Library/Application Support/studio3d/` on macOS, `%APPDATA%\studio3d\` on
Windows). Each profile is a real printer (make/model + AMS + filament colors) backed by
an in-repo database of **29 machines** (Bambu A1/P1/X1/H2D, Prusa MK4S/CORE One/XL,
Creality K-series/Ender V3, Elegoo, Anycubic, Formlabs) with exact build volumes,
nozzles, AMS color capacity, and slicer quality presets. The active profile targets
generation to that printer.

### Preview

Run the app (`./bin/studio3d app serve`, see the top of this page). New and changed designs appear in **Prints**, under
"Made by your agents", within a few seconds.

## Print-readiness (the 4-dimension benchmark)

Every model is scored 0–100 across four independent dimensions (see the
`print-readiness` skill for the full rule set + citations):

- **D1 Mesh Integrity** — watertight, 2-manifold, outward normals, single body /
  expected genus (hard gate).
- **D2 Slicer Pass** — a **real headless slice** to G-code (OrcaSlicer/PrusaSlicer/
  Bambu/Cura) with print time + filament grams when a slicer is installed; otherwise an
  explicitly labeled proxy (`d2_method`).
- **D3 Print Geometry** — min wall (≥0.8mm FDM 0.4 nozzle), overhangs (≤45–50°),
  bed fit, feature sizes — wall thickness measured by inward ray casting.
- **D4 Workflow** — mm units, 3MF for color/Bambu AMS vs STL for legacy.

## Generative backend (optional)

```bash
export MESHY_API_KEY=msy_...      # or leave unset → deterministic mock
export STUDIO3D_GEN_BACKEND=meshy # meshy | mock | auto
```
With no key, the harness uses a deterministic mock so the whole pipeline (and UI)
runs offline. The Meshy path implements the documented async create→poll→download
loop and ships with the public test key for credential-free integration testing.

## Tests

```bash
PYTHONPATH=harness ./.venv/bin/python -m pytest tests -q   # 48 tests
```
Covers the DSL primitives, CSG manifold guarantees, sandbox security/timeout,
the validator (D1–D4), exporters + 3MF round-trip, and every bundled example
fabricated end-to-end.

## Provenance

The architecture was derived from a 6-track deep-research pass (generative backends,
parametric CAD, mesh validation, plugin architecture, web UI, and print-domain best
practices) grounded in the Meshy 2026 benchmark, Bambu Lab, Prusa, Protolabs, and
Formlabs design guides. Verified stack on **CPython 3.14**: trimesh 4.12 · manifold3d ·
numpy 2.4 · scipy 1.17 · shapely 2.1 · rtree · matplotlib (headless thumbnails).

## License
MIT.
