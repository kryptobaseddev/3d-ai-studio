"""Templates: keep, tidy, share and bring in. Making something from one is in features/tools.py."""
from __future__ import annotations

import os
import tempfile
from urllib.parse import unquote

from ... import templates as X, tools as T
from ...tools import core
from ..web import Feature, Request, Response


def _save(req: Request) -> dict:
    d = req.json()
    t = T.get(str(d.get("tool")))
    values = dict(d.get("params") or {})
    for p in t.params:
        if p.type in core.FILES and values.get(p.name):
            values[p.name] = req.app.upload_path(str(values[p.name]))
    ask = d.get("ask")
    with req.app.lock:
        return X.save(str(d.get("name") or ""), base=t.id, values=values, ask=[str(x) for x in ask] if isinstance(ask, list) else None,
                      group=d.get("group"), blurb=str(d.get("blurb") or ""), change=d.get("change"))


def _bring(req: Request) -> dict:
    name = os.path.basename(unquote(req.headers.get("X-File-Name") or ""))
    stem, ext = os.path.splitext(name)
    if ext.lower() not in core.FILES["model"]:
        with req.app.lock:
            return X.bring_in(req.body)
    with tempfile.TemporaryDirectory() as d, req.app.lock:
        path = os.path.join(d, "model" + ext.lower())
        with open(path, "wb") as f:
            f.write(req.body)
        return {"added": [X.from_model(path, stem.replace("_", " ").replace("-", " ").strip()[:60] or "My model")], "failed": []}


def _share(req: Request) -> Response:
    ids = [x for x in req.query.get("ids", "").split(",") if x]
    name, body = X.share(ids or [i for i in X.tools() if X.folder(i)[1] == "mine"])
    return Response(body, "application/zip", headers={"Content-Disposition": f'attachment; filename="{name}"'})


def _edit(req: Request) -> dict:
    d = req.json()
    return X.edit(str(d.get("id")), **{k: d.get(k) for k in ("name", "blurb", "group", "keywords")})


def _mark(req: Request) -> dict:
    d = req.json()
    tid = T.get(str(d.get("id"))).id
    return X.mark(tid, **{k: d[k] for k in ("star", "hide") if isinstance(d.get(k), bool)})


def _delete(req: Request) -> dict:
    X.delete(str(req.json().get("id")))
    return {"ok": True}


FEATURE = Feature("templates", {
    "POST /api/templates/save": _save,
    "POST /api/templates/bring": _bring,
    "GET /api/templates/share": _share,
    "POST /api/templates/edit": _edit,
    "POST /api/templates/mark": _mark,
    "POST /api/templates/delete": _delete,
})
