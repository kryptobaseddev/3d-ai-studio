"""What Claude can do in a chat. The app's chat and the MCP server share these definitions."""
from __future__ import annotations

import base64
import contextlib
import hashlib
import json
import os
import re
import secrets
import shutil
import tempfile
import time

from .. import journal, kb, keep, know, origin, rust
from ..app import people
from ..easy import about, colors, pipeline, settings
from ..sandbox import run_script_text
from ..spec import slugify
from . import asks, engines, extras, incoming, keys, measure, meshy, shape, shop

CURRENT = "current-model.stl"      # what Blender finds in the exchange folder
PHOTOS = (".jpg", ".jpeg", ".png", ".webp", ".gif", ".heic", ".heif")
NUM = {"type": "number"}
STR = {"type": "string"}
KINDS = ("number", "integer", "text", "choice", "bool", "color")


def as_params(sliders) -> list[dict]:
    """A script's settings the way the design tools describe theirs, so one form shows both."""
    out = []
    for s in sliders:
        kind = s.get("type", "number")
        p = {"name": s["key"], "label": s["label"], "type": kind, "default": s["value"], "advanced": bool(s.get("advanced"))}
        if kind in ("number", "integer"):
            p |= {"min": s.get("min"), "max": s.get("max"), "unit": s.get("unit", "mm"),
                  "step": 1 if kind == "integer" or (s.get("max") or 0) - (s.get("min") or 0) >= 20 else 0.1}
        if kind == "choice":
            p["choices"] = s.get("choices") or []
        out.append(p)
    return out


def _read(s: dict, value):
    """One setting's new value, or a sentence about what is wrong with it."""
    from ..templates import _param
    if s.get("type", "number") in ("number", "integer") and (isinstance(value, bool) or not isinstance(value, (int, float))):
        raise ValueError(f"{s['label']} needs a number")
    return _param(as_params([s])[0]).read(value)


def _tool(name, description, props, required=()):
    return {"name": name, "description": description,
            "input_schema": {"type": "object", "properties": props, "required": list(required),
                             "additionalProperties": False}}


TOPICS = ("patterns", "deform", "curves", "remesh", "scene", "stdlib", "limits")
SLIDERS = {"type": "array", "maxItems": 24, "description": "what a person can change without you: the few that matter most first. "
           "Derive every other size from them in the script, so any mix in range still works. A size needs min and max; "
           "words, a choice (with choices) or a switch need type",
           "items": {"type": "object", "additionalProperties": False,
                     "properties": {"key": {**STR, "pattern": "^[a-z][a-z0-9_]{0,30}$"}, "label": {**STR, "description": "plain words, like 'Hook width'"},
                                    "type": {"type": "string", "enum": list(KINDS)},
                                    "value": {"type": ["number", "string", "boolean"]}, "min": NUM, "max": NUM, "unit": STR,
                                    "choices": {"type": "array", "items": STR, "minItems": 2, "maxItems": 40},
                                    "advanced": {"type": "boolean", "description": "true tucks it under More choices"}},
                     "required": ["key", "label", "value"]}}
