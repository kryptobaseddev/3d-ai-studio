"""Templates: keep, tidy, share and bring in. Making something from one is in features/tools.py."""
from __future__ import annotations

import os
import tempfile
from urllib.parse import unquote

from ... import templates as X, tools as T
from ...tools import core
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, one_of, text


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
    name, body = X.share(ids or [i for i in X.tools() if X.folder(i)[1] == "mine"], all_mine=not ids)
    return Response(body, "application/zip", headers={"Content-Disposition": f'attachment; filename="{name}"'})


def _edit(req: Request) -> dict:
    d = req.json()
    ask = d.get("ask")
    return X.edit(str(d.get("id")), ask=[str(x) for x in ask] if isinstance(ask, list) else None, **{k: d.get(k) for k in ("name", "blurb", "group", "keywords")})


def _mark(req: Request) -> dict:
    d = req.json()
    tid = T.get(str(d.get("id"))).id
    return X.mark(tid, **{k: d[k] for k in ("star", "hide") if isinstance(d.get(k), bool)})


def _delete(req: Request) -> dict:
    X.delete(str(req.json().get("id")))
    return {"ok": True}


# ---- for agents

def _guide(call: Call) -> str:
    with open(os.path.join(os.path.dirname(X.__file__), "GUIDE.md"), encoding="utf-8") as f:
        return f.read()


def _t_save(call: Call, name: str, values: dict | None = None, base: str | None = None, **d) -> list:
    values = dict(values or {})
    if base:
        for p in T.get(base).params:
            if p.type in core.FILES and values.get(p.name):
                values[p.name] = call.file(str(values[p.name]))
    with call.app.lock:
        r = X.save(name, base=base, values=values, **d)
    pic = X.picture(r["id"])
    return [words(r), *([picture(pic)] if pic else [])]


FEATURE = Feature("templates", {
    "POST /api/templates/save": _save,
    "POST /api/templates/bring": _bring,
    "GET /api/templates/share": _share,
    "POST /api/templates/edit": _edit,
    "POST /api/templates/mark": _mark,
    "POST /api/templates/delete": _delete,
}, tools=[
    Tool("template_guide", "How to write a template: a design with a short form, as JSON shapes and sums. Read this before template_save "
         "with a recipe.", _guide, kind="read"),
    Tool("template_save", "Add a template to the person's own, for them to reuse in the app. Either a new shape (recipe and params, see "
         "template_guide) or saved choices for an existing design (base and values, from design_tools). The app checks it and returns a "
         "picture: look at it, and fix it with `change` if it is wrong. Then make it with design_make. Only when the person wants "
         "something they can reuse.", _t_save,
         {"name": text(), "blurb": text("one plain sentence"), "group": one_of(core.GROUPS), "keywords": text(),
          "params": {"type": "array", "items": {"type": "object"}}, "recipe": {"type": "object"}, "base": text(), "values": {"type": "object"},
          "ask": {"type": "array", "items": text(), "description": "with base: settings to show at the top of its form; the rest fold under More choices"},
          "change": text("id of the person's own template to replace")}, ("name",)),
    Tool("template_delete", "Delete one of the person's own templates for good. Only the one they said to delete.",
         lambda call, id: X.delete(id) or {"deleted": id}, {"id": text()}, ("id",), "careful"),
])
