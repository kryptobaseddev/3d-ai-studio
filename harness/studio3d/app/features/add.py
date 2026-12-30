"""Words and pictures on a finished model. The shapes are made in tools/onto.py.

The model someone starts from is kept in ``_bases`` under its own fingerprint, with how it was made beside it, so what is
added can be moved or taken off for as long as the result is kept.
"""
from __future__ import annotations

import json
import os
import re
import shutil

import numpy as np

from ... import origin, tools as T
from ...easy import pipeline
from ...spec import slugify
from ...tools import core, onto, shapes as S
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, text, yes
from .printing import _show

TOOL = "add_to_model"
COLOR = next(p.default for p in core.TOOLS[TOOL].params if p.name == "base_color")


def _bases(app) -> str:
    d = os.path.join(app.out, "_bases")
    os.makedirs(d, exist_ok=True)
    return d


def _keep(app, path: str, made: dict | None) -> str:
    """The app's own copy of a model to add to. The same file always has the same name."""
    name = origin.digest(path)[:24] + os.path.splitext(path)[1].lower()
    to = os.path.join(_bases(app), name)
    if os.path.abspath(path) != os.path.abspath(to) and not os.path.exists(to):
        shutil.copyfile(path, to + ".new")
        os.replace(to + ".new", to)
    if pipeline.is_laid_out(path):
        pipeline.keep_as_laid(to)
    if made:
        origin.note(to, made)
    return name


def _base(app, name) -> str:
    p = os.path.join(_bases(app), str(name))
    if not re.fullmatch(r"[0-9a-f]{24}\.(stl|3mf|obj|ply|glb)", str(name)) or not os.path.isfile(p):
        raise FileNotFoundError("that model is gone. Open it again")
    return p


def _items(app, items) -> list:
    return onto.files_of(items, app.upload_path)


def _named(app, items) -> list:
    """Items as the page and agents see them: a picture by its name in the app."""
    def name(path: str) -> str:
        if os.path.dirname(os.path.abspath(path)) == os.path.abspath(app.uploads):
            return os.path.basename(path)
        to = f"added-{origin.digest(path)[:12]}{os.path.splitext(path)[1].lower()}"
        shutil.copyfile(path, os.path.join(app.uploads, to))
        return to
    return onto.files_of([x for x in items if not x.get("picture") or os.path.isfile(x["picture"])], name)


def start(app, source: str) -> dict:
    """What someone picked, taken apart again if words or pictures were added to it before."""
    made, path, name = origin.locate(app.out, source)
    d = (made or {}).get("design") or {}
    items, tint = [], COLOR
    if d.get("tool") == TOOL and os.path.isfile(d["params"]["model"]):
        path, items, tint = d["params"]["model"], _named(app, d["params"]["items"]), d["params"]["base_color"]
        made = origin.of(path)
    if source.startswith("print:"):
        from ...easy import about
        name = about.read(app.job_dir(source[6:]))["name"]
    base = _keep(app, path, made)
    m = onto.opened(_base(app, base))
    return {"base": base, "name": name, "items": items, "color": tint, "size_mm": [round(float(x), 1) for x in m.size], "notes": m.notes}


def finish(app, source: str, base: str, items: list, tint: str | None = None, into_print: bool = True) -> dict:
    """Join it all up. A print is made again with the choices it had; anything else becomes a new file."""
    path = _base(app, base)
    job = source[6:] if source.startswith("print:") and into_print else None
    with app.lock:
        if items:
            stem = slugify(re.sub(r"-\d+$", "", origin.locate(app.out, source)[2])) or "model"
            taken = {os.path.splitext(n)[0] for d in (app.uploads, os.path.join(app.out, "_tools")) if os.path.isdir(d) for n in os.listdir(d)}
            name = next(n for n in (f"{stem}-{i}" for i in range(2, 100_000)) if n not in taken)
            r = T.make(TOOL, {"model": path, "items": _items(app, items), "base_color": tint}, out=os.path.join(app.out, "_tools"), name=name)
            up = core.hand_over(r["dir"], app.uploads)
        else:                                                           # everything was taken off again
            r, up = {"warnings": [], "notes": [], "dir": None}, "plain-" + base
            for end in ("", ".as-is", origin.END):
                if os.path.exists(path + end):
                    shutil.copyfile(path + end, os.path.join(app.uploads, up + end))
        out = {"upload": up, "dir": r["dir"], "warnings": r["warnings"], "notes": r["notes"]}
        if job:
            folder = app.job_dir(job)
            with open(os.path.join(folder, "plan.json"), encoding="utf-8") as f:
                was = json.load(f)
            a = was.get("asked") or {}
            out["plan"] = pipeline.prepare(os.path.join(app.uploads, up), was["printer"], was["material"], was["goal"], pull=a.get("pull"),
                                           fins=a.get("fins", True), orient=a.get("orient", True), out=app.out, brand=a.get("brand"),
                                           changes=was.get("changes"), into=job)
            out["job"] = job
    return out


