"""Models made outside the app, by the model3d skill or an agent's studio3d_build, ready to print."""
from __future__ import annotations

import json
import os
import re
import shutil

from ...tools import core as design
from .printing import is_hidden
from ..web import Feature, Request, Response


def _roots(app) -> list[str]:
    from ..server import ROOT
    return [os.path.join(app.out, "_builds"), os.path.join(app.out, "_designs"), os.path.join(ROOT, "output")]


def find(app, name: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", name or ""):
        for r in _roots(app):
            d = os.path.join(r, name)
            if any(os.path.isfile(os.path.join(d, n)) for n in ("report.json", "design.json")):
                return d
    raise FileNotFoundError("that design is gone")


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
    with open(os.path.join(d, "report.json"), encoding="utf-8") as f:
        return json.load(f)


def _thumb(d: str) -> str:
    return next((p for p in (os.path.join(d, "thumb.png"), os.path.join(d, "preview.png")) if os.path.isfile(p)), "")


def _list(req: Request) -> dict:
    out = {}
    for r in _roots(req.app):
        for name in os.listdir(r) if os.path.isdir(r) else ():
            d = os.path.join(r, name)
            try:
                rep = _report(d)
                made = os.stat(os.path.join(d, "model.stl")).st_mtime
            except (OSError, ValueError):
                continue
            out.setdefault(name, {"hidden": is_hidden(d, made), "removable": removable(req.app, d),
                                  "id": name, "ready": bool(rep.get("print_ready")), "issues": rep.get("issues", []),
                                  "made": made, "picture": bool(_thumb(d))})
    return {"designs": sorted(out.values(), key=lambda x: -x["made"])}


def _picture(req: Request) -> Response:
    with open(_thumb(find(req.app, req.query.get("id", ""))), "rb") as f:
        return Response(f.read(), "image/png")


def _use(req: Request) -> dict:
    name = req.json()["id"]
    d = find(req.app, name)
    if os.path.isfile(os.path.join(d, "design.json")):
        return {"upload": design.hand_over(d, req.app.uploads)}
    shutil.copy(os.path.join(d, "model.stl"), os.path.join(req.app.uploads, f"{name}.stl"))
    return {"upload": f"{name}.stl"}


FEATURE = Feature("designs", {"GET /api/designs": _list, "GET /api/designs/picture": _picture, "POST /api/designs/use": _use})
