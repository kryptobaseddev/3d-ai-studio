"""Registry and runner for the design tools.

A tool is a function plus a plain description of its settings. That description drives
the app's form, the command line and the MCP server, so a tool is written once.
"""
from __future__ import annotations

import functools
import json
import math
import os
import re
import shutil
from dataclasses import dataclass, field, replace  # noqa: F401

import numpy as np
import trimesh

from .. import keep, native, origin, rust
from ..easy import pipeline, settings
from ..spec import slugify
from . import shapes as S

GROUPS = {
    "names": "Names and gifts", "pictures": "Pictures", "home": "Home and storage", "parts": "Parts and fixings",
    "play": "Games and toys", "wear": "Wear and dress up", "change": "Change a model", "sell": "Sell your prints",
}
FILES = {
    "image": (".png", ".jpg", ".jpeg", ".webp", ".bmp"), "svg": (".svg",), "logo": (".svg", ".png", ".jpg", ".jpeg", ".webp"), "audio": (".wav",),
    "model": (".stl", ".3mf", ".obj", ".ply", ".glb"),
}
TOOLS: dict[str, "Tool"] = {}


@dataclass
class Param:
    name: str
    type: str
    label: str
    default: object = None
    min: float | None = None
    max: float | None = None
    step: float | None = None
    unit: str | None = None
    choices: list | None = None
    accept: list | None = None
    help: str | None = None
    example: str | None = None       # what the app fills in at first, so there is something to see; never used by itself
    required: bool = False
    advanced: bool = False
    show_if: dict | None = None      # {"other setting": [values that make this one matter]}
    moves: tuple | None = None       # ("words", "x"): this is where that part is, so it can also be dragged in the preview
    filled: bool = False             # in a template: leaving it out uses the default, even where it is required

    def public(self) -> dict:
        return {k: v for k, v in self.__dict__.items() if k != "filled" and (v is not None and v is not False or k == "default")}

    def read(self, v):
        bad = lambda why: ValueError(f"{self.label}: {why}")
        if v is None or v == "":
            if self.required and not (v is None and self.filled and self.default):
                raise bad("this is needed")
            if v is None or self.type not in ("text", "list"):
                return self.default
        if self.type in ("number", "integer"):
            try:
                x = float(v)
            except (TypeError, ValueError):
                raise bad(f"{v!r} is not a number") from None
            if not math.isfinite(x) or isinstance(v, bool):
                raise bad("give a number")
            if (self.min is not None and x < self.min) or (self.max is not None and x > self.max):
                raise bad(f"must be from {self.min:g} to {S.plain(self.max)}{' ' + self.unit if self.unit else ''}")
            return int(round(x)) if self.type == "integer" else x
        if self.type == "bool":
            if isinstance(v, str):
                if v.lower() not in ("true", "false", "yes", "no", "on", "off", "1", "0"):
                    raise bad("say yes or no")
                return v.lower() in ("true", "yes", "on", "1")
            return bool(v)
        if self.type == "choice":
            ok = [c["value"] for c in self.choices]
            if str(v) not in ok:
                raise bad(f"pick one of {', '.join(ok)}")
            return str(v)
        if self.type == "color":
            if not re.fullmatch(r"#[0-9a-fA-F]{6}", str(v)):
                raise bad("use a color like #3a86ff")
            return str(v).lower()
        if self.type == "list":
            return S.numbers(v, self.label, self.min, self.max)
        if self.type == "items":
            from . import onto
            return onto.read(v, self.label)
        if self.type in FILES:
            path = os.path.expanduser(str(v))
            if not path.lower().endswith(FILES[self.type]):
                raise bad(f"use a {', '.join(FILES[self.type])} file")
            if not os.path.isfile(path):
                raise bad("that file was not found")
            return path
        v = str(v)
        if len(v) > int(self.max or 200):
            raise bad(f"use at most {int(self.max or 200)} characters")
        return v


# short constructors keep the tool definitions readable
def num(name, label, default, lo, hi, unit="mm", **k):
    return Param(name, "number", label, default, lo, hi, unit=unit, step=k.pop("step", 0.5), **k)


