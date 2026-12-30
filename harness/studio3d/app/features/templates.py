"""Templates: keep, tidy, share and bring in. Making something from one is in features/tools.py."""
from __future__ import annotations

import json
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
    return _take(req.app, os.path.basename(unquote(req.headers.get("X-File-Name") or "")), req.body)


def _take(app, name: str, body: bytes) -> dict:
    """A template file, or a model to make a template of."""
    stem, ext = os.path.splitext(name)
    if ext.lower() not in core.FILES["model"]:
        with app.lock:
            return X.bring_in(body)
    with tempfile.TemporaryDirectory() as d, app.lock:
        path = os.path.join(d, "model" + ext.lower())
        with open(path, "wb") as f:
            f.write(body)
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


# ---- for agents

NAMES = {"type": "array", "items": {"type": "string"}}


def _t_list(call: Call, query: str = "", show: str = "all") -> dict:
    marks, ours = X.marks(), X.tools()
    rows = []
    for t in (T.get(i) for i in core.every()):
        r = {"id": t.id, "name": t.name, "blurb": t.blurb, "group": t.group, "kind": X.folder(t.id)[1] if t.id in ours else "built-in",
             **{k: True for k in ("star", "hide") if t.id in marks[k]}}
        hay = f"{t.name} {t.blurb} {t.keywords}".lower()
        if (show == "all" or r["kind"] == show or r.get({"starred": "star", "hidden": "hide"}.get(show))) and all(w in hay for w in query.lower().split()):
            rows.append(r)
    return {"templates": rows}


def _t_guide(call: Call) -> dict:
    with open(os.path.join(os.path.dirname(X.__file__), "GUIDE.md"), encoding="utf-8") as f:
        return {"guide": f.read()}


def _t_save(call: Call, name: str, design: str | None = None, tool: str | None = None, params: dict | None = None, ask: list | None = None,
            recipe: dict | None = None, settings: list | None = None, group: str | None = None, blurb: str = "", change: str | None = None) -> list:
    if sum(x is not None for x in (design, tool, recipe)) != 1:
        raise ValueError("give one of design, tool or recipe")
    if recipe is not None:
        what = {"recipe": recipe, "params": settings}
    else:
        values = {}
        if design:
            with open(os.path.join(core.folder_of(os.path.join(call.app.out, "_designs"), design), "design.json"), encoding="utf-8") as f:
                d = json.load(f)
            tool, values = d["tool"], d["params"]
        given = dict(params or {})
        for p in T.get(tool).params:
            if p.type in core.FILES and given.get(p.name):
                given[p.name] = call.file(str(given[p.name]))
        what = {"base": tool, "values": {**values, **given}, "ask": ask}
    with call.app.lock:
        r = X.save(name, group=group, blurb=blurb, change=change, **what)
    pic = X.picture(r["id"])
    return [words({**r, "page": call.page(f"/tools/{r['id']}")}), *([picture(pic)] if pic else [])]


def _t_change(call: Call, id: str, star: bool | None = None, hide: bool | None = None, **new) -> dict:
    tid = T.get(id).id
    if any(v is not None for v in new.values()):
        X.edit(tid, **new)
    if star is not None or hide is not None:
        X.mark(tid, **{k: v for k, v in (("star", star), ("hide", hide)) if v is not None})
    return next(r for r in _t_list(call)["templates"] if r["id"] == tid)


def _t_import(call: Call, file: str) -> dict:
    with open(call.file(file), "rb") as f:
        return _take(call.app, os.path.basename(file), f.read())


def _t_share(call: Call, ids: list) -> dict:
    name, body = X.share([str(i) for i in ids])
    to = os.path.join(call.app.out, "_shared")
    os.makedirs(to, exist_ok=True)
    path = os.path.join(to, name)
    with open(path, "wb") as f:
        f.write(body)
    return {"file": name, "link": call.link(path)}


FEATURE = Feature("templates", {
    "POST /api/templates/save": _save,
    "POST /api/templates/bring": _bring,
    "GET /api/templates/share": _share,
    "POST /api/templates/edit": _edit,
    "POST /api/templates/mark": _mark,
    "POST /api/templates/delete": _delete,
}, tools=[
    Tool("templates_list", "The templates in the app and how the person keeps them: built-in, shipped, or their own, with stars and hidden ones. "
         "Make something from any of them with design_tool_details and design_make, using its id as `tool`.", _t_list,
         {"query": text(), "show": one_of(("all", "mine", "shipped", "built-in", "starred", "hidden"))}, kind="read"),
    Tool("template_guide", "How to write a template as a recipe: shapes in JSON with sizes the person can change. Read before template_save with `recipe`.",
         _t_guide, kind="read"),
    Tool("template_save", "Keep something as one of the person's own templates, when they ask. Give one of: `design`, the name of something made with "
         "design_make; `tool` with `params`; or `recipe` with `settings`, for a new design. It is test-built first, and you get its picture: look at it.",
         _t_save, {"name": text(), "design": text(), "tool": text(), "params": {"type": "object"},
                   "ask": {**NAMES, "description": "settings to show first; the rest go under More choices"},
                   "recipe": {"type": "object"}, "settings": {"type": "array", "items": {"type": "object"}}, "group": one_of(core.GROUPS),
                   "blurb": text("one line on what it is"), "change": text("id of one of their own templates to replace")}, ("name",)),
    Tool("template_change", "Star or hide any template, or change the name, line of text, section or search words of one of the person's own.", _t_change,
         {"id": text(), "name": text(), "blurb": text(), "group": one_of(core.GROUPS), "keywords": text(), "star": {"type": "boolean"},
          "hide": {"type": "boolean"}}, ("id",)),
    Tool("template_import", "Bring in a .template file, or turn an STL, 3MF, OBJ, PLY or GLB into a template. Send it with file_send first. "
         "Tell the person about any in `failed`.", _t_import, {"file": text()}, ("file",)),
    Tool("template_share", "One .template file holding the templates you name, for another copy of the app.", _t_share, {"ids": NAMES}, ("ids",), "read"),
    Tool("template_delete", "Delete one of the person's own templates for good. Only when they ask; hiding is safer.",
         lambda call, id: X.delete(id) or {"deleted": id}, {"id": text()}, ("id",), "careful"),
])
