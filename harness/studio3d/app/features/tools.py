"""The design tools: a form per tool, a finished model back."""
from __future__ import annotations

import json
import mimetypes
import os
import secrets
import shutil
from urllib.parse import unquote

from ... import templates, tools as T
from ...easy import pipeline
from ...tools import core, shapes
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, one_of, text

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
        t["adjustable"] = not templates.is_shape(t["id"])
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
        r = T.make(t.id, params, out=root(req.app), name=None if name in (None, "", t.id) else str(name)[:60], look=bool(d.get("look")))
        if (r.get("files") or {}).get("stl"):
            r["upload"] = core.hand_over(r["dir"], req.app.uploads)
    r.pop("dir", None)
    r.pop("params", None)                                     # holds paths on this computer
    if isinstance(r.get("result"), list):
        r["result"] = {x["label"]: x["value"] for x in r["result"]}
    if len({x["color"] for x in r.get("parts", ())}) > 1:
        r["notes"] = [*r["notes"], "Print this uses one color. To print in color, download the 3MF and open it in Bambu Studio."]
    return r


def _file(req: Request) -> Response:
    try:
        path = core.file_path(root(req.app), req.query.get("name", ""), req.query.get("file", ""))
        with open(path, "rb") as f:
            body = f.read()
    except (ValueError, FileNotFoundError):
        return Response(b'{"error": "not found"}', "application/json", 404)
    ext = os.path.splitext(path)[1]
    kind = {".stl": "model/stl", ".glb": "model/gltf-binary", ".3mf": "model/3mf", ".step": "model/step"}.get(ext) or mimetypes.guess_type(path)[0]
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


def _font(req: Request) -> Response:
    try:
        with open(shapes.font_file(req.query.get("id", "")), "rb") as f:
            return Response(f.read(), "font/ttf", headers={"Cache-Control": "private, max-age=2592000"})
    except ValueError:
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


# ---- for agents

def _t_make(call: Call, tool: str | None = None, params: dict | None = None, name: str | None = None, change: str | None = None) -> list:
    if not tool and not change:
        raise ValueError("give tool, or change")
    out, params = os.path.join(call.app.out, "_designs"), dict(params or {})
    if not tool:
        with open(os.path.join(core.folder_of(out, change), "design.json"), encoding="utf-8") as f:
            tool = json.load(f)["tool"]
    for p in T.get(tool).params:
        if p.type in core.FILES and params.get(p.name):
            params[p.name] = call.file(str(params[p.name]))
    with call.app.lock:
        r = T.make(tool, params, out=out, name=name, change=change)
    files = r.get("files") or {}
    if files.get("stl"):
        r["file"] = core.hand_over(r["dir"], call.app.uploads)
    r["links"] = {k: call.link(os.path.join(r["dir"], v), f"{r['name']}-{os.path.basename(v)}") for k, v in files.items() if isinstance(v, str)}
    r["pieces"] = [_keep_piece(call, r, p) for p in files.get("pieces") or []]
    shown = [picture(os.path.join(r["dir"], files[k])) for k in ("preview", "photo") if files.get(k)]
    return [words({k: v for k, v in r.items() if k not in ("dir", "params", "files") and v != []}), *shown]


def _keep_piece(call: Call, r: dict, piece: str) -> str:
    """Each loose piece can be printed by itself, by this file name."""
    name = f"{r['name']}-{os.path.basename(piece)}"
    shutil.copyfile(os.path.join(r["dir"], piece), os.path.join(call.app.uploads, name))
    pipeline.keep_as_laid(os.path.join(call.app.uploads, name))
    return name


FEATURE = Feature("tools", {
    "GET /api/tools": _catalog,
    "POST /api/tools/make": _make,
    "POST /api/tools/piece": _piece,
    "GET /api/tools/file": _file,
    "GET /api/tools/picture": _picture,
    "GET /api/tools/font": _font,
    "POST /api/tools/upload": _upload,
}, tools=[
    Tool("design_tools", "Search over 100 ready-made design tools, and the person's own templates, before modeling from scratch: name signs, keychains, picture charms, cookie "
         "cutters, lithophanes, boxes, jars, drawers, brackets, bolts, dice, jigsaws, flexi toys, costume parts, changes to a model "
         "(split, hollow, add text, texture, mold, stand) and shop math. Plain words; empty lists all.",
         lambda call, query="", group=None: {"tools": T.find(query, group), "groups": core.GROUPS},
         {"query": text(), "group": one_of(core.GROUPS)}, kind="read"),
    Tool("design_tool_details", "One design tool's settings, with defaults, limits and choices. Read this before design_make.",
         lambda call, id: T.get(id).public(), {"id": text()}, ("id",), "read"),
    Tool("design_make", "Make a printable design with a design tool. Give only the settings that differ from the defaults; sizes are mm. "
         "File settings take a file's name in the app. Returns a picture: look at it before replying, and pass on `warnings` and `notes`. "
         "To adjust an earlier design, pass `change` with its name and only the new settings. Next: print_prepare with its `file`.", _t_make,
         {"tool": text(), "params": {"type": "object"}, "name": text(), "change": text("name of the earlier design")}),
])
