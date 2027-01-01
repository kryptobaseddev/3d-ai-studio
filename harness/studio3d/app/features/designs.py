"""Models made outside the app, by an agent or `studio3d gen-script`, ready to print."""
from __future__ import annotations

import json
import os
import re
import shutil

from ... import tools as T
from ...tools import core, core as design
from ..people import MAIN
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, text
from .printing import is_hidden


def _roots(app) -> list[str]:
    from ..server import ROOT
    return [os.path.join(app.out, "_builds"), os.path.join(app.out, "_designs"),
            *([os.path.join(ROOT, "output")] if app.home == MAIN else [])]


def find(app, name: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", name or ""):
        for r in _roots(app):
            d = os.path.join(r, name)
            if any(os.path.isfile(os.path.join(d, n)) for n in ("report.json", "design.json")):
                return d
        if d := _project(app, name):
            return d
    raise FileNotFoundError("that design is gone")


def _project(app, name: str) -> str:
    """The newest version of a model an agent built with build_model and friends. The chat's own are found in the chat."""
    d = os.path.join(app.out, "_maker", name)
    if not os.path.isfile(os.path.join(d, "agent.json")):
        return ""
    versions = [int(n[1:]) for n in os.listdir(d) if re.fullmatch(r"v\d+", n) and os.path.isfile(os.path.join(d, n, "info.json"))]
    return os.path.join(d, f"v{max(versions)}") if versions else ""


def _folders(app):
    for r in _roots(app):
        for name in os.listdir(r) if os.path.isdir(r) else ():
            yield name, os.path.join(r, name)
    maker = os.path.join(app.out, "_maker")
    for name in os.listdir(maker) if os.path.isdir(maker) else ():
        if d := _project(app, name):
            yield name, d


def removable(app, folder: str) -> bool:
    """The app deletes only what is in its own work folder, never the repository's output."""
    return os.path.dirname(folder) in _roots(app)[:2]


def _report(d: str) -> dict:
    """A design tool writes design.json; everything else writes report.json."""
    p = os.path.join(d, "design.json")
    if os.path.isfile(p):
        with open(p, encoding="utf-8") as f:
            w = json.load(f)["warnings"]
        return {"print_ready": True, "issues": w}
    p = os.path.join(d, "info.json")
    if os.path.isfile(p):
        with open(p, encoding="utf-8") as f:
            c = json.load(f)["check"]
        return {"print_ready": c["ready"], "issues": c["problems"]}
    with open(os.path.join(d, "report.json"), encoding="utf-8") as f:
        return json.load(f)


def _facts(d: str) -> dict:
    """What helps to pick one: how big and heavy it is, how long it prints, its colors and settings. Only what is known."""
    def read(name: str) -> dict:
        try:
            with open(os.path.join(d, name), encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}
    made, rep, spec, info = (read(n + ".json") for n in ("design", "report", "spec", "info"))
    m, cut = rep.get("metrics") or {}, (rep.get("dimensions") or {}).get("D2_slicer_pass") or {}
    params = {k: v for k, v in (made.get("params") or spec.get("parameters") or {}).items() if not (isinstance(v, str) and os.path.isabs(v))}
    out = {"name": made.get("name") or spec.get("name") or info.get("name"), "tool": made.get("tool"), "settings": params,
           "size_mm": made.get("size_mm") or m.get("bbox_mm") or (info.get("check") or {}).get("size_mm"), "colors": list(dict.fromkeys(p["color"] for p in made.get("parts") or ())) or spec.get("palette") or [c for c in [spec.get("color")] if c],
           "grams": cut.get("filament_g") or m.get("est_mass_g_solid"), "print_time": cut.get("print_time")}
    return {k: v for k, v in out.items() if v}


def _thumb(d: str) -> str:
    return next((p for p in (os.path.join(d, "thumb.png"), os.path.join(d, "preview.png")) if os.path.isfile(p)), "")


def _list(req: Request) -> dict:
    return {"designs": _all(req.app)}


def _all(app, facts: bool = False) -> list[dict]:
    out = {}
    for name, d in _folders(app):
        try:
            rep = _report(d)
            made = os.stat(os.path.join(d, "model.stl")).st_mtime
        except (OSError, ValueError):
            continue
        out.setdefault(name, {"hidden": is_hidden(d, made), "removable": removable(app, d),
                              "id": name, "ready": bool(rep.get("print_ready")), "issues": rep.get("issues", []),
                              "made": made, "picture": bool(_thumb(d)), **(_facts(d) if facts else {})})
    return sorted(out.values(), key=lambda x: -x["made"])


def _picture(req: Request) -> Response:
    with open(_thumb(find(req.app, req.query.get("id", ""))), "rb") as f:
        return Response(f.read(), "image/png")


def _use(req: Request) -> dict:
    return {"upload": _hand_over(req.app, req.json()["id"])}


def _hand_over(app, name: str) -> str:
    d = find(app, name)
    if os.path.isfile(os.path.join(d, "design.json")):
        return design.hand_over(d, app.uploads)
    shutil.copy(os.path.join(d, "model.stl"), os.path.join(app.uploads, f"{name}.stl"))
    return f"{name}.stl"


# ---- for agents

def _t_get(call: Call, design: str) -> list:
    d = find(call.app, design)
    r = _report(d)
    out = {"design": design, "ready": bool(r.get("print_ready")), "issues": r.get("issues", []), "file": _hand_over(call.app, design),
           "links": {n: call.link(os.path.join(d, n), f"{design}-{n}") for n in ("model.stl", "model.3mf", "model.glb", "model.step") if os.path.isfile(os.path.join(d, n))}}
    if os.path.isfile(os.path.join(d, "design.json")):
        with open(os.path.join(d, "design.json"), encoding="utf-8") as f:
            made = json.load(f)
        try:
            known = T.get(made["tool"]).params
        except ValueError:                               # its template is gone
            known, made["params"] = (), {}
        hide = {p.name for p in known if p.type in core.FILES}          # paths on the app's computer
        out |= {"tool": made["tool"], "params": core.with_paths(T.get(made["tool"]), {k: v for k, v in made["params"].items() if k not in hide}, os.path.basename) if known else {}, "size_mm": made["size_mm"]}
    return [words(out), *([picture(_thumb(d))] if _thumb(d) else [])]


FEATURE = Feature("designs", {"GET /api/designs": _list, "GET /api/designs/picture": _picture, "POST /api/designs/use": _use}, tools=[
    Tool("designs_list", "Models made with the design tools or by an agent's script, newest first, with size, grams, print time, colors and settings where they are known. "
         "Chat and build_model models are in projects_list.",
         lambda call: {"designs": _all(call.app, facts=True)}, kind="read"),
    Tool("design_get", "One design from designs_list: its picture, settings, links to its files, and the `file` name for print_prepare.",
         _t_get, {"design": text()}, ("design",), "read"),
])