def whole(name, label, default, lo, hi, **k):
    return Param(name, "integer", label, default, lo, hi, step=1, **k)


def words(name, label, default="", most=60, **k):
    return Param(name, "text", label, default, max=most, **k)


def yes(name, label, default=False, **k):
    return Param(name, "bool", label, default, **k)


def color(name, label, default, **k):
    return Param(name, "color", label, default, **k)


def pick(name, label, default, options, **k):
    opts = [{"value": o, "label": o.replace("_", " ").capitalize()} if isinstance(o, str) else
            {"value": o[0], "label": o[1]} for o in options]
    return Param(name, "choice", label, default, choices=opts, **k)


def numbers(name, label, default="", lo=0.1, hi=1000, **k):
    return Param(name, "list", label, default, lo, hi, **k)


def upload(name, kind, label, required=True, **k):
    return Param(name, kind, label, None, accept=list(FILES[kind]), required=required, **k)


@dataclass
class Tool:
    id: str
    name: str
    group: str
    blurb: str
    params: list
    fn: object
    keywords: str = ""
    covers: tuple = ()               # the STL Buddy tools whose job this one does
    makes: str = "model"             # "model" or "answer"
    free: bool = False               # the person's own model: the app may turn it to its best side
    print_with: dict | None = None   # print settings it was designed for, like {"wall_loops": "4"}; the person's own go on top

    def public(self) -> dict:
        return {"id": self.id, "name": self.name, "group": self.group, "blurb": self.blurb, "makes": self.makes,
                "keywords": self.keywords, "params": [p.public() for p in self.params]}


def tool(id, name, group, blurb, params, keywords="", covers=(), makes="model", print_with=None):
    def deco(fn):
        assert id not in TOOLS and group in GROUPS
        TOOLS[id] = Tool(id, name, group, blurb, params, fn, keywords, tuple(covers), makes, group == "change" and id != "make_flexi", print_with)
        return fn
    return deco


@dataclass
class Part:
    """One solid in one color. Parts that share a ``piece`` are printed joined together."""
    name: str
    solid: object
    color: str = "#3a86ff"
    piece: str = "main"
    moved: tuple = (0.0, 0.0, 0.0)   # from where it was designed to its place on the plate


@dataclass
class Build:
    parts: list
    notes: list = field(default_factory=list)
    warnings: list = field(default_factory=list)
    step: object = None              # (moves, name) -> the design as an exact STEP file, where the engine can write one
    show: list | None = None         # parts put together for the screen and the picture, when the plate hides what matters
    laid: bool = False               # the pieces already lie on the plate as they should


def every() -> dict[str, Tool]:
    """The built-in tools and the data templates (studio3d/templates)."""
    from .. import templates
    return {**TOOLS, **templates.tools()}


@rust.mine
def catalog() -> dict:
    return {"groups": [{"id": k, "name": v} for k, v in GROUPS.items()],
            "tools": [t.public() for t in every().values()]}


@rust.mine
def find(query: str = "", group: str | None = None) -> list[dict]:
    """Best matches first. An empty query lists everything."""
    q = [w for w in re.findall(r"[a-z0-9]+", query.lower()) if w not in
         {"a", "an", "the", "for", "my", "me", "to", "of", "with", "make", "i", "want", "and", "it", "3d", "print"}]
    hits = []
    from .. import templates
    hidden = set(templates.marks()["hide"])
    for t in every().values():
        if t.id in hidden or group and t.group != group:
            continue
        score = 0
        for w in q:
            stem = w[:-1] if len(w) > 3 and w.endswith("s") else w
            for text, weight in ((t.id + " " + t.name, 5), (t.keywords, 3), (" ".join(t.covers), 2), (t.blurb, 1)):
                if re.search(rf"\b{re.escape(stem)}", text.lower().replace("_", " ")):
                    score += weight
        if score or not q:
            hits.append((score, t))
    hits.sort(key=lambda h: -h[0])
    return [{"id": t.id, "name": t.name, "group": t.group, "blurb": t.blurb} for _, t in hits]


