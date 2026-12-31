"""The library's routes and tools: keep, bring in, tidy, share and use models and templates.

Every call is for one person, `app.user`. The store decides what they may see and change; only an admin's extra powers are
checked here. A path never comes from a browser, except one inside the connected folders, which `library.inside` checks.
"""
from __future__ import annotations

import json
import mimetypes
import os
import tempfile
import zipfile
from urllib.parse import unquote

from ... import origin, shelf, templates, tools
from ...find import api as find
from ...shelf import carry, store
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, one_of, text, yes
from . import library

GONE = Response(b'{"error": "not found"}', "application/json", 404)


def me(app) -> tuple[str, str]:
    """The person's id and the name others see. The command line and an agent on this computer work for the first account."""
    if app.user:
        return app.user, app.name
    if app.home != "main":
        raise PermissionError("the library needs to know whose it is. Sign in first")
    return carry.first()


def is_admin(app) -> bool:
    return "admin" in app.may


def shown(d: dict) -> dict:
    a = d["about"]
    return {k: d[k] for k in ("id", "kind", "name", "note", "collection", "mine", "star", "hide", "size", "made", "creator")} | {
        "shared": d["visibility"] == "shared", "adjustable": bool(a.get("adjustable")), "size_mm": a.get("size_mm"), "notes": a.get("notes", []), "type": a.get("type"),
        "by": a.get("creator") or a.get("by"), "page": a.get("page"), "licence": a.get("licence"), "seen": int(d["changed"])}


def _list(req: Request) -> dict:
    return {"models": [shown(d) for d in store.listing(me(req.app)[0]) if d["kind"] == "model"], "admin": is_admin(req.app)}


def _picture(req: Request) -> Response:
    at = store.folder(me(req.app)[0], req.query.get("id", ""))
    try:
        with open(os.path.join(at or "", "picture.webp"), "rb") as f:
            return Response(f.read(), "image/webp", headers={"Cache-Control": "private, max-age=86400"})
    except OSError:
        return GONE


def _file(req: Request) -> Response:
    who = me(req.app)[0]
    try:
        d, path = store.get(who, req.query.get("id", "")), store.path(who, req.query.get("id", ""))
        with open(path, "rb") as f:
            body = f.read()
    except OSError:
        return GONE
    name = "".join(c if c.isascii() and (c.isalnum() or c in "._- ") else "_" for c in d["name"]) + os.path.splitext(path)[1]
    return Response(body, "application/octet-stream", headers={"Content-Disposition": f'attachment; filename="{name}"'} if "save" in req.query else {})


def bring(app, path: str, name: str, folder: str = "", shared: bool = False, who: tuple[str, str] | None = None) -> dict:
    """One file into the library: a model, a template file, or a zip of any of them. A bad one never stops the rest."""
    if shared:
        app.need("share")
    whom, creator = who or me(app)
    out: dict = {"added": [], "failed": []}

    def one(p: str, called: str, where: str) -> None:
        try:
            if called.lower().endswith(".template"):
                if os.path.getsize(p) > templates.MAX_ALL:
                    raise ValueError("that file is too big")
                with open(p, "rb") as f:
                    r = templates.bring_in(f.read(), whom, creator, shared)
                out["added"] += [{**x, "kind": "template"} for x in r["added"]]
                out["failed"] += r["failed"]
            else:
                out["added"].append(shelf.add_model(whom, creator, p, shelf.title(called), folder=where, shared=shared))
        except (ValueError, OSError, KeyError, IndexError, TypeError, RuntimeError, NotImplementedError, zipfile.BadZipFile, EOFError) as e:
            out["failed"].append({"name": os.path.basename(called), "why": str(e) if isinstance(e, ValueError) and str(e) else "it can't be read as a model"})

    if not name.lower().endswith(".zip"):
        one(path, name, folder)
        return out
    try:
        inside = shelf.models_in(path)
    except zipfile.BadZipFile:
        raise ValueError("that zip is damaged") from None
    if "template.json" in {n.rsplit("/", 1)[-1] for n in _names(path)}:          # a template file that lost its ending on the way
        one(path, name + ".template", folder)
        return out
    if not inside:
        raise ValueError("there is no model or template in that zip")
    for n in inside:
        with tempfile.TemporaryDirectory(prefix="shelf-") as d:
            try:
                p = shelf.take_out(path, n, d)
            except (ValueError, OSError, RuntimeError, NotImplementedError, EOFError, zipfile.BadZipFile) as e:
                out["failed"].append({"name": os.path.basename(n), "why": str(e) if isinstance(e, ValueError) else "it can't be unpacked"})
                continue
            one(p, n, "/".join(x for x in (folder, os.path.dirname(n)) if x))
    return out


def _names(path: str) -> list[str]:
    with zipfile.ZipFile(path) as z:
        return z.namelist()


