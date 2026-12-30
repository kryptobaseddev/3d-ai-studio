"""Templates: keep, tidy, share and bring in. Making something from one is in features/tools.py."""
from __future__ import annotations

import json
import os
import tempfile
from urllib.parse import unquote

from ... import templates as X, tools as T
from ...tools import core
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, one_of, text, yes
from .designs import find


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
    return bring(req.app, os.path.basename(unquote(req.headers.get("X-File-Name") or "")), req.body)


def bring(app, name: str, body: bytes) -> dict:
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

GROUP = one_of(core.GROUPS)
WORDS = {"type": "array", "items": text()}


def _t_guide(call: Call) -> str:
    with open(os.path.join(os.path.dirname(X.__file__), "GUIDE.md"), encoding="utf-8") as f:
        return f.read()


def _t_list(call: Call, query: str = "", show: str = "all") -> dict:
    marks, data, rows = X.marks(), X.tools(), []
    for t in (T.get(i) for i in core.every()):
        r = {"id": t.id, "name": t.name, "blurb": t.blurb, "group": t.group, "kind": X.folder(t.id)[1] if t.id in data else "built-in",
             **{k: True for k in ("star", "hide") if t.id in marks[k]}}
        hay = f"{t.name} {t.blurb} {t.keywords}".lower()
        if (show == "all" or r["kind"] == show or r.get({"starred": "star", "hidden": "hide"}.get(show))) and all(w in hay for w in query.lower().split()):
            rows.append(r)
    return {"templates": rows}


def _t_save(call: Call, design: str | None = None, **d) -> list:
    if sum(bool(x) for x in (design, d.get("base"), d.get("recipe"))) != 1:
        raise ValueError("give one of design, base or recipe")
    if design:
        made = os.path.join(find(call.app, design), "design.json")
        if not os.path.isfile(made):
            raise ValueError("that model was not made with design_make; give its `file` from design_get to template_bring instead")
        with open(made, encoding="utf-8") as f:
            m = json.load(f)
        d["base"] = m["tool"]
    if d.get("base"):
        for p in T.get(d["base"]).params:
            if p.type in core.FILES and (d.get("values") or {}).get(p.name):
                d["values"][p.name] = call.file(str(d["values"][p.name]))
    if design:
        d["values"] = {**m["params"], **(d.get("values") or {})}
    with call.app.lock:
        r = X.save(**d)
    pic = X.picture(r["id"])
    return [words(r), *([picture(pic)] if pic else [])]


def _t_bring(call: Call, file: str | None = None) -> dict:
    if file:
        path = call.file(file)
        with open(path, "rb") as f:
            return bring(call.app, os.path.basename(path), f.read())
    if call.local:
        raise ValueError("give file, the path of a template file or a model")
    to = f"{call.base}/mcp/files/{call.app.agents.files.expect('template', lambda n, body: bring(call.app, n, body))}"
    return {"send_to": to, "command": f"curl -T PATH_TO_THE_TEMPLATE_FILE {to}", "next": "The answer says what was added. The address works once, for an hour."}


def _t_share(call: Call, ids: list) -> dict:
    name, body = X.share(ids)
    folder = os.path.join(call.app.out, "_shared")
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, os.path.basename(name))
    with open(path, "wb") as f:
        f.write(body)
    return {"link": call.link(path)}


def _t_edit(call: Call, id: str, star: bool | None = None, hide: bool | None = None, **d) -> dict:
    out = {}
    if d:
        out = X.edit(id, **{k: d.get(k) for k in ("name", "blurb", "group", "keywords")})
    marks = {k: v for k, v in (("star", star), ("hide", hide)) if v is not None}
    return {"changed": id, **(out if isinstance(out, dict) else {}), **({"marks": X.mark(T.get(id).id, **marks)} if marks else {})}


FEATURE = Feature("templates", {
    "POST /api/templates/save": _save,
    "POST /api/templates/bring": _bring,
    "GET /api/templates/share": _share,
    "POST /api/templates/edit": _edit,
    "POST /api/templates/mark": _mark,
    "POST /api/templates/delete": _delete,
}, tools=[
    Tool("templates_list", "The templates in the app and how the person keeps them: built-in, shipped or their own, starred or hidden. "
         "Make something from one with design_make, using its id.", _t_list,
         {"query": text(), "show": one_of(("all", "mine", "shipped", "built-in", "starred", "hidden"))}, kind="read"),
    Tool("template_guide", "How to write a template: a design with a short form, as JSON shapes and sums. Read this before template_save with a recipe.",
         _t_guide, kind="read"),
    Tool("template_save", "Add a template to the person's own, for them to reuse in the app. Give one of: a new shape (recipe and params, see "
         "template_guide), saved choices for an existing design (base and values, from design_tools), or design, the name of something made "
         "with design_make. The app checks it and returns a "
         "picture: look at it, and fix it with `change` if it is wrong. Then make it with design_make. Only when the person wants "
         "something they can reuse.", _t_save,
         {"name": text(), "blurb": text("one plain sentence"), "group": GROUP, "keywords": text(), "params": {"type": "array", "items": {"type": "object"}},
          "recipe": {"type": "object"}, "base": text(), "design": text(), "values": {"type": "object"},
          "ask": {**WORDS, "description": "with base or design: settings to show at the top of its form; the rest fold under More choices"},
          "change": text("id of the person's own template to replace")}, ("name",)),
    Tool("template_edit", "Rename or describe one of the person's own templates, or star or hide any design tool.", _t_edit,
         {"id": text(), "name": text(), "blurb": text(), "group": GROUP, "keywords": text(), "star": yes(), "hide": yes()}, ("id",)),
    Tool("template_bring", "Bring in a template someone shared, or turn a model in the app into a template by its `file` name. Without `file` it "
         "returns an address to send a shared template file to.", _t_bring, {"file": text()}),
    Tool("template_share", "Pack templates into one file to give to someone.", _t_share, {"ids": WORDS}, ("ids",)),
    Tool("template_delete", "Delete one of the person's own templates for good. Only when they asked.", lambda call, id: X.delete(id) or {"deleted": id},
         {"id": text()}, ("id",), "careful"),
])