TOOLS = [
    _tool("build_model", "Build a new version of the model from a studio3d script. Returns four views and a print check. "
          "Look at the views and compare them with what was asked before you reply. Use this for anything with straight "
          "sides, holes, fits or measurements, and for simple figures.",
          {"name": {**STR, "description": "short name, like 'desk hook'"},
           "script": {**STR, "description": "defines build() returning a Solid. Read adjustable sizes from P, e.g. P['width']"},
           "sliders": SLIDERS,
           "pieces": {"type": "integer", "minimum": 1, "description": "separate parts on purpose; default 1"}},
          ["name", "script"]),
    _tool("shape_model", "Build or change an organic, soft or freeform shape with a script for Sculta or Blender. Free, no window, nothing opens on the "
          "person's screen. Sculta is always there and answers in about a second: blends that flow together, bends, twists, noise, remeshing, gears, "
          "threads. Blender is for what Sculta can't do: sculpt brushes, cloth and soft folds, geometry like skin and "
          "displacement, and big or broken meshes over 200,000 faces. Read `modelling_guide` for the engine once before your first script. "
          "Returns four views and a print check, like build_model.",
          {"engine": {"type": "string", "enum": ["sculta", "blender"]}, "name": {**STR, "description": "short name, like 'garden frog'"},
           "script": {**STR, "description": "millimeters, Z up. Settings are variables in Sculta and P['key'] in Blender"},
           "change_current": {"type": "boolean", "description": "true to work on the current model: load(\"current.stl\") in Sculta, the object `current` in Blender"},
           "sliders": {"type": "array", "items": {"type": "object"}, "description": "settings, written as in build_model"},
           "pieces": {"type": "integer", "minimum": 1, "description": "separate parts on purpose; default 1"}},
          ["engine", "name", "script"]),
    _tool("modelling_guide", "How to write scripts for shape_model: the language, what is allowed, and a working example. For Sculta, a topic goes deeper.",
          {"engine": {"type": "string", "enum": ["sculta", "blender"]}, "topic": {"type": "string", "enum": list(TOPICS)}}, ["engine"]),
    _tool("set_sliders", "Rebuild the current model with new values for its settings, keeping its script.",
          {"values": {"type": "object"}}, ["values"]),
    _tool("open_model", "Make something the person already has the current model, to change it: a print, a finished design, a template, a file "
          "or an earlier version. Returns its settings, and its script if it has one, so you can change those instead of starting over. "
          "`adjustable` false means it is only a shape, and says why: tell the person that plainly. Without `source` it describes the "
          "current model.",
          {"source": {**STR, "description": "print:JOB, design:NAME, template:ID, file:UPLOAD or version:NUMBER"}}),
    _tool("measure_model", "Read the sizes off the current model: flat faces and their heights, round holes and posts with diameter and place, "
          "and its outline at a height. Use it to rebuild a plain 3D file as a script with settings, or to answer 'how wide is this'.",
          {"slice_at_mm": {**NUM, "description": "height above the bed for the outline; default is the middle"}}),
    _tool("compare_model", "How closely the current model matches an earlier version, usually the plain file you are rebuilding. Gives the share "
          "that overlaps and where it differs. Aim for 98 or more, and tell the person the result.",
          {"version": {"type": "integer"}}, ["version"]),
    _tool("use_file", "Make an attached 3D file (or one model out of an attached zip) the current model, or a file Blender exported into this chat's folder. "
          "Repairs it if needed. Returns four views and a print check.",
          {"file": {**STR, "description": "attachment id, or the exported file's name"},
           "inside": {**STR, "description": "for an attached zip: which model in it"},
           "longest_mm": {**NUM, "description": "scale so the longest side is this; leave out to keep its size"}}, ["file"]),
    _tool("sculpt", "Make an organic shape (person, animal, character, plant) with Meshy, from an attached photo or from words. "
          "Spends the person's Meshy credits, so they are asked first. Only when a script can't do it well.",
          {"attachment": {**STR, "description": "photo id"}, "words": {**STR, "description": "used when there is no photo"},
           "longest_mm": {**NUM, "description": "how big to print it"},
           "task": {**STR, "description": "continue a task already paid for"}}, ["longest_mm"]),
    _tool("make_picture", "Make a picture of an idea with Meshy, for the person to approve before it becomes a model. Spends a few Meshy credits, so they "
          "are asked first. Give `start` to change an earlier picture or a photo. Returns the picture and its id, which sculpt takes.",
          {"words": {**STR, "description": "what it shows. Ask for one whole object, front three-quarter view, plain background, sturdy shapes with no thin or floating parts"},
           "start": {**STR, "description": "id of a picture or photo to change"},
           "task": {**STR, "description": "continue a task already paid for"}}, ["words"]),
    _tool("resize_model", "Scale the current model so its longest side is this many mm. For scripts, prefer sliders.",
          {"longest_mm": NUM}, ["longest_mm"]),
    _tool("look_up", "Search what is known about printing and modeling: which filament for what, what each setting does and which advice holds up, wall sizes, clearances for fits, script recipes and fixes.",
          {"question": STR}, ["question"]),
    _tool("extra_tools", "List what a connected extra can do, with inputs and cost: Meshy's other tools, or the person's own open Blender window. "
          "To model in Blender without their window, use shape_model.",
          {"service": {"type": "string", "enum": ["meshy", "blender"]}}, ["service"]),
    _tool("use_extra", "Use one tool from extra_tools. Paid ones, and the first use of their open Blender, ask the person first.",
          {"service": {"type": "string", "enum": ["meshy", "blender"]}, "tool": STR, "inputs": {"type": "object"}},
          ["service", "tool", "inputs"]),
    _tool("get_ready_to_print", "Turn the current model the best way up, add supports, pick settings and slice it. Never prints. "
          "A model with several colors is printed in them, each from its own slot; `colors` and `color_cost` say which, and what they add. "
          "Models that fail the print check are refused unless the person says to carry on.",
          {"printer": {"type": "string", "enum": sorted(settings.PRINTERS)},
           "material": {"type": "string", "enum": sorted(settings.MATERIALS)},
           "goal": {"type": "string", "enum": list(settings.GOALS)},
           "brand": {**STR, "description": "filament maker, if known"},
           "pull": {"type": "array", "items": NUM, "minItems": 3, "maxItems": 3,
                    "description": "direction of the main force on the model, if it carries load"},
           "fins": {"type": "boolean", "description": "false leaves out the snap-off supports"},
           "one_color": {"type": "boolean", "description": "true prints a model with several colors in just one"},
           "changes": shop.CHANGES,
           "saved": {**STR, "description": "name of saved settings to start from; they bring their own goal and brand"}},
          ["printer", "material", "goal"]),
    *shop.TOOLS,
]