def get(tool_id: str) -> Tool:
    if tool_id not in TOOLS:
        from .. import templates
        if t := templates.tool(tool_id):
            return t
        near = ", ".join(h["id"] for h in find(tool_id.replace("_", " "))[:5])
        raise ValueError(f"there is no tool called {tool_id!r}" + (f"; try {near}" if near else ""))
    return TOOLS[tool_id]


def made_with(tool_id: str, params: dict | None) -> Tool:
    """The tool for settings that were saved earlier. A template may have changed since, or been deleted by whoever shared it."""
    if tool_id not in TOOLS:
        from .. import templates
        if t := templates.fitting(tool_id, params):
            return t
    return get(tool_id)


def read_params(t: Tool, given: dict | None) -> dict:
    given = dict(given or {})
    if rust.on() and native.has("read_params"):
        try:
            asked = json.dumps(given, allow_nan=False)
        except (TypeError, ValueError):            # nothing a page or an agent can send
            asked = None
        got = asked and native.ask("read_params", t.name, json.dumps([p.__dict__ for p in t.params]), asked)
        if got:
            return json.loads(got)
    known = {p.name for p in t.params}
    extra = sorted(set(given) - known)
    if extra:
        raise ValueError(f"{t.name} has no setting called {', '.join(extra)}. It has: {', '.join(p.name for p in t.params)}")
    return {p.name: p.read(given.get(p.name)) for p in t.params}


def with_paths(t: Tool, given: dict | None, find) -> dict:
    """Settings as a page or an agent gave them, with every file's name swapped for the path that ``find`` returns."""
    out = dict(given or {})
    for p in t.params:
        if p.type in FILES and out.get(p.name):
            out[p.name] = find(str(out[p.name]))
        elif p.type == "items" and isinstance(out.get(p.name), list):
            from . import onto
            out[p.name] = onto.files_of(out[p.name], find)
    return out


class Settings(dict):
    __getattr__ = dict.__getitem__


def build(tool_id: str, params: dict | None = None) -> tuple[Tool, dict, Build]:
    """Run a tool in memory. Used by make() and by tests."""
    t = made_with(tool_id, params)
    p = read_params(t, params)
    b = run(t, p)
    if t.makes == "model":
        b.parts = [x for x in b.parts if not x.solid.is_empty()]
        if not b.parts:
            raise ValueError("those settings leave nothing to print; try a bigger size")
        lay_out(b.parts, together=b.laid)
    return t, p, b


def run(t: Tool, p: dict) -> Build | dict:
    """What a tool makes of settings that were read already."""
    return _in_rust(t, p) or t.fn(Settings(p))


def _in_rust(t: Tool, p: dict) -> Build | dict | None:
    """The design or answer as rust/tools gives it, or None for a tool that isn't there yet."""
    if t.makes == "answer":
        if not (rust.on() and native.has("answer") and t.id in native.module().answer_ids()):
            return None
        said = native.ask("answer", t.id, json.dumps(p))
        return None if said is None else {**json.loads(said[0]), **({"photo": said[1]} if said[1] else {})}
    if not (rust.on() and native.has("tool") and t.id in native.module().tool_ids()):
        return None
    made = native.ask("tool", t.id, json.dumps(p), S.DATA, *([S.for_rust(p["model"])] if _changes(t) else []))
    if made is None:
        return None
    parts, notes, warnings, laid, show = made
    solids = lambda rows: [Part(name, S.solid_from(v, f) if len(f) else S.M(), ink, piece) for name, ink, piece, v, f in rows]
    return Build(solids(parts), notes, warnings, show=solids(show) or None, laid=laid)


def _changes(t: Tool) -> bool:
    """Whether it starts from a model that is opened for it. Splitting colors reads the file itself, for its paint."""
    return t.id != "split_colors" and any(q.type == "model" and q.name == "model" for q in t.params)


