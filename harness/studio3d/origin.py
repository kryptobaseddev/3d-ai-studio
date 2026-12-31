"""How a model file was made, kept beside it, so that it can be opened again with its settings.

A finished STL is only a shape. What it came from is one of:
    {"design": {"tool", "params"}}                 a ready-made design or template, with its settings
    {"script": "...", "sliders": [...], "pieces"}  a script from the chat, with its settings. With "engine" it is a
                                                   Sculta or Blender script, and "start" is the shape it worked on
Anything else is a plain file. `of` returns None for it, and `why` says what that means for the person.
"""
from __future__ import annotations

import hashlib
import json
import os

from . import keep as whole, rust

END = ".origin"
PLAIN = ("This is a plain 3D file: only the finished shape, with no sizes to change. You can resize, cut or add to it, "
         "or ask for a copy with settings.")
SCULPTED = "This shape was sculpted, so it has no sizes to change. You can resize, cut or add to it."
RESIZED = "Resizing or changing it as a whole left a plain shape. Open the version before it to change its settings."
FIXED = "This model has no settings yet. Ask for the ones you want."
GONE = "The template it was made with is no longer here, so its settings can't be opened."


def digest(path: str) -> str:
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


@rust.either
def note(path: str, made: dict | None) -> None:
    """Keep `made` beside a model file, or forget what was there."""
    if made:
        whole.write_json(path + END, {**made, "of": digest(path)})
    elif os.path.exists(path + END):
        os.remove(path + END)


@rust.either
def of(path: str) -> dict | None:
    try:
        with open(path + END, encoding="utf-8") as f:
            d = json.load(f)
        return {k: v for k, v in d.items() if k != "of"} if d.pop("of") == digest(path) else None    # a new file under the old name
    except (OSError, ValueError, KeyError):
        return None


def keep(job: str, made: dict | None) -> None:
    """The same, for a print's folder."""
    p = os.path.join(job, "origin.json")
    if made:
        whole.write_json(p, made)
    elif os.path.exists(p):
        os.remove(p)


@rust.either
def of_folder(d: str) -> dict | None:
    """For the folder of a finished design (design.json) or a chat's version (info.json)."""
    try:
        with open(os.path.join(d, "design.json"), encoding="utf-8") as f:
            w = json.load(f)
        return {"name": w["name"], "design": {"tool": w["tool"], "params": w["params"]}}
    except (OSError, ValueError, KeyError):
        pass
    try:
        with open(os.path.join(d, "info.json"), encoding="utf-8") as f:
            info = json.load(f)
        if info.get("design"):
            return {"name": info["name"], "design": info["design"]}
        with open(os.path.join(d, "script.py"), encoding="utf-8") as f:
            made = {"name": info["name"], "script": f.read(), "sliders": info["sliders"], "pieces": info["pieces"]}
        if info.get("engine"):
            made["engine"] = info["engine"]
            if os.path.exists(start := os.path.join(os.path.abspath(d), "start.stl")):
                made["start"] = start                      # the shape that script worked on
        return made
    except (OSError, ValueError, KeyError):
        return None


@rust.mine
def why_not(made: dict | None, how: str = "file") -> str | None:
    """None if the model has settings to change, or a sentence for the person saying why it has none."""
    if made and made.get("design"):
        from .tools import core
        try:
            return None if core.made_with(made["design"]["tool"], made["design"]["params"]) else GONE
        except (ValueError, KeyError):
            return GONE
    if made and made.get("script") and os.path.exists(made.get("start") or "."):
        return None if made.get("sliders") else FIXED
    return {"meshy": SCULPTED, "resized": RESIZED}.get(how, PLAIN)


def base(made: dict | None) -> dict | None:
    """How the model itself was made, under any words and pictures that were added to it."""
    while made and (d := made.get("design")) and d["tool"] == "add_to_model":
        made = of(d["params"]["model"])
    return made


@rust.mine
def adjustable(made: dict | None) -> bool:
    """The mark on a model. A finished shape kept as a template can only be resized, so it still counts as fixed,
    and so does one that only had words added to it."""
    from . import templates
    made = base(made)
    return why_not(made) is None and not (made.get("design") and templates.is_shape(made["design"]["tool"]))


def of_print(d: str) -> dict | None:
    try:
        with open(os.path.join(d, "origin.json"), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


@rust.either
def locate(out: str, ref: str) -> tuple[dict | None, str, str]:
    """(how it was made, the model file, its name) for print:JOB, design:NAME or file:UPLOAD."""
    kind, _, name = str(ref).partition(":")
    if not name or os.path.basename(name) != name or name.startswith("."):
        raise ValueError(f"can't open {str(ref)[:80]!r}")
    if kind == "file":
        p = os.path.join(out, "_uploads", name)
        if os.path.isfile(p):
            return of(p), p, os.path.splitext(name)[0]
    elif kind == "design":
        for root in ("_designs", "_tools", "_builds", os.path.join("_maker", name)):
            d = os.path.join(out, root) if root.startswith("_maker") else os.path.join(out, root, name)
            if root.startswith("_maker"):
                vs = [int(n[1:]) for n in (os.listdir(d) if os.path.isdir(d) else ()) if n[1:].isdigit()]
                d = os.path.join(d, f"v{max(vs)}") if vs else d
            p = os.path.join(d, "model.stl")
            if os.path.isfile(p):
                made = of_folder(d)
                return made, p, (made or {}).get("name", name)
    elif kind == "print":
        d = os.path.join(out, name)
        try:
            with open(os.path.join(d, "plan.json"), encoding="utf-8") as f:
                plan = json.load(f)
        except (OSError, ValueError):
            raise FileNotFoundError("that print is gone") from None
        title = os.path.splitext(plan["source"])[0]
        made = of_print(d)
        for p in (*(os.path.join(d, n) for n in sorted(os.listdir(d)) if n.startswith("source.") and n.count(".") == 1),
                  os.path.join(out, "_uploads", plan["source"]), os.path.join(d, "print.stl")):
            if os.path.isfile(p):
                made = made or of(p)
                return made, p, (made or {}).get("name", title)
    raise FileNotFoundError("that model is gone")
