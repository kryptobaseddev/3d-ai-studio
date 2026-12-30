"""The design tools: a form per tool, a finished model back."""
from __future__ import annotations

import mimetypes
import os
import secrets
import shutil
from urllib.parse import unquote

from ... import templates, tools as T
from ...easy import pipeline
from ...tools import core
from ..web import Feature, Request, Response

FILE_TYPES = [k for k in core.FILES if k != "model"]          # models go through /api/upload


def root(app) -> str:
    return os.path.join(app.out, "_tools")


def _catalog(req: Request) -> dict:
    c = T.catalog()
    m = templates.marks()
    for t in c["tools"]:
        at = templates.folder(t["id"])
        t["mine"] = bool(at and at[1] == "mine")
        t["star"], t["hide"] = t["id"] in m["star"], t["id"] in m["hide"]
        t["seen"] = int(os.stat(os.path.join(at[0], "template.json")).st_mtime) if at else 0
        t["keywords"] = t["keywords"].split()
        t["picture"] = os.path.isfile(core.picture_path(t["id"]))
        for p in t["params"]:
            if p.get("accept"):
                p["accept"] = ",".join(p["accept"])
    return c


def _make(req: Request) -> dict:
    d = req.json()
    t = T.get(str(d.get("tool")))
    params = dict(d.get("params") or {})
    for p in t.params:
        if p.type in core.FILES and params.get(p.name):
            params[p.name] = req.app.upload_path(str(params[p.name]))
    name = d.get("name")
    with req.app.lock:
        r = T.make(t.id, params, out=root(req.app), name=None if name in (None, "", t.id) else str(name)[:60])
        if (r.get("files") or {}).get("stl"):
            r["upload"] = core.hand_over(r["dir"], req.app.uploads)
    r.pop("dir", None)
    r.pop("params", None)                                     # holds paths on this computer
    if isinstance(r.get("result"), list):
        r["result"] = {x["label"]: x["value"] for x in r["result"]}
    if len({x["color"] for x in r.get("parts", ())}) > 1:
        r["notes"] = [*r["notes"], "Print this uses one colour. To print in colour, download the 3MF and open it in Bambu Studio."]
    return r


def _file(req: Request) -> Response:
    try:
        path = core.file_path(root(req.app), req.query.get("name", ""), req.query.get("file", ""))
        with open(path, "rb") as f:
            body = f.read()
    except (ValueError, FileNotFoundError):
        return Response(b'{"error": "not found"}', "application/json", 404)
    ext = os.path.splitext(path)[1]
    kind = {".stl": "model/stl", ".glb": "model/gltf-binary", ".3mf": "model/3mf"}.get(ext) or mimetypes.guess_type(path)[0]
    name = f"{req.query['name']}-{os.path.basename(path)}" if "/" in req.query["file"] else req.query["name"] + ext
    show = ext in (".png", ".jpg", ".glb") and "save" not in req.query
    return Response(body, kind or "application/octet-stream",
                    headers={} if show else {"Content-Disposition": f'attachment; filename="{name}"'})


def _picture(req: Request) -> Response:
    try:
        with open(core.picture_path(T.get(req.query.get("id", "")).id), "rb") as f:
            return Response(f.read(), "image/webp", headers={"Cache-Control": "private, max-age=86400"})
    except (ValueError, FileNotFoundError):
        return Response(b'{"error": "not found"}', "application/json", 404)


def _upload(req: Request) -> dict:
    name = os.path.basename(unquote(req.headers.get("X-File-Name") or "")).lstrip(".")
    ok = [e for k in FILE_TYPES for e in core.FILES[k]]
    if not name.lower().endswith(tuple(ok)):
        raise ValueError(f"use one of {', '.join(ok)}")
    if len(req.body) > 60 * 1024 * 1024:
        raise ValueError("that file is too big; keep it under 60 MB")
    stem, ext = os.path.splitext(name)
    name = f"{stem[:60]}-{secrets.token_hex(3)}{ext}"         # two photos called IMG_1.jpg must not swap places
    with open(os.path.join(req.app.uploads, name), "wb") as f:
        f.write(req.body)
    return {"upload": name}


def _piece(req: Request) -> dict:
    """Send one piece of a design to the print screen, for designs too big for one plate."""
    d = req.json()
    path = core.file_path(root(req.app), str(d.get("name")), str(d.get("file")))
    if not str(d["file"]).startswith("parts/"):
        raise ValueError("pick a piece")
    name = f"{d['name']}-{os.path.basename(path)}"
    shutil.copyfile(path, os.path.join(req.app.uploads, name))
    pipeline.keep_as_laid(os.path.join(req.app.uploads, name))
    return {"upload": name}


FEATURE = Feature("tools", {
    "GET /api/tools": _catalog,
    "POST /api/tools/make": _make,
    "POST /api/tools/piece": _piece,
    "GET /api/tools/file": _file,
    "GET /api/tools/picture": _picture,
    "POST /api/tools/upload": _upload,
})
