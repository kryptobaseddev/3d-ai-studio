"""Models made outside the app, by the model3d skill or an agent's studio3d_build, ready to print."""
from __future__ import annotations

import json
import os
import re
import shutil

from ... import tools as T
from ...tools import core, core as design
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, text


def _roots(app) -> list[str]:
    from ..server import ROOT
    return [os.path.join(app.out, "_builds"), os.path.join(app.out, "_designs"), os.path.join(ROOT, "output")]


def _find(app, name: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", name or ""):
        for r in _roots(app):
            d = os.path.join(r, name)
            if any(os.path.isfile(os.path.join(d, n)) for n in ("report.json", "design.json")):
                return d
    raise FileNotFoundError("that design is gone")


def _report(d: str) -> dict:
    """A design tool writes design.json; everything else writes report.json."""
    p = os.path.join(d, "design.json")
    if os.path.isfile(p):
        with open(p, encoding="utf-8") as f:
            w = json.load(f)["warnings"]
        return {"print_ready": True, "issues": w}
    with open(os.path.join(d, "report.json"), encoding="utf-8") as f:
        return json.load(f)


def _thumb(d: str) -> str:
    return next((p for p in (os.path.join(d, "thumb.png"), os.path.join(d, "preview.png")) if os.path.isfile(p)), "")


def _list(req: Request) -> dict:
    return {"designs": _all(req.app)[:60]}


def _all(app) -> list[dict]:
    out = {}
    for r in _roots(app):
        for name in os.listdir(r) if os.path.isdir(r) else ():
            d = os.path.join(r, name)
            try:
                rep = _report(d)
                made = os.stat(os.path.join(d, "model.stl")).st_mtime
            except (OSError, ValueError):
                continue
            out.setdefault(name, {"id": name, "ready": bool(rep.get("print_ready")), "issues": rep.get("issues", []),
                                  "made": made, "picture": bool(_thumb(d))})
    return sorted(out.values(), key=lambda x: -x["made"])


def _picture(req: Request) -> Response:
    with open(_thumb(_find(req.app, req.query.get("id", ""))), "rb") as f:
        return Response(f.read(), "image/png")


def _use(req: Request) -> dict:
    return {"upload": _hand_over(req.app, req.json()["id"])}


def _hand_over(app, name: str) -> str:
    d = _find(app, name)
    if os.path.isfile(os.path.join(d, "design.json")):
        return design.hand_over(d, app.uploads)
    shutil.copy(os.path.join(d, "model.stl"), os.path.join(app.uploads, f"{name}.stl"))
    return f"{name}.stl"


# ---- for agents

def _t_get(call: Call, design: str) -> list:
    d = _find(call.app, design)
    r = _report(d)
    out = {"design": design, "ready": bool(r.get("print_ready")), "issues": r.get("issues", []), "file": _hand_over(call.app, design),
           "links": {n: call.link(os.path.join(d, n), f"{design}-{n}") for n in ("model.stl", "model.3mf", "model.glb") if os.path.isfile(os.path.join(d, n))}}
    if os.path.isfile(os.path.join(d, "design.json")):
        with open(os.path.join(d, "design.json"), encoding="utf-8") as f:
            made = json.load(f)
        hide = {p.name for p in T.get(made["tool"]).params if p.type in core.FILES}          # paths on the app's computer
        out |= {"tool": made["tool"], "params": {k: v for k, v in made["params"].items() if k not in hide}, "size_mm": made["size_mm"]}
    return [words(out), *([picture(_thumb(d))] if _thumb(d) else [])]


FEATURE = Feature("designs", {"GET /api/designs": _list, "GET /api/designs/picture": _picture, "POST /api/designs/use": _use}, tools=[
    Tool("designs_list", "Models made with the design tools or by an agent's script, newest first. Chat and build_model models are in projects_list.",
         lambda call: {"designs": _all(call.app)}, kind="read"),
    Tool("design_get", "One design from designs_list: its picture, settings, links to its files, and the `file` name for print_prepare.",
         _t_get, {"design": text()}, ("design",), "read"),
])