def lay_out(parts: list, together: bool = False, gap: float = 6.0) -> None:
    """Drop every piece onto the plate and set them side by side in rows, or move them all ``together`` to the middle."""
    if rust.on() and native.has("lay_out") and (moves := native.ask("lay_out", [(x.piece, x.solid.bounding_box()) for x in parts], together)):
        for x, to in zip(parts, moves):
            x.solid, x.moved = x.solid.translate(to), tuple(to)
        return
    groups: dict[str, list] = {}
    for x in parts:
        groups.setdefault("" if together else x.piece, []).append(x)
    boxes = {}
    for k, g in groups.items():
        b = np.array([x.solid.bounding_box() for x in g])
        boxes[k] = (b[:, :3].min(0), b[:, 3:].max(0))
    if len(groups) == 1:
        lo, hi = next(iter(boxes.values()))
        move = {next(iter(groups)): (-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2])}
    else:
        beds = [q["bed"] for q in settings.PRINTERS.values()]
        widest = max(h[0] - l[0] for l, h in boxes.values()) + gap
        area = sum((h[0] - l[0] + gap) * (h[1] - l[1] + gap) for l, h in boxes.values())
        first = max(min(math.sqrt(area) * 1.25, 240), widest)
        tries = [_rows(boxes, w, gap) for w in (first, *(max(w, widest) for w in (150, 200, 250, 300)))]
        fits = [t for t in tries if any(max(t[1]) <= b[0] - 6 for b in beds)]
        move = min(fits, key=lambda t: max(t[1]))[0] if fits else tries[0][0]
    for k, g in groups.items():
        for x in g:
            x.solid = x.solid.translate(move[k])
            x.moved = tuple(float(v) for v in move[k])


def _rows(boxes: dict, row_w: float, gap: float) -> tuple[dict, tuple]:
    x = y = row = 0.0
    move = {}
    for k in sorted(boxes, key=lambda k: -(boxes[k][1][1] - boxes[k][0][1])):
        lo, hi = boxes[k]
        w, d = hi[0] - lo[0], hi[1] - lo[1]
        if x and x + w > row_w:
            x, y, row = 0.0, y + row + gap, 0.0
        move[k] = (x - lo[0], y - lo[1], -lo[2])
        x, row = x + w + gap, max(row, d)
    span = [max(boxes[k][1][i] + move[k][i] for k in boxes) for i in (0, 1)]
    return {k: (m[0] - span[0] / 2, m[1] - span[1] / 2, m[2]) for k, m in move.items()}, span