def _add(req: Request) -> dict:
    """One file from a browser. A page with many sends them one by one, so each has its own progress and its own answer."""
    name = os.path.basename(unquote(req.headers.get("X-File-Name") or ""))
    if not name.lower().endswith(shelf.ENDS) or name.startswith("."):
        raise ValueError(f"use one of {', '.join(shelf.ENDS)}")
    with tempfile.TemporaryDirectory(prefix="shelf-") as d:
        path = os.path.join(d, "file" + os.path.splitext(name)[1].lower())
        with open(path, "wb") as f:
            f.write(req.body)
        return bring(req.app, path, name, req.query.get("folder", ""), req.query.get("shared") == "1")


def keep(app, ref: str, name: str | None = None) -> dict:
    """A print, a design or an uploaded file into the library, with the settings it was made with."""
    made, path, title = origin.locate(app.out, ref)
    source = find.Place(app.out).source(os.path.basename(path)) if ref.startswith("file:") else _source_of_print(app, ref)
    return shelf.add_model(*me(app), path, name or shelf.title(title), source=source, made=made)


def _source_of_print(app, ref: str) -> dict:
    """Creator and license of the file a print came from, so they are not lost on the way here."""
    if not ref.startswith("print:"):
        return {}
    try:
        with open(os.path.join(app.job_dir(ref[6:]), "plan.json"), encoding="utf-8") as f:
            return find.Place(app.out).source(json.load(f)["source"])
    except (OSError, ValueError, KeyError):
        return {}


def _ids(d: dict) -> list[str]:
    ids = d.get("ids") if isinstance(d.get("ids"), list) else [d.get("id")]
    if not 0 < len(ids) <= 1000:
        raise ValueError("pick something first")
    return [str(x) for x in ids]


def _edit(req: Request) -> dict:
    d, who = req.json(), me(req.app)[0]
    for i in _ids(d):
        store.edit(who, i, **{k: d[k] for k in ("name", "note") if isinstance(d.get(k), str)},
                   **({"collection": shelf.collection(d["collection"])} if isinstance(d.get("collection"), str) else {}))
    return {"ok": True}


def _share(req: Request) -> dict:
    """Pressed by a person only: showing something to others is theirs to decide."""
    d, who, out = req.json(), me(req.app)[0], {"done": 0, "failed": []}
    if d.get("on") is True:               # stopping is always theirs
        req.app.need("share")
    for i in _ids(d):
        try:
            store.share(who, i, d.get("on") is True, is_admin(req.app))
            out["done"] += 1
        except (ValueError, PermissionError) as e:
            out["failed"].append({"name": store.get(who, i)["name"], "why": str(e)})
    if out["failed"] and not out["done"]:
        raise ValueError(out["failed"][0]["why"])
    return out


def delete(app, ids: list[str]) -> dict:
    who = me(app)[0]
    for i in ids:                                 # all or nothing, so look first
        if not store.get(who, i)["mine"] and not is_admin(app):
            raise PermissionError("only the person who made this can delete it; hide it instead")
    for i in ids:
        store.delete(who, i, is_admin(app))
    return {"deleted": len(ids)}


def _mark(req: Request) -> dict:
    d, who = req.json(), me(req.app)[0]
    for i in _ids(d):                             # Bambuly's own templates can be starred and hidden too
        store.get(who, i) if store.is_id(i) else tools.get(i)
        store.mark(who, i, **{k: d[k] for k in ("star", "hide") if isinstance(d.get(k), bool)})
    return {"ok": True}


def _copy(req: Request) -> dict:
    return shelf.copy(*me(req.app), str(req.json().get("id")))


def _download(req: Request) -> Response:
    """Everything a person owns, or the ones they picked, under the names and folders they know."""
    who = me(req.app)[0]
    ids = [x for x in req.query.get("ids", "").split(",") if x]
    items = [store.get(who, i) for i in ids] if ids else [d for d in store.listing(who) if d["mine"]]
    f, used = tempfile.TemporaryFile(), set()
    with zipfile.ZipFile(f, "w", zipfile.ZIP_STORED) as z:
        for d in items:
            clean = "".join(c for c in d["name"] if c not in '\\/:*?"<>|' and c.isprintable()).strip(". ") or d["id"]
            stem = "/".join(x for x in ("Models" if d["kind"] == "model" else "Templates", d["collection"], clean) if x)
            n = 1
            while (at := stem + (f" {n}" if n > 1 else "")).lower() in used:
                n += 1
            used.add(at.lower())
            if d["kind"] == "model":
                z.write(store.path(who, d["id"]), at + os.path.splitext(d["file"])[1])
            elif not d["about"].get("script"):
                z.writestr(at + ".template", templates.share([d["id"]])[1])
    size = f.tell()
    f.seek(0)

    def parts():
        with f:
            while chunk := f.read(1 << 20):
                yield chunk
    return Response(b"", "application/zip", headers={"Content-Disposition": 'attachment; filename="Library.zip"', "Content-Length": str(size)}, stream=parts())


# ---- the folders of the NAS, for the admin

def _folder(req: Request) -> dict:
    req.app.need("admin")
    return library.waiting()