def _shape(req: Request) -> Response:
    """The model being added to, where the places are measured: in the middle of the plate, standing on it."""
    m = onto.opened(_base(req.app, req.query.get("base")))
    return Response(_pack({"model": m.mesh}, {}), "application/octet-stream", headers={"Cache-Control": "private, max-age=86400"})


def _pack(shapes: dict, told: dict) -> bytes:
    """Four bytes of length, a line of JSON, then every shape's corners (float32) and triangles (uint32)."""
    body, at, index = [], 0, {}
    for k, m in shapes.items():
        v, f = np.asarray(m.vertices, "<f4").tobytes(), np.asarray(m.faces, "<u4").tobytes()
        index[k] = [at, len(m.vertices), at + len(v), len(m.faces)]
        at += len(v) + len(f)
        body += [v, f]
    head = json.dumps({**told, "shapes": index}).encode()
    head += b" " * (-len(head) % 4)
    return len(head).to_bytes(4, "little") + head + b"".join(body)


def _look(req: Request) -> Response:
    d = req.json()
    r = onto.look(_base(req.app, d.get("base")), _items(req.app, d.get("items")), bool(d.get("moving")))
    return Response(_pack(r["shapes"], {"items": r["items"]}), "application/octet-stream")


def _done(req: Request) -> dict:
    d = req.json()
    r = finish(req.app, str(d.get("from")), d.get("base"), d.get("items") or [], d.get("color"), not d.get("new_file"))
    made = {"made": os.path.basename(r["dir"])} if r["dir"] else {}      # its folder in _tools, with every part and color
    return {**{k: r[k] for k in ("upload", "job", "warnings") if k in r}, **made}


# ---- for agents

ITEMS = {"type": "array", "maxItems": onto.MOST, "items": {"type": "object"}, "description": onto.ABOUT + " A picture is a file's name in the app"}


def _t_add(call: Call, model: str, items: list | None = None, replace: bool = False, new_file: bool = False) -> list | dict:
    app = call.app
    now = start(app, model if ":" in model else f"file:{model}")
    if items is None:
        return {k: v for k, v in now.items() if k not in ("base", "color")}
    source = model if ":" in model else f"file:{model}"
    named = _named(app, onto.files_of(items, call.file))
    r = finish(app, source, now["base"], named if replace else now["items"] + named, now["color"], not new_file)
    if r.get("job"):
        shown = _show(call, r["plan"])
        return [*shown, *([picture(os.path.join(r["dir"], "preview.png"))] if r["dir"] else [])]
    out = {"file": r["upload"], "warnings": r["warnings"], "notes": r["notes"], "next": "print_prepare with this file"}
    if not r["dir"]:
        return out
    out["links"] = {k: call.link(os.path.join(r["dir"], f"model.{k}"), f"{os.path.splitext(r['upload'])[0]}.{k}") for k in ("stl", "3mf")}
    return [words(out), picture(os.path.join(r["dir"], "preview.png"))]


FEATURE = Feature("add", {
    "POST /api/add/open": lambda r: start(r.app, str(r.json().get("from"))),
    "GET /api/add/model": _shape,
    "POST /api/add/look": _look,
    "POST /api/add/done": _done,
}, tools=[
    Tool("model_add", "Put words, pictures or a logo on any model or print: raised, engraved or level, anywhere on its surface, bent round curves. "
         "The model itself is kept, so items can be changed or taken off later. Call it without items to see the model's size and what was "
         "added before. A print is made ready again in place, with the choices it had. Look at the picture before you reply.", _t_add,
         {"model": text("print:JOB, design:NAME or a file's name in the app"), "items": ITEMS,
          "replace": yes("true if items is the whole new list; otherwise they are added to what is there"),
          "new_file": yes("true leaves a print as it is and makes a new file instead")}, ("model",)),
])