@functools.partial(rust.mine, python_too=True)              # a chat's script
def make(tool_id: str, params: dict | None = None, out: str = "output/tools", name: str | None = None,
         change: str | None = None, look: bool = False) -> dict:
    """Build a design and write its files. ``change`` names an earlier design in ``out`` to adjust. ``look`` is for a screen
    that follows someone's hand: it writes only the model to show, and nothing to print."""
    if change:
        with open(os.path.join(folder_of(out, change), "design.json"), encoding="utf-8") as f:
            old = json.load(f)
        tool_id = tool_id or old["tool"]
        if tool_id != old["tool"]:
            raise ValueError(f"that design was made with {old['tool']}, not {tool_id}")
        params, name = {**old["params"], **(params or {})}, name or old["name"]
    t, p, b = build(tool_id, params)
    if t.makes == "answer":
        photo = b.pop("photo", None)
        res = {"tool": t.id, "params": p, **b}
        if photo is not None:
            slug = slugify(name or t.id)
            folder = os.path.abspath(os.path.join(out, slug))
            os.makedirs(folder, exist_ok=True)
            path = os.path.join(folder, "photo.jpg")
            keep.write(path, photo) if isinstance(photo, bytes) else photo.save(path, quality=93)
            res.update(name=slug, dir=folder, files={"photo": "photo.jpg"})
        return res
    from . import export
    slug = slugify(name or _title(t, p)) or t.id
    folder = os.path.abspath(os.path.join(out, slug))
    os.makedirs(folder, exist_ok=True)
    if not look:
        shutil.rmtree(os.path.join(folder, "parts"), ignore_errors=True)
    meshes = [(S.to_trimesh(x.solid), x) for x in b.parts]
    files = export.write(meshes, folder, slug, look, [(S.to_trimesh(x.solid), x) for x in b.show] if b.show else None)
    if look:
        files.update({"step": "model.step"} if b.step else {})
    else:
        step = b.step and b.step([x.moved for x in b.parts], slug)
        if step:
            with open(os.path.join(folder, "model.step"), "w", encoding="utf-8") as f:
                f.write(step)
            files["step"] = "model.step"
        elif os.path.exists(old_step := os.path.join(folder, "model.step")):
            os.remove(old_step)
    mark = os.path.join(folder, "model.stl.as-is")
    if look:
        pass
    elif t.free and len({x.piece for x in b.parts}) == 1 and not (t.id == "add_to_model" and pipeline.is_laid_out(p["model"])):
        if os.path.exists(mark):
            os.remove(mark)
    else:
        pipeline.keep_as_laid(mark[:-6])
    whole_mesh = trimesh.util.concatenate([m for m, _ in meshes])
    size = [round(float(v), 1) for v in whole_mesh.extents]
    warnings = list(b.warnings)
    pieces = {}
    for m, x in meshes:
        pieces.setdefault(x.piece, []).append(m)
    for k, ms in pieces.items():
        e = trimesh.util.concatenate(ms).extents
        fits = [q["tag"] for q in settings.PRINTERS.values() if S.fits(e, q["bed"])]
        if not fits:
            warnings.append(f"{'This' if len(pieces) == 1 else k.capitalize()} is {e[0]:.0f} x {e[1]:.0f} x {e[2]:.0f} mm, "
                            "too big for the plate. Use the Split a model tool on it, or make it smaller.")
        elif len(fits) < len(settings.PRINTERS):
            warnings.append(f"{'This' if len(pieces) == 1 else k.capitalize()} only fits the {' and '.join(fits)}.")
    if len(pieces) > 1 and not warnings and not any(S.fits(size, q["bed"]) for q in settings.PRINTERS.values()):
        warnings.append("The pieces do not all fit on one plate. Print them from the separate files.")
    res = {"tool": t.id, "name": slug, "dir": folder, "params": p, "files": files,
           "parts": [{"name": x.name, "piece": x.piece, "color": x.color,
                      "size_mm": [round(float(v), 1) for v in m.extents]} for m, x in meshes],
           "size_mm": size, "notes": b.notes, "warnings": warnings, **({"prints": "3mf"} if b.laid and len({x.color for x in b.parts}) > 1 else {})}
    if not look:
        with open(os.path.join(folder, "design.json"), "w", encoding="utf-8") as f:
            json.dump(res, f, indent=2)
    return res


def _title(t: Tool, p: dict) -> str:
    label = next((p[k] for k in ("name", "text", "title") if isinstance(p.get(k), str) and p.get(k)), "")
    return f"{label[:30]} {t.id}".strip()


# ---- finding designs again

def folder_of(out: str, name: str) -> str:
    """An earlier design by its name. Never leaves ``out``."""
    d = os.path.join(out, name or "")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", name or "") or not os.path.isdir(d):
        raise FileNotFoundError(f"there is no design called {name!r}")
    return d


def file_path(out: str, name: str, file: str) -> str:
    """One of the files make() wrote."""
    if not re.fullmatch(r"(model\.(stl|3mf|glb|step)|preview\.png|photo\.jpg|parts/\d\d-[a-z0-9-]+\.stl)", file or ""):
        raise ValueError("unknown file")
    return os.path.join(folder_of(out, name), file)


def picture_path(tool_id: str) -> str:
    if tool_id not in TOOLS:
        from .. import templates
        return templates.picture(tool_id) or ""
    return os.path.join(os.path.dirname(__file__), "data", "pictures", f"{tool_id}.webp")


@rust.either
def hand_over(folder: str, uploads: str) -> str:
    """Copy a design to the app's print screen. One that fills its own plate in several colors goes as a 3MF, which keeps them."""
    with open(os.path.join(folder, "design.json"), encoding="utf-8") as f:
        d = json.load(f)
    ext = "." + d.get("prints", "stl")
    name = d["name"] + ext
    for end in ("", ".as-is"):
        a, b = os.path.join(folder, "model" + ext + end), os.path.join(uploads, name + end)
        if os.path.exists(a):
            shutil.copyfile(a, b)
        elif os.path.exists(b):
            os.remove(b)
    origin.note(os.path.join(uploads, name), origin.of_folder(folder))
    return name