def _take(req: Request) -> dict:
    """One file from a connected folder. The page asks for them one by one, like an upload."""
    req.app.need("admin")
    d = req.json()
    path = library.inside(str(d.get("place")), str(d.get("path")))
    to = d.get("to") or {}
    who = (str(to["id"]), str(to.get("name") or "")) if to.get("id") else me(req.app)
    r = bring(req.app, path, os.path.basename(path), os.path.dirname(str(d["path"])), d.get("shared") is True, who)
    library.took(str(d["place"]), str(d["path"]), r["failed"][0]["why"] if r["failed"] and not r["added"] else None)
    return r


# ---- for agents

def _t_list(call: Call, query: str = "", show: str = "all", limit: int = 50) -> dict:
    rows = [shown(d) for d in store.listing(me(call.app)[0]) if d["kind"] == "model"]
    hits = [r for r in rows if all(w in f"{r['name']} {r['note']} {r['collection']}".lower() for w in query.lower().split())
            and (r["mine"] if show == "mine" else r["shared"] if show == "shared" else r["star"] if show == "starred" else r["hide"] if show == "hidden" else not r["hide"])]
    return {"models": [{k: r[k] for k in ("id", "name", "note", "collection", "mine", "shared", "creator", "adjustable", "size_mm", "licence") if r[k] not in (None, "")} for r in hits[:limit]],
            "more": max(0, len(hits) - limit)}


def _t_get(call: Call, id: str) -> list:
    who = me(call.app)[0]
    d = store.get(who, id)
    if d["kind"] != "model":
        raise ValueError("that is a template: read it with design_tool_details and use it with design_make")
    file, pic = shelf.use(who, id, call.app.uploads), os.path.join(store.folder(who, id), "picture.webp")
    return [words({**shown(d), "file": file, "link": call.link(store.path(who, id), file)}), *([picture(pic)] if os.path.isfile(pic) else [])]


def _t_add(call: Call, file: str | None = None, print: str | None = None, name: str | None = None, collection: str = "") -> dict:
    if (file is None) == (print is None):
        raise ValueError("give either file or print")
    if print:
        r = keep(call.app, f"print:{print}", name)
    else:
        path = call.file(file)
        r = bring(call.app, path, os.path.basename(path))
        if not r["added"]:
            raise ValueError(r["failed"][0]["why"])
        r = {**r["added"][0], **({"also": r["added"][1:]} if len(r["added"]) > 1 else {}), **({"failed": r["failed"]} if r["failed"] else {})}
    if collection or name:
        store.edit(me(call.app)[0], r["id"], name=name, collection=shelf.collection(collection) if collection else None)
    return r


def _t_edit(call: Call, id: str, star: bool | None = None, hide: bool | None = None, share: bool | None = None, **new) -> dict:
    who = me(call.app)[0]
    if share:
        raise ValueError(f"only a person can share something with others. They do it at {call.page('/library')}")
    if share is False:
        store.share(who, id, False)
    if "collection" in new:
        new["collection"] = shelf.collection(new["collection"])
    if new:
        store.edit(who, id, **new)
    if star is not None or hide is not None:
        store.get(who, id)
        store.mark(who, id, star, hide)
    return shown(store.get(who, id))


FEATURE = Feature("shelf", {
    "GET /api/shelf": _list,
    "GET /api/shelf/picture": _picture,
    "GET /api/shelf/file": _file,
    "GET /api/shelf/download": _download,
    "GET /api/shelf/folder": _folder,
    "POST /api/shelf/folder": _take,
    "POST /api/shelf/add": _add,
    "POST /api/shelf/keep": lambda r: keep(r.app, str(r.json().get("from")), r.json().get("name")),
    "POST /api/shelf/use": lambda r: {"upload": shelf.use(me(r.app)[0], str(r.json().get("id")), r.app.uploads)},
    "POST /api/shelf/edit": _edit,
    "POST /api/shelf/share": _share,
    "POST /api/shelf/mark": _mark,
    "POST /api/shelf/copy": _copy,
    "POST /api/shelf/delete": lambda r: delete(r.app, _ids(r.json())),
}, tools=[
    Tool("library_list", "Models kept in the library: the person's own and the ones others here share. Templates are in templates_list.", _t_list,
         {"query": text(), "show": one_of(("all", "mine", "shared", "starred", "hidden")), "limit": {"type": "integer", "minimum": 1, "maximum": 200}}, kind="read"),
    Tool("library_get", "One library model: its picture, facts and license, and the `file` name for print_prepare, open_model and the design tools.", _t_get, {"id": text()}, ("id",), "read"),
    Tool("library_add", "Keep something in the person's library so they find it again: a `file` in the app (a model, template file or zip) or a finished `print`, by its job name.", _t_add,
         {"file": text(), "print": text(), "name": text(), "collection": text("a folder name, such as Hooks")}),
    Tool("library_edit", "Rename a library model, add a note, put it in a collection, star or hide it, or stop sharing it. Only a person can start sharing.", _t_edit,
         {"id": text(), "name": text(), "note": text(), "collection": text(), "star": yes(), "hide": yes(), "share": yes()}, ("id",)),
    Tool("library_delete", "Delete one of the person's own library models for good. Only when they named it.", lambda call, id: delete(call.app, [id]), {"id": text()}, ("id",), "careful"),
])
