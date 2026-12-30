"""Folders of the computer or NAS the app may read: models to print, and models and templates to bring into the library.

STUDIO3D_MODELS and STUDIO3D_TEMPLATES name them. In Docker they are where compose.nas.yaml mounts the NAS's own folders, and
STUDIO3D_MODELS_NAME and so on carry the names people know them by."""
from __future__ import annotations

import json
import os
import shutil
import threading
import time

from ...easy.pipeline import EXTS
from ...find import inbox
from ...profiles import config_dir
from ..web import Feature, Request, Tool, text

SKIP = ("@", "#", ".", "$")                       # a NAS's own thumbnails, recycle bin and hidden folders
MOST, SECONDS, SHOWN, WAITING = 20_000, 4.0, 200, 5000
ENDS = (*EXTS, ".template", ".zip")
_taking = threading.Lock()


def _named(kind: str) -> str | None:
    """The folder's path, or None when nobody chose one: Docker always mounts something, so there an empty name means unset."""
    if os.environ.get(f"STUDIO3D_{kind.upper()}_NAME") == "":
        return None
    return os.environ.get(f"STUDIO3D_{kind.upper()}") or None


def root(kind: str) -> str | None:
    d = _named(kind)
    return os.path.realpath(d) if d and os.path.isdir(d) and os.access(d, os.R_OK | os.X_OK) else None


def models(query: str = "") -> dict:
    """Model files in the folder and the folders inside it, newest first."""
    top = root("models")
    if not top:
        return {"connected": False, "files": [], "more": 0}
    words, out, seen, end = query.lower().split(), [], 0, time.monotonic() + SECONDS
    for where, folders, names in os.walk(top):
        folders[:] = [f for f in folders if not f.startswith(SKIP)]
        for n in names:
            seen += 1
            if n.startswith(SKIP) or not n.lower().endswith(EXTS) or n.lower().endswith(".gcode.3mf"):
                continue
            path = os.path.join(where, n)
            rel = os.path.relpath(path, top)
            if os.path.islink(path) or not all(w in rel.lower() for w in words):
                continue
            try:
                s = os.stat(path)
            except OSError:
                continue
            out.append({"path": rel, "name": n, "folder": os.path.dirname(rel), "size": s.st_size, "modified": s.st_mtime})
        if seen > MOST or time.monotonic() > end:
            break
    out.sort(key=lambda x: -x["modified"])
    return {"connected": True, "files": out[:SHOWN], "more": max(0, len(out) - SHOWN)}


def use(app, path: str) -> dict:
    """Copy one into the app's own files, so a print keeps working when the folder changes."""
    top = root("models")
    full = os.path.realpath(os.path.join(top or "/nowhere", str(path or "")))
    inside = top and os.path.commonpath([top, full]) == top
    if not inside or not full.lower().endswith(EXTS) or not os.path.isfile(full):
        raise FileNotFoundError("that model isn't in the folder any more")
    return {"upload": inbox.bring_in(full, None, app.uploads)}


def inside(kind: str, path: str) -> str:
    """The full path of one file in a connected folder, or an error: nothing outside it can be reached."""
    top = root(kind) if kind in ("models", "templates") else None
    full = os.path.realpath(os.path.join(top or "/nowhere", path or ""))
    if not top or os.path.commonpath([top, full]) != top or not full.lower().endswith(ENDS) or not os.path.isfile(full):
        raise FileNotFoundError("that file isn't in the folder any more")
    return full


def _brought() -> str:
    return os.path.join(config_dir(), "folder-taken.json")


def _taken() -> dict:
    try:
        with open(_brought(), encoding="utf-8") as f:
            d = json.load(f)
        return d if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def _key(s: os.stat_result) -> str:
    return f"{s.st_size}-{int(s.st_mtime)}"


def took(kind: str, path: str, why: str | None) -> None:
    """Remember that a file was brought in, or why it couldn't be, until it changes."""
    s = os.stat(inside(kind, path))
    with _taking:
        d = {**_taken(), f"{kind}/{path}": {"file": _key(s), "why": why}}
        with open(_brought() + ".new", "w", encoding="utf-8") as f:
            json.dump(d, f)
        os.replace(_brought() + ".new", _brought())


def waiting() -> dict:
    """Files in the connected folders that are not in the library yet. Nothing is taken in until the admin says so."""
    done, out, seen, end, whole = _taken(), [], 0, time.monotonic() + SECONDS, True
    places = [k for k in ("models", "templates") if root(k)]
    for kind in places:
        top = root(kind)
        for where, folders, names in os.walk(top):
            folders[:] = sorted(f for f in folders if not f.startswith(SKIP))
            for n in names:
                seen += 1
                full = os.path.join(where, n)
                if n.startswith(SKIP) or not n.lower().endswith(ENDS) or n.lower().endswith(".gcode.3mf") or os.path.islink(full):
                    continue
                try:
                    s = os.stat(full)
                except OSError:
                    continue
                rel = os.path.relpath(full, top)
                was = done.get(f"{kind}/{rel}") or {}
                if was.get("file") == _key(s) and not was.get("why"):
                    continue
                out.append({"place": kind, "path": rel, "name": n, "folder": os.path.dirname(rel), "size": s.st_size,
                            "why": was.get("why") if was.get("file") == _key(s) else None})
            if seen > MOST or time.monotonic() > end:
                whole = False
                break
    out.sort(key=lambda x: (x["folder"].lower(), x["name"].lower()))
    return {"places": [{"id": k, "name": os.environ.get(f"STUDIO3D_{k.upper()}_NAME") or root(k)} for k in places], "files": out[:WAITING],
            "more": max(0, len(out) - WAITING), "whole": whole}


def storage(app) -> dict:
    """Where things are kept, and if those places can be used."""
    out = []
    for kind, path in (("data", app.out), ("models", _named("models")), ("templates", _named("templates"))):
        there = bool(path) and os.path.isdir(path) and os.access(path, os.R_OK | os.X_OK)
        name = os.environ.get(f"STUDIO3D_{kind.upper()}_NAME") or path
        out.append({"id": kind, "set": bool(path), "name": name, "ready": there and (kind != "data" or os.access(path, os.W_OK)),
                    "free": shutil.disk_usage(path).free if there else None})
    return {"places": out}


def _models_tool(call, query=""):
    return models(query)


FEATURE = Feature("library", {
    "GET /api/library": lambda r: models(r.query.get("q", "")),
    "POST /api/library/use": lambda r: use(r.app, r.json().get("path")),
    "GET /api/storage": lambda r: storage(r.app),
}, tools=[
    Tool("library_models", "Models in the person's own models folder, on their NAS or computer. Search by words in the file or folder name.",
         _models_tool, {"query": text()}, kind="read"),
    Tool("library_use", "Take a model from that folder, by its `path`, so it can be made ready with print_prepare. Returns its upload name.",
         lambda call, path: use(call.app, path), {"path": text()}, ("path",)),
])
