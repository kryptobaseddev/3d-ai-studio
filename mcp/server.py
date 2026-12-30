#!/usr/bin/env python3
"""3d-studio MCP registry server — on-demand skills/agents + studio3d tools.

Why this exists: native plugin skills/agents inject their name+description into
EVERY session's system prompt (cost scales with count) and add /menu entries. This
server exposes the plugin's NON-entry-point skills and specialist agents as a
*registry* loaded on demand, so the always-on context cost is ~0 (just a few tool
names) while the catalog can grow freely. The user-facing entry points (model3d,
grill-me) stay native so they auto-trigger and appear in the / menu.

Zero dependencies (stdlib only) → runs under system python3. stdout carries ONLY
JSON-RPC; all logging goes to stderr.

Tools:
  list_skills / load_skill(id)   — registry/skills/<id>/SKILL.md  (reference knowledge)
  list_agents / load_agent(id)   — registry/agents/<id>.md        (specialist system prompts)
  studio3d_reference(subject,style?) — packaged subject brief (cues, proportions, recipe)
  studio3d_styles(name?)         — artistic style params
  studio3d_subjects              — list reference subjects
Resources mirror the registry as skill://<id> and agent://<id>.
"""
import base64
import json
import os
import re
import subprocess
import sys

ROOT = os.environ.get("CLAUDE_PLUGIN_ROOT") or os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REG_SKILLS = os.path.join(ROOT, "registry", "skills")
REG_AGENTS = os.path.join(ROOT, "registry", "agents")
STUDIO3D = os.path.join(ROOT, "bin", "studio3d")
PROTOCOL = "2024-11-05"
APP_OUT = os.environ.get("STUDIO3D_APP_OUT") or os.path.join(ROOT, "output", "easy")   # must match the running app
PROTOCOLS = {"2024-11-05", "2025-03-26", "2025-06-18"}


def log(*a):
    print("[3d-studio-mcp]", *a, file=sys.stderr, flush=True)


# ---------------------------------------------------------------- registry IO

def _frontmatter(text: str) -> dict:
    m = re.match(r"^---\s*\n(.*?)\n---\s*\n", text, re.DOTALL)
    fm = {}
    if m:
        for line in m.group(1).splitlines():
            if ":" in line:
                k, v = line.split(":", 1)
                fm[k.strip()] = v.strip()
    return fm


def list_skills() -> list[dict]:
    out = []
    if os.path.isdir(REG_SKILLS):
        for sid in sorted(os.listdir(REG_SKILLS)):
            p = os.path.join(REG_SKILLS, sid, "SKILL.md")
            if os.path.exists(p):
                fm = _frontmatter(open(p, encoding="utf-8").read())
                out.append({"id": sid, "name": fm.get("name", sid), "description": fm.get("description", "")})
    return out


def list_agents() -> list[dict]:
    out = []
    if os.path.isdir(REG_AGENTS):
        for fn in sorted(os.listdir(REG_AGENTS)):
            if fn.endswith(".md"):
                fm = _frontmatter(open(os.path.join(REG_AGENTS, fn), encoding="utf-8").read())
                aid = fn[:-3]
                out.append({"id": aid, "name": fm.get("name", aid), "description": fm.get("description", "")})
    return out


def load_skill(sid: str) -> str:
    p = os.path.join(REG_SKILLS, os.path.basename(sid), "SKILL.md")
    if not os.path.exists(p):
        raise FileNotFoundError(f"no skill {sid!r}; available: {[s['id'] for s in list_skills()]}")
    return open(p, encoding="utf-8").read()


def load_agent(aid: str) -> str:
    p = os.path.join(REG_AGENTS, os.path.basename(aid) + ".md")
    if not os.path.exists(p):
        raise FileNotFoundError(f"no agent {aid!r}; available: {[a['id'] for a in list_agents()]}")
    return open(p, encoding="utf-8").read()


