"""Models made outside the app, by the model3d skill or an agent's studio3d_build, ready to print."""
from __future__ import annotations

import json
import os
import re
import shutil

from ..web import Feature, Request, Response


def _roots(app) -> list[str]:
    from ..server import ROOT
    return [os.path.join(app.out, "_builds"), os.path.join(ROOT, "output")]


def _find(app, name: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", name or ""):
        for r in _roots(app):
            d = os.path.join(r, name)
            if os.path.isfile(os.path.join(d, "report.json")):
                return d
    raise FileNotFoundError("that design is gone")


def _list(req: Request) -> dict:
    out = {}
    for r in _roots(req.app):
        for name in os.listdir(r) if os.path.isdir(r) else ():
            d = os.path.join(r, name)
            try:
                with open(os.path.join(d, "report.json"), encoding="utf-8") as f:
                    rep = json.load(f)
                made = os.stat(os.path.join(d, "model.stl")).st_mtime
            except (OSError, ValueError):
                continue
            out.setdefault(name, {"id": name, "ready": bool(rep.get("print_ready")), "issues": rep.get("issues", []),
                                  "made": made, "picture": os.path.isfile(os.path.join(d, "thumb.png"))})
    return {"designs": sorted(out.values(), key=lambda x: -x["made"])[:60]}


def _picture(req: Request) -> Response:
    with open(os.path.join(_find(req.app, req.query.get("id", "")), "thumb.png"), "rb") as f:
        return Response(f.read(), "image/png")


def _use(req: Request) -> dict:
    name = req.json()["id"]
    shutil.copy(os.path.join(_find(req.app, name), "model.stl"), os.path.join(req.app.uploads, f"{name}.stl"))
    return {"upload": f"{name}.stl"}


FEATURE = Feature("designs", {"GET /api/designs": _list, "GET /api/designs/picture": _picture, "POST /api/designs/use": _use})