SCULTA_GUIDE = """Millimeters are already set: don't call units(). Every named part whose name has no leading _ is printed, so join them with add() or
smooth_add(), or start helpers with _. Round things have 32 flat sides unless you say segs=96. smooth_add(b, at=, k=) is the way to make a
body flow into a head or a handle into a cup; a smaller voxel_size keeps more detail. In bad meshes, use remesh() before cutting.
Example: _body = sphere(20, segs=64) | scale(1.35, 1, 0.85)
duck = _body | smooth_add(sphere(12), at=(18, 0, 24), k=8) | smooth_add(sphere(5), at=(31, 0, 22), k=3)
Topics to read when needed: """ + ", ".join(TOPICS) + "\n\n"
BLENDER_GUIDE = """Blender's Python, with no window. 1 unit is 1 mm, Z up, the scene starts empty. Ready to use: bpy, bmesh, math, mathutils, Vector, np, random,
P (the settings) and `current` (with change_current). print() comes back to you. Everything visible at the end is taken as it looks with its
modifiers, and joined into one solid; hide helpers with hide_render = True. Overlap parts by a millimeter, and finish soft shapes with a
voxel Remesh (voxel_size 0.4 to 1) so they are solid. bpy.ops works for object, mesh, curve, sculpt, transform, mball, node, cloth and paint.
Files, rendering, preferences, add-ons, other modules and getattr are off. No sculpt strokes from a mouse: use modifiers, bmesh, metaballs, or
move vertices with np. For cloth, step the frames with bpy.context.scene.frame_set.
Example:
bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=P['size'] / 2)
body = bpy.context.object
tex = bpy.data.textures.new('bumps', 'CLOUDS'); tex.noise_scale = 8
d = body.modifiers.new('bumps', 'DISPLACE'); d.texture = tex; d.strength = 3
r = body.modifiers.new('solid', 'REMESH'); r.mode = 'VOXEL'; r.voxel_size = 0.6
"""


def modelling_guide(engine: str, topic: str | None = None) -> str:
    if engine == "sculta":
        return engines.sculta_guide(topic) if topic else SCULTA_GUIDE + engines.sculta_guide()
    return BLENDER_GUIDE if engines.ready("blender") else \
        "Blender isn't set up yet. Your first shape_model call with it asks the person, and then the app sets it up by itself.\n\n" + BLENDER_GUIDE


def _fits(given, schema: dict) -> None:
    import jsonschema
    try:
        jsonschema.validate(given, schema)
    except jsonschema.ValidationError as e:
        raise ValueError(f"bad input at {'/'.join(map(str, e.path)) or 'top level'}: {e.message}"[:500]) from None


def attach(root: str, name: str, data: bytes) -> dict:
    """Store a photo (shrunk, turned upright, location data removed) or a 3D file."""
    if rust.on() and not name.lower().endswith((".heic", ".heif")):           # no free reader of these for Rust yet
        with tempfile.NamedTemporaryFile() as f:
            f.write(data)
            f.flush()
            return rust.ask("chat.attach", {"root": root, "name": name, "path": f.name})
    ext = os.path.splitext(name.lower())[1]
    d = os.path.join(root, "_attached")
    os.makedirs(d, exist_ok=True)
    aid = secrets.token_hex(6)
    label = re.sub(r"[^\w .()-]", "_", os.path.basename(name))[:80]
    if ext in PHOTOS:
        import io
        from PIL import Image, ImageOps
        if ext in (".heic", ".heif"):
            try:
                from pillow_heif import register_heif_opener
                register_heif_opener()
            except ImportError:
                raise ValueError("this computer can't read HEIC photos; save it as JPEG first") from None
        try:
            im = Image.open(io.BytesIO(data))
            im.draft("RGB", (1568, 1568))
            im = ImageOps.exif_transpose(im).convert("RGBA")
        except Image.DecompressionBombError:
            raise ValueError("that picture is too large; save a smaller copy first") from None
        except Exception:
            raise ValueError("that picture couldn't be opened") from None
        im.thumbnail((1568, 1568))
        flat = Image.new("RGB", im.size, "white")
        flat.paste(im, mask=im.getchannel("A"))
        flat.save(os.path.join(d, aid + ".jpg"), quality=90)
        return {"attachment": aid, "kind": "photo", "name": label}
    if ext not in (*shape.EXTS, ".zip"):
        raise ValueError("Add a photo, or a model as STL, 3MF, OBJ, PLY, GLB or a zip of them.")
    return incoming.take(root, label, data)


def attachment(root: str, aid: str, inside: str | None = None) -> str:
    if model := incoming.read(root, aid):
        return incoming.path(root, model, inside)
    d = os.path.join(root, "_attached")
    if re.fullmatch(r"[0-9a-f]{12}", aid or "") and os.path.isdir(d):
        for n in os.listdir(d):
            if n.startswith(aid + "."):
                return os.path.join(d, n)
    raise ValueError(f"no attachment {aid!r}")