def _studio3d(*args: str, timeout: float = 120, stdin: str = "") -> str:
    try:
        # invoke via `bash` so it works even if the exec bit is lost on checkout
        proc = subprocess.run(["bash", STUDIO3D, *args], capture_output=True, text=True, timeout=timeout, input=stdin)
        return proc.stdout or proc.stderr
    except Exception as e:
        return json.dumps({"ok": False, "error": f"{type(e).__name__}: {e}"})


def _spools(action: str, d: dict) -> dict:
    return json.loads(_studio3d("spools", action, "--json", json.dumps(d), timeout=240))


# ---------------------------------------------------------------- tool defs

TOOLS = [
    {"name": "list_skills", "description": "List the on-demand reference skills (print-readiness rules, CSG DSL authoring guide, 3D-modeling foundations, printer-setup). Returns id + description; call load_skill to read one.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "load_skill", "description": "Load the full body of a registry skill by id (e.g. 'print-readiness', 'cad-authoring').", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}},
    {"name": "list_agents", "description": "List the specialist subagents (spec-analyst, cad-author, mesh-validator, design-critic). Returns id + description; call load_agent to get one's system prompt, then dispatch it with the Task/Agent tool.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "load_agent", "description": "Load a specialist agent's full system prompt by id, to spawn it as a subagent.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}},
    {"name": "studio3d_reference", "description": "Packaged design reference for a subject (silhouette cues, head-unit-H proportions, CSG recipe) merged with a style — author organic/figurative models by proportion from this.", "inputSchema": {"type": "object", "properties": {"subject": {"type": "string"}, "style": {"type": "string"}}, "required": ["subject"]}},
    {"name": "studio3d_styles", "description": "List artistic styles or show one style's numeric geometry params (head:body ratio, eye-size multiplier, facet level…).", "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}}}},
    {"name": "studio3d_subjects", "description": "List the subjects the reference library covers.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "studio3d_kb", "description": "Query the local DFAM/CSG domain knowledge base (design-for-printing numerics, CSG error→fix pairs, proven recipes) before authoring geometry — grounds the model in documented rules.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "k": {"type": "integer"}}, "required": ["query"]}},
    {"name": "studio3d_build", "description": "Run the full local CSG pipeline from a DSL script: sandbox-execute → validate (D1-D4, real slice if a slicer is installed) → export STL/3MF/GLB + parametric source + Print-Readiness Certificate into output/<slug>/. Returns the bundle path, print_ready, score and kernel metrics.", "inputSchema": {"type": "object", "properties": {"script": {"type": "string", "description": "studio3d DSL source defining build() or result"}, "name": {"type": "string"}, "prompt": {"type": "string"}, "category": {"type": "string"}, "color": {"type": "string"}, "out": {"type": "string"}}, "required": ["script", "name"]}},
    {"name": "studio3d_validate", "description": "Validate an existing mesh file against the 4-dimension print-readiness benchmark (D1 integrity, D2 slicer, D3 geometry, D4 workflow) + kernel metrics. Pass do_slice to run a real headless slice.", "inputSchema": {"type": "object", "properties": {"mesh": {"type": "string"}, "do_slice": {"type": "boolean"}}, "required": ["mesh"]}},
    {"name": "studio3d_muse", "description": "Run the internal MUSE-style print-readiness benchmark and return the score across the 5 cascade dimensions (syntax/geometry/functionality/manufacturability/assemblability).", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "easy_prepare", "description": "Get any STL/3MF/OBJ/GLB ready for a Bambu H3C or A1: picks the strongest low-support direction, adds snap-off support fins, writes tuned presets and slices with Bambu Studio if installed. Never prints. Read `notes`, `issues` and `warnings` back to the person in plain words. If the part carries load, ask which way it is pulled and pass `pull`.", "inputSchema": {"type": "object", "properties": {"file": {"type": "string"}, "printer": {"type": "string", "enum": ["h3c", "a1"]}, "material": {"type": "string", "enum": ["PLA", "PETG"]}, "brand": {"type": "string", "description": "filament brand, e.g. SUNLU"}, "goal": {"type": "string", "enum": ["everyday", "strong", "fast", "pretty"]}, "pull": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "main force direction on the model as loaded"}, "fins": {"type": "boolean"}}, "required": ["file", "printer", "material"]}},
    {"name": "find_models", "description": "Find a 3D model someone already made. Give words, or a link to a model page. Returns Thingiverse results if the person connected it, addresses that search MakerWorld, Printables and STLBuddy, and models recently downloaded on this computer. Always tell the person each model's creator, site and licence. Give them the MakerWorld, Printables and STLBuddy addresses to open and download from themselves; never fetch those pages with a tool, their rules or lack of an API don't allow it. If you also have Prusa's official connector, use that to search Printables.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string", "description": "words, or a model page's address"}, "page": {"type": "integer"}, "sort": {"type": "string", "enum": ["relevant", "popular", "newest", "makes"]}}, "required": ["query"]}},
    {"name": "find_import", "description": "Bring in a model the person picked: a Thingiverse file (model and file ids; get file ids by giving find_models the model's page), or one of their recent downloads by name. Returns `path` for easy_prepare, and the creator and licence to pass on. Only for a model they chose.", "inputSchema": {"type": "object", "properties": {"model": {"type": "string"}, "file": {"type": "string"}, "download": {"type": "string", "description": "file name from find_models downloads"}, "inside": {"type": "string", "description": "which model, when the download is a zip with several"}}}},
    {"name": "easy_open", "description": "Open a prepared job (its `dir`) in Bambu Studio, where the person checks it and presses Print.", "inputSchema": {"type": "object", "properties": {"dir": {"type": "string"}}, "required": ["dir"]}},
    {"name": "spools_list", "description": "The person's filament: every spool, grams left, where it is, and what is in each printer slot. Filter by material, or by need_g to see which spools have enough for a print. refresh asks the printers first. A slot with `spool: null` holds a spool nobody has named yet; ask which one it is (`maybe` lists likely ones), never guess.", "inputSchema": {"type": "object", "properties": {"material": {"type": "string"}, "need_g": {"type": "number"}, "refresh": {"type": "boolean"}}}},
    {"name": "spools_save", "description": "Add spools (no `spool`) or change one. `count` adds several identical ones. To add the spool already sitting in a slot, pass printer and slot; material and colour come from the printer. Leave brand out if unknown.", "inputSchema": {"type": "object", "properties": {"spool": {"type": "string", "description": "spool number, to change an existing one"}, "material": {"type": "string"}, "color": {"type": "string", "description": "#RRGGBB"}, "more_colors": {"type": "array", "items": {"type": "string"}, "description": "other colours on a mixed-colour spool"}, "clear": {"type": "boolean", "description": "see-through"}, "brand": {"type": "string"}, "name": {"type": "string"}, "net_g": {"type": "number", "description": "filament on a full spool, default 1000"}, "left_g": {"type": "number", "description": "filament left when adding"}, "empty_g": {"type": "number", "description": "weight of the bare spool"}, "location": {"type": "string"}, "notes": {"type": "string"}, "count": {"type": "integer"}, "printer": {"type": "string"}, "slot": {"type": "string"}}}},
    {"name": "spools_place", "description": "Record which spool is in a printer slot, or that it was taken out (no slot). A note only: it changes nothing on the printer. Relay any `warning`.", "inputSchema": {"type": "object", "properties": {"spool": {"type": "string"}, "printer": {"type": "string"}, "slot": {"type": "string"}, "location": {"type": "string", "description": "where it went when taken out"}}, "required": ["spool"]}},
    {"name": "spools_log", "description": "Record something that happened to a spool: weighed (scale_g with the spool on the scale, or left_g), used (grams; pass job so it is counted once), dried, archived (finished), restored.", "inputSchema": {"type": "object", "properties": {"spool": {"type": "string"}, "event": {"type": "string", "enum": ["weighed", "used", "dried", "archived", "restored"]}, "scale_g": {"type": "number"}, "left_g": {"type": "number"}, "grams": {"type": "number"}, "job": {"type": "string"}}, "required": ["spool", "event"]}},
    {"name": "spools_print_done", "description": "Subtract a finished print from the right spools, using the grams in its sliced .gcode.3mf. slots says which slot fed each filament number. done is the share printed (0-1) if it stopped early. Safe to repeat for the same job.", "inputSchema": {"type": "object", "properties": {"file": {"type": "string"}, "printer": {"type": "string"}, "slots": {"type": "object", "additionalProperties": {"type": "string"}, "description": "e.g. {\"1\": \"32:0\"}"}, "job": {"type": "string", "description": "unique name for this print run; needed if the same file is printed twice"}, "plate": {"type": "integer"}, "done": {"type": "number"}}, "required": ["file", "printer", "slots"]}},
    {"name": "easy_printer", "description": "Live status, filaments, camera and everyday controls for a saved Bambu printer. Omit `name` to list saved printers; `discover` finds printers on the network. Pause freely if a print is clearly failing. Resume, cancel, speed, light and dry only when the person asked. `value`: speed silent/standard/sport/ludicrous, light on/off, dry PETG (H3C drying bay, 65 C for 12 h) or stop. A control is done only if the result says the printer confirmed it. People add printers and type access codes themselves on the local page.", "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}, "action": {"type": "string", "enum": ["status", "filaments", "camera", "discover", "pause", "resume", "cancel", "speed", "light", "dry"]}, "value": {"type": "string"}, "save": {"type": "string", "description": "path for the camera picture"}}}},
    {"name": "easy_set_filament", "description": "Tell a printer which generic filament and color is loaded in a slot. Only when the person said what is in it. unit and slot come from easy_printer filaments.", "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}, "unit": {"type": "integer"}, "slot": {"type": "integer"}, "material": {"type": "string", "enum": ["PLA", "PETG"]}, "color": {"type": "string", "description": "#rrggbb"}}, "required": ["name", "unit", "slot", "material", "color"]}},
    {"name": "easy_request_print", "description": "Ask to start a prepared, sliced job on a saved printer. It needs Developer Mode. This only makes a request: a person must approve it on the local page. Without Developer Mode use easy_open.", "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}, "dir": {"type": "string"}, "unit": {"type": "integer"}, "slot": {"type": "integer"}}, "required": ["name", "dir"]}},
    {"name": "design_tools", "description": "Search over 100 ready-made design tools, and the person's own templates, before modelling from scratch: name signs, keychains, picture charms, cookie cutters, lithophanes, boxes, jars, drawers, brackets, bolts, dice, jigsaws, flexi toys, costume parts, changes to a model (split, hollow, add text, texture, mold, stand) and shop sums. Plain words; empty lists all.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "group": {"type": "string", "enum": ["names", "pictures", "home", "parts", "play", "wear", "change", "sell"]}}}},
    {"name": "design_tool_details", "description": "The settings of one design tool, with defaults, limits and choices. Read this before design_make.", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}},
    {"name": "design_make", "description": "Make a printable design with a design tool. Give only the settings that differ from the defaults; sizes are mm. File settings take a path on this computer. Writes STL, colour 3MF and GLB and returns a picture: look at it before replying, and pass on `warnings` and `notes`. To adjust an earlier design, pass `change` with its name and only the new settings. It also shows in the app under Prints. Next step is easy_prepare on its STL. Never prints.", "inputSchema": {"type": "object", "properties": {"tool": {"type": "string"}, "params": {"type": "object"}, "name": {"type": "string"}, "change": {"type": "string", "description": "name of the earlier design"}}}},
    {"name": "template_guide", "description": "How to write a template: a design with a short form, as JSON shapes and sums. Read this before template_save with a recipe.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "template_save", "description": "Add a template to the person's own, for them to reuse in the app. Either a new shape (recipe and params, see template_guide) or saved choices for an existing design (base and values, from design_tools). The app checks it and returns a picture: look at it, and fix it with `change` if it is wrong. Then make it with design_make. Only when the person wants something they can reuse.", "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}, "blurb": {"type": "string", "description": "one plain sentence"}, "group": {"type": "string", "enum": ["names", "pictures", "home", "parts", "play", "wear", "change", "sell"]}, "keywords": {"type": "string"}, "params": {"type": "array", "items": {"type": "object"}}, "recipe": {"type": "object"}, "base": {"type": "string"}, "values": {"type": "object"}, "ask": {"type": "array", "items": {"type": "string"}, "description": "with base: settings to show first"}, "change": {"type": "string", "description": "id of the person's own template to replace"}}, "required": ["name"]}},
    {"name": "maker_tools", "description": "List the modelling tools the app's own chat uses (build from a script and see four views, sliders, photo or words to a sculpted shape with Meshy, Blender, print check, get ready to print), with their inputs, and which extras are connected. Run them with maker_use.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "maker_attach", "description": "Attach a photo or 3D file on this computer, such as an STL or 3MF exported from Claude 3D Builds. Returns an attachment id for maker_use.", "inputSchema": {"type": "object", "properties": {"file": {"type": "string"}}, "required": ["file"]}},
    {"name": "maker_use", "description": "Run one modelling tool from maker_tools. Results include pictures of the model: look at them before replying. Paid steps wait for the person to say yes in the app.", "inputSchema": {"type": "object", "properties": {"tool": {"type": "string"}, "inputs": {"type": "object"}, "project": {"type": "string", "description": "short lowercase name that keeps versions of one model together"}}, "required": ["tool", "inputs", "project"]}},
]


def call_tool(name: str, args: dict):
    """Returns text, or a list of MCP content blocks."""
    if name == "list_skills":
        return json.dumps(list_skills(), indent=2)
    if name == "load_skill":
        return load_skill(args["id"])
    if name == "list_agents":
        return json.dumps(list_agents(), indent=2)
    if name == "load_agent":
        return load_agent(args["id"])
    if name == "studio3d_reference":
        a = ["reference", args["subject"]]
        if args.get("style"):
            a += ["--style", args["style"]]
        return _studio3d(*a)
    if name == "studio3d_styles":
        return _studio3d("styles", *( [args["name"]] if args.get("name") else [] ))
    if name == "studio3d_subjects":
        return _studio3d("reference")
    if name == "studio3d_kb":
        return _studio3d("kb", args["query"], "-k", str(args.get("k", 4)))
    if name == "studio3d_build":
        a = ["gen-script", "--code", args["script"], "--name", args["name"]]
        if args.get("prompt"):
            a += ["--prompt", args["prompt"]]
        if args.get("category"):
            a += ["--category", args["category"]]
        if args.get("color"):
            a += ["--color", args["color"]]
        a += ["--out", args.get("out") or ("output" if os.access(ROOT, os.W_OK) else os.path.join(APP_OUT, "_builds"))]
        return _studio3d(*a)
    if name == "studio3d_validate":
        a = ["validate", args["mesh"]]
        if args.get("do_slice"):
            a += ["--slice"]
        return _studio3d(*a)
    if name == "studio3d_muse":
        return _studio3d("muse")
    if name == "easy_prepare":
        a = ["easy", "prepare", args["file"], "--printer", args["printer"], "--material", args["material"],
             "--goal", args.get("goal", "everyday"), "--out", APP_OUT]
        if args.get("pull"):
            a.append("--pull=" + ",".join(str(float(x)) for x in args["pull"]))
        if args.get("brand"):
            a.append("--brand=" + args["brand"])
        if args.get("fins") is False:
            a.append("--no-fins")
        return _studio3d(*a, timeout=420)
    if name in ("find_models", "find_import"):
        keep = ("query", "page", "sort") if name == "find_models" else ("model", "file", "download", "inside")
        return _studio3d("find", "search" if name == "find_models" else "import", "--out", APP_OUT,
                         "--json", json.dumps({k: args[k] for k in keep if args.get(k)}))
    if name == "easy_open":
        return _studio3d("easy", "open", args["dir"])
    if name == "easy_printer":
        if args.get("action") == "discover":
            return _studio3d("easy", "discover")
        if not args.get("name"):
            return _studio3d("easy", "printers")
        a = ["easy", args.get("action", "status"), args["name"]]
        if args.get("value"):
            a.append("--value=" + args["value"])
        if args.get("save"):
            a += ["--save", args["save"]]
        return _studio3d(*a, timeout=150)
    if name == "spools_list":
        note = _spools("sync", {}) if args.get("refresh") else None
        out = _spools("list", {k: args[k] for k in ("material", "need_g") if args.get(k) is not None})
        return json.dumps({**out, **({"refresh": note} if note else {})}, indent=1)
    if name == "spools_save":
        return json.dumps(_spools("update" if args.get("spool") else "adopt" if args.get("slot") else "add", args))
    if name == "spools_place":
        return json.dumps(_spools("place" if args.get("slot") else "take-out", args))
    if name == "spools_log":
        ev = {"weighed": "weigh", "used": "use", "dried": "dried", "archived": "archive", "restored": "restore"}[args["event"]]
        return json.dumps(_spools(ev, {k: v for k, v in args.items() if k != "event"}))
    if name == "spools_print_done":
        return json.dumps(_spools("use-file", args))
    if name == "easy_set_filament":
        return _studio3d("easy", "set-filament", args["name"], "--slot", f"{int(args['unit'])},{int(args['slot'])}",
                         "--material", args["material"], "--value=" + args["color"])
    if name == "easy_request_print":
        a = ["easy", "request-print", args["dir"], "--printer", args["name"]]
        if args.get("slot") is not None:
            a += ["--slot", f"{int(args.get('unit') or 0)},{int(args['slot'])}"]
        return _studio3d(*a)
    if name == "design_tools":
        a = ["tools", "list", args.get("query") or ""]
        return _studio3d(*a, *(["--group", args["group"]] if args.get("group") else []))
    if name == "design_tool_details":
        return _studio3d("tools", "show", args["id"])
    if name == "design_make":
        a = ["tools", "make", *([args["tool"]] if args.get("tool") else []), "--params", "-",
             "--out", os.path.join(APP_OUT, "_designs"), "--uploads", os.path.join(APP_OUT, "_uploads")]
        for k in ("name", "change"):
            if args.get(k):
                a.append(f"--{k}={args[k]}")
        text = _studio3d(*a, stdin=json.dumps(args.get("params") or {}), timeout=300)
        r = json.loads(text)
        if not r.get("ok"):
            raise RuntimeError(r.get("error", "failed"))
        out = [{"type": "text", "text": text}]
        for k, kind in (("preview", "image/png"), ("photo", "image/jpeg")):
            if (r.get("files") or {}).get(k):
                with open(os.path.join(r["dir"], r["files"][k]), "rb") as f:
                    out.append({"type": "image", "data": base64.b64encode(f.read()).decode(), "mimeType": kind})
        return out
    if name == "template_guide":
        return json.loads(_studio3d("templates", "guide"))["guide"]
    if name == "template_save":
        r = json.loads(_studio3d("templates", "save", "--uploads", os.path.join(APP_OUT, "_uploads"), stdin=json.dumps(args), timeout=120))
        if not r.get("ok"):
            raise RuntimeError(r.get("error", "failed"))
        pic = r.pop("picture", None)
        out = [{"type": "text", "text": json.dumps(r)}]
        if pic:
            with open(pic, "rb") as f:
                out.append({"type": "image", "data": base64.b64encode(f.read()).decode(), "mimeType": "image/webp"})
        return out
    if name == "maker_tools":
        return json.dumps([json.loads(_studio3d("maker", "tools")), json.loads(_studio3d("maker", "status"))])
    if name == "maker_attach":
        return _studio3d("maker", "attach", os.path.abspath(os.path.expanduser(args["file"])), "--out", APP_OUT)
    if name == "maker_use":
        r = json.loads(_studio3d("maker", "use", args["tool"], "--project", args["project"], "--out", APP_OUT,
                                 stdin=json.dumps(args["inputs"]), timeout=1000))
        if not r.get("ok"):
            raise RuntimeError(r.get("error", "failed"))
        return [{"type": "image", "data": b["source"]["data"], "mimeType": b["source"]["media_type"]}
                if b["type"] == "image" else b for b in r["content"]]
    raise ValueError(f"unknown tool {name!r}")


# ---------------------------------------------------------------- resources

def list_resources() -> list[dict]:
    res = []
    for s in list_skills():
        res.append({"uri": f"skill://{s['id']}", "name": s["name"], "description": s["description"], "mimeType": "text/markdown"})
    for a in list_agents():
        res.append({"uri": f"agent://{a['id']}", "name": a["name"], "description": a["description"], "mimeType": "text/markdown"})
    return res


def read_resource(uri: str) -> str:
    if uri.startswith("skill://"):
        return load_skill(uri[len("skill://"):])
    if uri.startswith("agent://"):
        return load_agent(uri[len("agent://"):])
    raise FileNotFoundError(uri)


# ---------------------------------------------------------------- JSON-RPC loop

def _reply(rid, result=None, error=None) -> dict:
    return {"jsonrpc": "2.0", "id": rid, **({"error": error} if error is not None else {"result": result})}


def handle(req: dict) -> dict | None:
    """Answer one JSON-RPC message. None means nothing should be sent back. Used by stdio and by the app's /mcp."""
    method, rid = req.get("method"), req.get("id")
    try:
        if method == "initialize":
            asked = (req.get("params") or {}).get("protocolVersion")
            return _reply(rid, {
                "protocolVersion": asked if asked in PROTOCOLS else PROTOCOL,
                "capabilities": {"tools": {}, "resources": {}},
                "serverInfo": {"name": "3d-studio-registry", "version": "0.4.2"},
                "instructions": (
                    "3d-studio on-demand registry + pipeline. The /model3d and /grill-me skills are native; "
                    "everything else loads here to keep always-on cost ~0. Pull capabilities just-in-time: "
                    "list_skills/load_skill for reference knowledge (print-readiness rules, cad-authoring DSL "
                    "guide, 3d-modeling foundations, printer-setup); list_agents/load_agent to get a specialist's "
                    "system prompt, then spawn it with your Task/Agent tool. studio3d_reference/styles/subjects "
                    "give the packaged design grounding for authoring by proportion. studio3d_kb grounds the "
                    "author in DFAM/CSG rules; studio3d_build runs the full local CSG pipeline (build→validate→"
                    "real-slice→export+certificate); studio3d_validate checks any mesh; studio3d_muse benchmarks. "
                    "To find an existing model use find_models, then find_import. "
                    "For Bambu printing use easy_prepare (any model + a plain goal), then easy_open; "
                    "easy_printer reads a saved printer. spools_* track the person's filament: check spools_list "
                    "before choosing a material or starting a big print. maker_tools and maker_use are the app chat's "
                    "modelling tools. design_tools finds ready-made generators (signs, boxes, charms, toys, model "
                    "changes): try it first when someone wants a common object, then design_make."
                ),
            })
        elif method in ("notifications/initialized", "initialized"):
            return None  # notification, no response
        elif method == "tools/list":
            return _reply(rid, {"tools": TOOLS})
        elif method == "tools/call":
            params = req.get("params", {})
            got = call_tool(params.get("name"), params.get("arguments", {}) or {})
            return _reply(rid, {"content": got if isinstance(got, list) else [{"type": "text", "text": got}]})
        elif method == "resources/list":
            return _reply(rid, {"resources": list_resources()})
        elif method == "resources/read":
            uri = req.get("params", {}).get("uri", "")
            return _reply(rid, {"contents": [{"uri": uri, "mimeType": "text/markdown", "text": read_resource(uri)}]})
        elif method == "ping":
            return _reply(rid, {})
        else:
            if rid is not None:
                return _reply(rid, error={"code": -32601, "message": f"method not found: {method}"})
        return None
    except Exception as e:
        log("error handling", method, ":", e)
        return None if rid is None else _reply(rid, error={"code": -32000, "message": f"{type(e).__name__}: {e}"})


def main():
    log(f"starting; registry root={ROOT}")
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except Exception as e:
            log("bad json:", e)
            continue
        reply = handle(req)
        if reply is not None:
            sys.stdout.write(json.dumps(reply) + "\n")
            sys.stdout.flush()


if __name__ == "__main__":
    main()
