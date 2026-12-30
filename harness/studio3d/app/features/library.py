"""Folders of the computer or NAS the app may read: models to print, and template files to take in.

STUDIO3D_MODELS and STUDIO3D_TEMPLATES name them. In Docker they are where compose.nas.yaml mounts the NAS's own folders, and
STUDIO3D_MODELS_NAME and so on carry the names people know them by."""
from __future__ import annotations

import contextvars
import json
import os
import shutil
import threading
import time

from ... import templates
from ...easy.pipeline import EXTS
from ...find import inbox
from ...profiles import config_dir
from ..web import Feature, Request, Tool, text

SKIP = ("@", "#", ".", "$")                       # a NAS's own thumbnails, recycle bin and hidden folders
MOST, SECONDS, SHOWN = 20_000, 4.0, 200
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


def _brought() -> str:
    return os.path.join(config_dir(), "templates-taken.json")


def take_templates() -> dict:
    """They become everyone's, whoever happens to be asking: an empty context has no person in it."""
    return contextvars.Context().run(_take)


def _take() -> dict:
    """Take in template files put in the folder, each once. They go through the same checks as one a person opens."""
    top, path = root("templates"), _brought()
    with _taking:
        try:
            with open(path, encoding="utf-8") as f:
                done = json.load(f)
        except (OSError, ValueError):
            done = {}
        before = dict(done)
        try:
            names = sorted(os.listdir(top)) if top else ()
        except OSError:                           # not allowed in: Settings says so
            names = ()
        for n in names:
            full = os.path.join(top, n)
            if not n.lower().endswith(templates.END) or n.startswith(SKIP) or os.path.islink(full) or not os.path.isfile(full):
                continue
            try:
                s = os.stat(full)
            except OSError:
                continue
            key = f"{s.st_size}-{int(s.st_mtime)}"
            if done.get(n, {}).get("file") == key or time.time() - s.st_mtime < 3:       # still being copied in
                continue
            why = None
            if s.st_size > templates.MAX_ALL:
                why = "it is too big"
            else:
                try:
                    with open(full, "rb") as f:
                        r = templates.bring_in(f.read())
                    why = r["failed"][0]["why"] if r["failed"] else None
                except (ValueError, OSError) as e:
                    why = str(e) if isinstance(e, ValueError) else "it can't be read"
            done[n] = {"file": key, "why": why}
        if done != before:
            with open(path + ".new", "w", encoding="utf-8") as f:
                json.dump(done, f)
            os.replace(path + ".new", path)
        return {n: d["why"] for n, d in done.items() if d["why"] and top and os.path.exists(os.path.join(top, n))}


def _watch(app) -> None:
    def run():
        while True:
            try:
                take_templates()
            except Exception as e:                # a folder that went away comes back by itself
                print(f"templates folder: {e}")
            time.sleep(20)
    if _named("templates"):
        threading.Thread(target=run, daemon=True).start()


def storage(app) -> dict:
    """Where things are kept, and if those places can be used."""
    out = []
    for kind, path in (("data", app.out), ("models", _named("models")), ("templates", _named("templates"))):
        there = bool(path) and os.path.isdir(path) and os.access(path, os.R_OK | os.X_OK)
        name = os.environ.get(f"STUDIO3D_{kind.upper()}_NAME") or path
        out.append({"id": kind, "set": bool(path), "name": name, "ready": there and (kind != "data" or os.access(path, os.W_OK)),
                    "free": shutil.disk_usage(path).free if there else None})
    return {"places": out, "refused": [{"file": n, "why": w} for n, w in take_templates().items()]}


def _models_tool(call, query=""):
    return models(query)


FEATURE = Feature("library", {
    "GET /api/library": lambda r: models(r.query.get("q", "")),
    "POST /api/library/use": lambda r: use(r.app, r.json().get("path")),
    "GET /api/storage": lambda r: storage(r.app),
}, start=_watch, tools=[
    Tool("library_models", "Models in the person's own models folder, on their NAS or computer. Search by words in the file or folder name.",
         _models_tool, {"query": text()}, kind="read"),
    Tool("library_use", "Take a model from that folder, by its `path`, so it can be made ready with print_prepare. Returns its upload name.",
         lambda call, path: use(call.app, path), {"path": text()}, ("path",)),
])