def seen(work, data: bytes, ext: str) -> str:
    """Keep a picture with the chat. Returns its address, the same one for the same picture."""
    name = f"seen/{hashlib.sha256(data).hexdigest()[:40]}.{ext}"
    path = os.path.join(work.dir, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if not os.path.exists(path):
        with open(path, "wb") as f:
            f.write(data)
    return f"/api/maker/file?chat={work.chat}&name={name}"


def picture(path: str) -> dict:
    with open(path, "rb") as f:
        b = base64.b64encode(f.read()).decode()
    return {"type": "image", "source": {"type": "base64",
            "media_type": "image/png" if path.endswith(".png") else "image/jpeg", "data": b}}


class Work:
    """One chat's folder of versions, and the tools that act on it. In Rust (rust/chat) when that is there: then this only starts a
    tool, passes on what happens, and says what the person may do meanwhile."""

    def __init__(self, root: str, chat: str, out: str, emit=lambda **e: None, stopped=lambda: False,
                 lock=None, wait_for_yes: bool = True, may_spend=lambda: False,
                 may=lambda: frozenset(people.RIGHTS)):
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,47}", chat or ""):
            raise ValueError("unknown chat")
        self.root, self.chat, self.out = os.path.abspath(root), chat, out
        self.dir = os.path.join(self.root, chat)
        self.emit, self.stopped, self.wait = emit, stopped, wait_for_yes
        self.lock = lock or contextlib.nullcontext()
        self.may = may                                   # the rights of the person it works for, see app/people.py
        self.may_spend, self.spent = may_spend, []       # an agent the person lets spend credits without asking each time
        self._hand: int | None = None                    # while a person moves a setting: the version they started from
        os.makedirs(self.dir, exist_ok=True)

    # ---- in Rust

    def desk(self) -> dict:
        from ..easy import fins
        node, script, names = fins.places()
        return {"root": self.root, "chat": self.chat, "out": os.path.abspath(self.out), "me": people.person.get(), "home": journal.home.get() or "main",
                "fins": {"node": node, "script": script, "names": names}}

    def go(self, **what):
        """Starts it, and gives back its result once everything that happened on the way was passed on."""
        may = lambda: {"may": sorted(self.may()), "spend": bool(self.may_spend())}      # noqa: E731
        run = rust.ask("chat.start", {"desk": self.desk(), "wait": self.wait, **what, **may()})
        while True:
            e = rust.ask("chat.next", {"id": run, "seconds": 0.5, "stopped": bool(self.stopped()), **may()})
            if e and e["type"] == "result":
                return e
            if e:
                self.emit(**e)

    def _step(self, tool: str, inputs: dict):
        r = self.go(tool=tool, inputs=inputs)
        self.spent += r["spent"]
        if r.get("ask"):
            raise asks.NeedsYes(r["ask"])
        if "kind" in r:
            raise rust.error(r["kind"], r["why"])
        return r["value"]

    # ---- versions

    def versions(self) -> list[int]:
        return sorted(int(n[1:]) for n in os.listdir(self.dir) if re.fullmatch(r"v\d+", n)
                      and os.path.exists(os.path.join(self.dir, n, "info.json")))

    def info(self, version: int | None = None) -> dict:
        vs = self.versions()
        if not vs or (version is not None and version not in vs):
            raise ValueError("there is no model yet" if not vs else f"there is no version {version}")
        with open(os.path.join(self.dir, f"v{version or vs[-1]}", "info.json"), encoding="utf-8") as f:
            return json.load(f)

    def path(self, info: dict, name: str = "model.stl") -> str:
        return os.path.join(self.dir, f"v{info['version']}", name)

    def _keep(self, mesh, name: str, how: str, pieces: int = 1, notes=(), script: str | None = None, sliders=(), files: dict | None = None, **more) -> dict:
        """`files` are ready-made ones to use in place of the plain ones, such as those with colors."""
        shape.on_bed(mesh)
        v = (self.versions() or [0])[-1] + 1
        folder = os.path.join(self.dir, f"v{v}")
        shape.save(mesh, folder)
        for n, src in (files or {}).items():
            shutil.copyfile(src, os.path.join(folder, n))
        if start := more.pop("start", None):
            shutil.copyfile(start, os.path.join(folder, "start.stl"))
        if script:
            with open(os.path.join(folder, "script.py"), "w", encoding="utf-8") as f:
                f.write(script)
        bed = max((p["bed"] for p in settings.PRINTERS.values()), key=lambda b: b[0] * b[1] * b[2])
        check = shape.check(mesh, bed, pieces=pieces)
        if "opened" not in more and v > 1 and (was := self.info().get("opened")):
            more["opened"] = was                               # which print or design this chat is working on
        if self._hand:
            more["by_hand"] = self._hand
        info = {"version": v, "name": name[:60], "how": how, "pieces": pieces, "notes": [n for n in notes if n],
                "sliders": list(sliders), "check": check, **more}
        keep.write_json(os.path.join(folder, "info.json"), info, indent=2)
        self.emit(type="model", **self.card(info))
        return info

    def card(self, info: dict) -> dict:
        """A version as the page shows it. `upload` is only there once it has passed the print check."""
        if rust.on():
            return rust.ask("chat.card", {"desk": self.desk(), "info": info})
        c, f = info["check"], f"/api/maker/file?chat={self.chat}&name=v{info['version']}/"
        checks = [p.split(": ", 1)[-1] for p in c["problems"] + c["warnings"]] + info["notes"]
        return {"version": info["version"], "name": info["name"], "preview": f + "preview.png", "stl": f + "model.stl",
                "glb": f + "model.glb", "color_3mf": f + "color.3mf" if info.get("colors", 1) > 1 else None, "size_mm": c["size_mm"], "ready": c["ready"], "checks": checks,
                "upload": self._upload(info) if c["ready"] else None, "by_hand": info.get("by_hand"),
                "adjustable": self._adjustable(info), "params": self.params(info)}

    def _adjustable(self, info: dict) -> dict:
        why = origin.why_not(origin.of_folder(os.path.dirname(self.path(info))), info["how"])
        return {"yes": why is None, "why": why}

    def params(self, info: dict) -> list[dict]:
        """Every setting a person can change on this version, with its value now."""
        if rust.on():
            return rust.ask("chat.params", {"desk": self.desk(), "info": info})
        if d := info.get("design"):
            from ..tools import core
            t = core.every().get(d["tool"])
            return [{**p.public(), "value": d["params"].get(p.name)} for p in t.params if p.type not in core.FILES] if t else []
        return [{**p, "value": p["default"]} for p in as_params(info["sliders"])]

    def _upload(self, info: dict) -> str:
        """Hand the model to the app's shared print screen, with its colors if it has several."""
        if rust.on():
            return rust.ask("chat.upload", {"desk": self.desk(), "info": info})
        d = os.path.join(self.out, "_uploads")
        os.makedirs(d, exist_ok=True)
        name = f"{slugify(info['name']) or 'model'}-{self.chat[:6]}-v{info['version']}.stl"
        colored = self.path(info, "color.3mf")
        if info.get("colors", 1) > 1 and colors.several(colored):
            name = name[:-3] + "3mf"
            shutil.copyfile(colored, os.path.join(d, name))
        else:
            shutil.copyfile(self.path(info), os.path.join(d, name))
        if pipeline.is_laid_out(self.path(info)):
            pipeline.keep_as_laid(os.path.join(d, name))
        origin.note(os.path.join(d, name), origin.of_folder(os.path.dirname(self.path(info))))
        return name

    def _show(self, info: dict) -> list[dict]:
        seen = {k: v for k, v in info.items() if k not in ("sliders", "design")}
        seen["file"] = self.path(info)
        colored = [picture(self.path(info, "preview.png"))] if info.get("colors", 1) > 1 else []        # the four views have none
        return [{"type": "text", "text": json.dumps(seen)}, picture(self.path(info, "views.png")), *colored]

    # ---- tools

    def run(self, name: str, args: dict) -> list[dict]:
        if rust.on():
            return self._step(name, args)
        t = next((t for t in TOOLS if t["name"] == name), None)
        if not t:
            raise ValueError(f"no tool called {name}")
        _fits(args, t["input_schema"])
        if right := shop.needs(name, args):
            people.need(self.may(), right)
        r = shop.RUN[name](self, **args) if name in shop.RUN else getattr(self, "_" + name)(**args)
        return r if isinstance(r, list) else [{"type": "text", "text": json.dumps(r)}]

    def _yes(self, text: str, what: str, cost: str | None = None, once: bool = True, **show) -> None:
        """Return only when the person said yes. In a chat this waits; over MCP it raises NeedsYes."""
        if cost:
            people.need(self.may(), "credits")
        if cost and self.may_spend():
            self.spent.append(cost)
            return
        while True:
            try:
                asks.raise_or_use(self.root, self.chat, text, what, cost, once)
                return
            except asks.NeedsYes as e:
                if not self.wait:
                    raise
                aid = e.ask["id"]
                self.emit(type="ask", ask=aid, text=text, cost=cost, **show)
            while (st := asks.state(self.root, aid)) == "waiting":
                if self.stopped():
                    asks.answer(self.root, aid, False)
                    st = "no"
                    break
                time.sleep(0.2)
            self.emit(type="answered", ask=aid, yes=st == "yes")
            if st != "yes":
                raise PermissionError("The question expired without an answer." if st == "expired" else
                                      "The person said no. Don't ask again; suggest another way.")

    def _build_model(self, name, script, sliders=(), pieces=1):
        self.emit(type="working", text=f"Building {name}")
        for s in sliders:
            s["value"] = _read(s, s["value"])
        if len({s["key"] for s in sliders}) < len(sliders):
            raise ValueError("two settings have the same key")
        mesh = run_script_text(script, timeout=90, cpu_seconds=80, params={s["key"]: s["value"] for s in sliders})
        return self._show(self._keep(mesh, name, "script", pieces, script=script, sliders=sliders))

    def _run_script(self, made: dict):
        """A script to a mesh, in the engine it was written for."""
        params = {s["key"]: s["value"] for s in made["sliders"]}
        if not made.get("engine"):
            return run_script_text(made["script"], timeout=90, cpu_seconds=80, params=params), None, {}
        parts, said = engines.run(made["engine"], made["script"], params, made.get("start"))
        if not parts:
            raise ValueError("the script ran but left no solid to print" + (f". It printed: {said[:500]}" if said else ""))
        mesh, note = shape.join(parts, made["pieces"])
        return mesh, note, {k: v for k, v in (("engine", made["engine"]), ("start", made.get("start")), ("printed", said.strip()[:3000])) if v}

    def _shape_model(self, engine, name, script, change_current=False, sliders=(), pieces=1):
        self.emit(type="working", text=f"Shaping {name} in {engines.NAMES[engine]}")
        _fits(list(sliders), SLIDERS)
        for s in sliders:
            s["value"] = _read(s, s["value"])
        if len({s["key"] for s in sliders}) < len(sliders):
            raise ValueError("two settings have the same key")
        if engine == "blender" and not engines.ready("blender") and engines.blender_kind():
            people.need(self.may(), "admin")
            self._yes("Set up Blender on the computer running this app? It downloads about 430 MB and takes 1 GB. It works by itself, with no window.",
                      "set up blender")
            self.emit(type="working", text="Setting up Blender. This takes a few minutes")
            engines.set_up_blender(wait=True)
            if not engines.ready("blender"):
                raise RuntimeError(engines.status()["text"] or "Blender couldn't be set up")
            self.emit(type="working", text=f"Shaping {name} in Blender")
        start = self.path(self.info()) if change_current else None
        made = {"script": script, "sliders": list(sliders), "pieces": pieces, "engine": engine, "start": start}
        mesh, note, more = self._run_script(made)
        return self._show(self._keep(mesh, name, "script", pieces, [note], script=script, sliders=sliders, **more))

    def _modelling_guide(self, engine, topic=None):
        return [{"type": "text", "text": modelling_guide(engine, topic)}]

    def _set_sliders(self, values):
        return self._show(self.adjust(values))

    def adjust(self, values: dict) -> dict:
        if rust.on():
            return self._step("=adjust", {"values": values})
        now = self.info()
        known = {p["name"] for p in self.params(now)}
        if not known:
            raise ValueError(self._adjustable(now)["why"] or "this model has no settings")
        if extra := sorted(set(values) - known):
            raise ValueError(f"there is no setting called {extra[0]!r}; there are {', '.join(sorted(known))}")
        if now.get("design"):
            return shop.remake(self, now, values)
        sliders = [{**s, "value": _read(s, values[s["key"]])} if s["key"] in values else s for s in now["sliders"]]
        made = {**origin.of_folder(os.path.dirname(self.path(now))), "sliders": sliders}
        mesh, note, more = self._run_script(made)
        return self._keep(mesh, now["name"], "sliders", now["pieces"], [note], script=made["script"], sliders=sliders, **more)

    def _import(self, path: str, name: str, how: str, longest_mm=None, fuse=False):
        mesh = shape.load(path)
        if longest_mm:
            shape.resize(mesh, longest_mm)
        mesh, n1 = shape.make_solid(mesh)
        n2 = None
        if fuse:
            mesh, n2 = shape.one_piece(mesh)
        pieces = 1 if fuse else max(1, int(mesh.body_count))
        notes = [n1, n2]
        if max(mesh.extents) < 5:
            notes.append("This is tiny. It was probably saved in meters or inches: ask how big it should be, then resize.")
        return self._show(self._keep(mesh, name, how, pieces, notes))

    def by_hand(self, values: dict) -> dict:
        """The person moved a setting. While they keep moving, only the newest two of these versions are kept.
        ``by_hand`` is the version they started from."""
        if rust.on():
            return self._step("=by_hand", {"values": values})
        before = self.info()
        self._hand = before.get("by_hand") or before["version"]
        try:
            info = self.adjust(values)
        finally:
            self._hand = None
        if before.get("by_hand"):
            older = [v for v in self.versions() if v < before["version"]]
            if older and self.info(older[-1]).get("by_hand"):
                shutil.rmtree(os.path.dirname(self.path({"version": older[-1]})), ignore_errors=True)
        return info

    def open(self, source: str, params: dict | None = None) -> dict:
        """Bring in something the person already has. Its settings or script come along if it has them."""
        if rust.on():
            return self._step("=open", {"source": source, "params": params or {}})
        opened = {"from": source}
        kind, _, name = source.partition(":")
        if kind == "version":
            if not name.isdigit():
                raise ValueError("give the number of the version")
            old = self.info(int(name))
            made, path, name, how = origin.of_folder(os.path.dirname(self.path(old))), self.path(old), old["name"], old["how"]
            opened = old.get("opened")
        elif kind == "template":
            from .. import tools as T
            made, path, name, how = {"design": {"tool": T.get(name).id, "params": params or {}}}, None, None, "design"
        else:
            try:
                made, path, name = origin.locate(self.out, source)
            except FileNotFoundError:
                from ..tools import core
                if kind != "design" or name not in core.every():      # a page showing a design's form calls it design:ID too
                    raise
                return self.open(f"template:{name}", params)
            how = "file"
        if made and made.get("design") and origin.why_not(made) is None:
            r = shop.make(self, made["design"]["tool"], {**made["design"]["params"], **(params or {})}, name, opened=opened)
            if "version" not in r:
                raise ValueError("that one gives an answer, not a model")
            return r
        if made and made.get("script") and os.path.exists(made.get("start") or "."):
            mesh, note, more = self._run_script(made)
            return self._keep(mesh, name, "script", made["pieces"], [note], script=made["script"], sliders=made["sliders"], opened=opened, **more)
        mesh, note = shape.make_solid(shape.load(path))
        info = self._keep(mesh, name, how, max(1, int(mesh.body_count)), [note, origin.GONE if made else None], opened=opened)
        if pipeline.is_laid_out(path):
            pipeline.keep_as_laid(self.path(info))
        return info

    def _open_model(self, source=None):
        if source:
            self.emit(type="working", text="Opening the model")
        info = self.open(source) if source else self.info()
        r = self._show(info)
        keep = ("name", "label", "type", "value", "min", "max", "unit", "choices", "help")
        more = {"adjustable": self._adjustable(info)["yes"], "why": self._adjustable(info)["why"],
                "settings": [{k: p[k] for k in keep if p.get(k) not in (None, "")} for p in self.params(info)]}
        if info.get("design"):
            more["change_with"] = f"use_design with id {info['design']['tool']!r} and only the settings that change"
        elif os.path.isfile(self.path(info, "script.py")):
            more["change_with"] = f"set_sliders for its settings, or {'shape_model' if info.get('engine') else 'build_model'} with a changed copy of the script"
            with open(self.path(info, "script.py"), encoding="utf-8") as f:
                more["script"] = f.read()
        r[0]["text"] = json.dumps({**json.loads(r[0]["text"]), **{k: v for k, v in more.items() if v is not None}})
        return r

    def _measure_model(self, slice_at_mm=None):
        now = self.info()
        return {"version": now["version"], **measure.sizes(shape.load(self.path(now)), slice_at_mm)}

    def _compare_model(self, version):
        now = self.info()
        if version == now["version"]:
            raise ValueError("that is the current model; give an earlier version")
        return measure.compare(shape.load(self.path(self.info(version))), shape.load(self.path(now)))

    def _use_file(self, file, longest_mm=None, inside=None):
        self.emit(type="working", text="Opening the 3D file")
        if re.fullmatch(r"[0-9a-f]{12}", file):
            path = attachment(self.root, file, inside)
            if os.path.dirname(path) == os.path.join(os.path.abspath(self.out), "_uploads"):
                return self.use_upload(os.path.basename(path), longest_mm)
        else:
            path = os.path.join(self.dir, "blender", os.path.basename(file))
            if not os.path.isfile(path):
                raise ValueError(f"no file called {os.path.basename(file)} was exported into {self._blender_folder()}")
        return self._import(path, os.path.splitext(os.path.basename(file))[0], "file", longest_mm)

    def use_upload(self, name: str, longest_mm=None) -> list[dict]:
        """A model that was added or found, as the current one, with whose it is."""
        if rust.on():
            return self._step("=use_upload", {"name": name, "longest_mm": longest_mm})
        path = os.path.join(self.out, "_uploads", name)
        r = self._import(path, os.path.splitext(name)[0], "file", longest_mm)
        more = {"source": f"file:{name}", "credit": incoming.credit(self.out, name), "original": incoming.about_3mf(path)}
        r[0]["text"] = json.dumps({**json.loads(r[0]["text"]), **{k: v for k, v in more.items() if v}})
        return r

    def _sculpt(self, longest_mm, attachment=None, words=None, task=None):
        if not 1 <= longest_mm <= 2000:
            raise ValueError("the longest side must be between 1 and 2000 mm")
        if not keys.get("meshy"):
            raise RuntimeError("Meshy isn't connected. Offer a simpler version built with a script, or tell the person "
                               "that Meshy can be added in settings (it needs a paid Meshy plan).")
        if not task:
            photo = None
            if attachment:
                photo = _attachment(self.root, attachment)
                if not photo.endswith(".jpg"):
                    raise ValueError("that attachment is a 3D file; use use_file")
                with open(photo, "rb") as f:
                    what = asks.digest("sculpt", hashlib.sha256(f.read()).hexdigest())
            elif words and words.strip():
                what = asks.digest("sculpt", words)
            else:
                raise ValueError("give a photo or words")
            mine = photo and attachment in self._pictures()
            self._yes("Turn this picture into a 3D shape with Meshy?" if mine else
                      "Make this shape with Meshy?" + (" Your photo is sent to Meshy." if photo else ""), what,
                      cost=self._credits(meshy.CREDITS), **({"picture": f"/api/maker/file?attachment={attachment}"} if photo else {}))
            self.emit(type="working", text="Meshy is sculpting. This takes a few minutes")
            with meshy.paying():
                task = meshy.start(photo, words)
                self.emit(type="task", task=task)            # kept, so a restart can't lose what was paid for
            with open(os.path.join(self.dir, "meshy-tasks.txt"), "a", encoding="utf-8") as f:
                f.write(task + "\n")
        last = [-25]

        def progress(p):
            if p >= last[0] + 25:
                last[0] = p
                self.emit(type="working", text=f"Meshy is sculpting: {p}% done")
        glb = os.path.join(self.dir, f"meshy-{re.sub(r'[^A-Za-z0-9-]', '', task)}.glb")
        try:
            meshy.wait(task, glb, progress, self.stopped)
        except RuntimeError as e:
            raise RuntimeError(f"{e} (task {task})") from None
        self.emit(type="working", text="Making the shape solid enough to print")
        return self._import(glb, (words or "sculpture")[:40], "meshy", longest_mm, fuse=True)

    def _credits(self, n: int) -> str:
        left = meshy.balance()
        return f"{n} Meshy credits" + (f" of the {left} you have" if left is not None else "")

    def _pictures(self) -> list[str]:
        """Ids of the pictures made in this chat."""
        try:
            with open(os.path.join(self.dir, "pictures.txt"), encoding="utf-8") as f:
                return f.read().split()
        except FileNotFoundError:
            return []

    def _make_picture(self, words, start=None, task=None):
        if not keys.get("meshy"):
            raise RuntimeError("Meshy isn't connected, and pictures are made there. Describe the idea in words, or build a simple version "
                               "right away. The person can add Meshy in settings.")
        if not words.strip():
            raise ValueError("say what the picture should show")
        if not task:
            first = _attachment(self.root, start) if start else None
            if first and not first.endswith(".jpg"):
                raise ValueError("that is a 3D file, not a picture")
            theirs = first and start not in self._pictures()
            self._yes(f"{'Change this picture' if first else 'Make a picture'} with Meshy? {words[:200]}" + (" Your photo is sent to Meshy." if theirs else ""),
                      asks.digest("picture", words, start), cost=self._credits(meshy.PICTURE), **({"picture": f"/api/maker/file?attachment={start}"} if first else {}))
            self.emit(type="working", text="Making the picture")
            with meshy.paying():
                task = meshy.start_picture(words, first)
                self.emit(type="task", task=task)
        try:
            data = meshy.wait_picture(task, self.stopped)
        except RuntimeError as e:
            raise RuntimeError(f"{e} (task {task})") from None
        aid = attach(self.root, "picture.png", data)["attachment"]
        with open(os.path.join(self.dir, "pictures.txt"), "a", encoding="utf-8") as f:
            f.write(aid + "\n")
        self.emit(type="picture", url=f"/api/maker/file?attachment={aid}", text=words[:200])
        return [{"type": "text", "text": json.dumps({"picture": aid, "shown_to_the_person": True})}, picture(_attachment(self.root, aid))]

    def _resize_model(self, longest_mm):
        now = self.info()
        mesh = shape.resize(shape.load(self.path(now)), longest_mm)
        return self._show(self._keep(mesh, now["name"], "resized", now["pieces"]))

    def _look_up(self, question):
        return {"rules": kb.search(question, 4)}

    def _blender_folder(self) -> str:
        """This chat's exchange folder, as Blender sees it (it may be outside our container)."""
        d = os.path.join(self.dir, "blender")
        os.makedirs(d, exist_ok=True)
        host = os.environ.get("STUDIO3D_BLENDER_SHARED")
        return os.path.join(host, self.chat, "blender") if host else d

    def _share(self) -> str | None:
        """Put the current model where Blender can open it."""
        if not self.versions():
            return None
        self._blender_folder()
        shape.load(self.path(self.info())).export(os.path.join(self.dir, "blender", CURRENT))
        return f"{self._blender_folder()}/{CURRENT}"

    def _extra_tools(self, service):
        r = {"tools": extras.list_tools(service)}
        if service == "blender":
            r["how"] = (f"Export the finished part as STL, in millimeters, into {self._blender_folder()} and then call use_file "
                        "with its name. Work in a new collection and leave the person's own objects alone.")
            if now := self._share():
                r["how"] += (f" The current model, from a script or Meshy, is {now}, in millimeters and rewritten before every "
                             "call: import it to change it, and export under another name.")
        return r

    def _use_extra(self, service, tool, inputs):
        if not extras.allowed(service, tool):
            raise ValueError(f"{tool} isn't available here")
        if not keys.status()[service]["connected"]:
            raise RuntimeError(f"{service.title()} isn't connected. The person can turn it on in settings.")
        if service == "blender":
            people.need(self.may(), "admin")
            self._yes("Let the assistant work in your open Blender file? Save your work first.", "blender", once=False)
        elif tool not in extras.FREE["meshy"]:
            brief = ", ".join(f"{k}: {str(v)[:60]}" for k, v in inputs.items())
            self._yes(f"Use Meshy's {tool.replace('_', ' ')}? ({brief[:300]})",
                      asks.digest("extra", tool, inputs), cost=f"{extras.COST[tool]} Meshy credits")
        if service == "blender":
            self._share()
        self.emit(type="working", text=f"Working in {service.title()}")
        with meshy.paying() if service == "meshy" and tool not in extras.FREE["meshy"] else contextlib.nullcontext():
            return extras.call(service, tool, inputs)

    def _get_ready_to_print(self, printer, material, goal, pull=None, brand=None, fins=True, changes=None, saved=None, one_color=False):
        now = self.info()
        c = self._fit_to_print(now, printer, material)
        self.emit(type="working", text="Getting it ready to print")
        with self.lock:
            plan = pipeline.prepare(self._copy(now), printer, material, goal, pull=pull, out=self.out,
                                    brand=brand, fins=fins, changes=changes, saved=saved, one_color=one_color,
                                    into=f"{slugify(now['name']) or 'model'}-{self.chat[:6]}")
        if not os.path.exists(os.path.join(plan["dir"], about.FILE)):      # a person's own name for it stays
            about.write(plan["dir"], now["name"])
        return self._made_ready(plan, c, version=now["version"], upload=self._upload(now))

    def _copy(self, info: dict) -> str:
        """The version's file as the rest of the app knows it, so the print can be changed later from any page."""
        return os.path.join(self.out, "_uploads", self._upload(info))

    def _made_ready(self, plan: dict, check: dict | None = None, **more) -> dict:
        self.emit(type="job", job=plan["job"], printer=plan["printer"], material=plan["material"], goal=plan["goal"], **more)
        return {**{k: plan[k] for k in ("job", "printer", "material", "goal", "changes", "size_mm", "notes", "issues", "warnings", "slice")},
                **{k: plan[k] for k in ("colors", "color_cost") if plan.get(k)}, **know.brief(plan.get("advice")), **({"check": check} if check else {})}

    def _fit_to_print(self, now: dict, printer: str, material: str) -> dict:
        c = shape.check(shape.load(self.path(now)), settings.PRINTERS[printer]["bed"], material, now["pieces"])
        if not c["ready"]:
            if any("build volume" in p for p in c["problems"]):
                raise ValueError(f"It doesn't fit the {settings.PRINTERS[printer]['tag']}: {c['size_mm']} mm. Resize or split it.")
            self._yes("This model failed the print check: " + "; ".join(p.split(": ", 1)[-1] for p in c["problems"])[:400]
                      + ". Get it ready anyway?", asks.digest("print anyway", now["version"], printer))
        return c


_attachment = attachment      # `attachment` is also an input name above


def add_from_disk(root: str, path: str) -> dict:
    """MCP only: attach a photo or model by its path on this computer."""
    path = os.path.expanduser(path)
    if not path.lower().endswith(PHOTOS + shape.EXTS):
        raise ValueError("attach a photo or a 3D file")
    if os.path.getsize(path) > 200 * 1024 * 1024:
        raise ValueError("that file is too big")
    with open(path, "rb") as f:
        return attach(root, os.path.basename(path), f.read())
