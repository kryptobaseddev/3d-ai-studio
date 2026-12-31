"""The library: models and templates people keep, bring in by the hundred, and share with others here.

`store` knows whose is what. This module reads the files: it checks each one, measures it and draws its picture, so the
store only gets results. Nothing taken in is ever run as code.
"""
from __future__ import annotations

import json
import os
import shutil
import tempfile
import threading
import zipfile

from .. import origin, rust
from ..easy import pipeline
from ..find import inbox
from . import store

ENDS = (*pipeline.EXTS, ".template", ".zip")
BIG, MANY = 2 << 30, 500                                  # what a zip may hold, unpacked, and how many files
_work = threading.Semaphore(2)                            # drawing pictures of a whole folder must not starve a print being made ready


def title(name: str) -> str:
    return " ".join(os.path.splitext(os.path.basename(name))[0].replace("_", " ").replace("-", " ").replace("+", " ").split())[:80] or "Model"


def collection(folder: str) -> str:
    """The folder a file was in, as words: "Hooks/Small" stays, "../" and hidden folders don't."""
    return "/".join(p for p in (folder or "").replace("\\", "/").split("/") if p.strip(". "))[:120]


@rust.either
def add_model(who: str, creator: str, path: str, name: str = "", *, folder: str = "", shared: bool = False, source: dict | None = None, made: dict | None = None) -> dict:
    """Keep a model file. One they already have is not kept twice."""
    if path.lower().endswith(".gcode.3mf") or not path.lower().endswith(pipeline.EXTS):
        raise ValueError(f"use one of {', '.join(pipeline.EXTS)}")
    sha = origin.digest(path)
    if had := store.same(who, sha):
        return {"id": had, "name": store.get(who, had)["name"], "kind": "model", "had": True}
    with _work, tempfile.TemporaryDirectory(prefix="shelf-") as draft:
        _not_a_bomb(path)
        mesh, notes = pipeline.load(path)
        card = {**{k: v for k, v in (inbox.describe(path, "library") or {}).items() if k in ("title", "creator", "licence", "site", "page") and v}, **{k: v for k, v in (source or {}).items() if v}}
        file = "model" + os.path.splitext(path)[1].lower()
        shutil.copyfile(path, os.path.join(draft, file))
        if pipeline.is_laid_out(path):
            pipeline.keep_as_laid(os.path.join(draft, file))
        made = made or origin.of(path)
        origin.note(os.path.join(draft, file), made)
        _picture(path, mesh, os.path.join(draft, "picture.webp"))
        about = {"size_mm": [round(float(x), 1) for x in mesh.extents], "notes": notes, "adjustable": origin.adjustable(made), "type": file[6:],
                 **{k: card[k] for k in ("creator", "licence", "site", "page") if k in card}}
        allowed = (about.get("licence") or {}).get("share") is not False
        iid = store.add(who, "model", name or title(path), draft, creator=creator, collection=collection(folder), file=file, sha=sha, about=about, shared=shared and allowed)
    return {"id": iid, "name": store.get(who, iid)["name"], "kind": "model", **({"kept_private": True} if shared and not allowed else {})}


def _not_a_bomb(path: str) -> None:
    if path.lower().endswith(".3mf"):
        try:
            with zipfile.ZipFile(path) as z:
                if sum(i.file_size for i in z.infolist()) > BIG:
                    raise ValueError("that model is too big")
        except zipfile.BadZipFile:
            raise ValueError("that file is damaged") from None


def _picture(path: str, mesh, to: str) -> None:
    """The picture a slicer or site put in the file, or one of the shape. A model without one is still a model."""
    import io

    from ..templates import small_picture
    from ..tools import core, export
    try:
        if path.lower().endswith(".3mf"):
            return small_picture(io.BytesIO(inbox.picture(path)), to)
    except Exception:
        pass
    try:
        shot = to + ".png"
        export.picture([(mesh, core.Part("model", None))], shot, 640)
        small_picture(shot, to)
        os.remove(shot)
    except Exception as e:
        print(f"no picture for {os.path.basename(path)}: {e}")


@rust.either
def models_in(path: str) -> list[str]:
    """What is worth taking out of a zip, by the names inside it."""
    with zipfile.ZipFile(path) as z:
        names = [i.filename for i in z.infolist() if not i.is_dir() and i.filename.lower().endswith((*pipeline.EXTS, ".template"))
                 and not i.filename.lower().endswith(".gcode.3mf") and "__MACOSX" not in i.filename and not os.path.basename(i.filename).startswith(".")]
    if len(names) > MANY:
        raise ValueError(f"that zip holds more than {MANY} models. Unpack it and add the folder")
    return names


@rust.either
def take_out(path: str, inside: str, folder: str) -> str:
    """One file out of a zip, counted while it unpacks because the size a zip claims can be a lie."""
    to, left = os.path.join(folder, inbox.clean(inside)), inbox.MAX_INSIDE
    with zipfile.ZipFile(path) as z, z.open(inside) as src, open(to, "wb") as dst:
        while chunk := src.read(1 << 20):
            left -= len(chunk)
            if left < 0:
                raise ValueError("that model is too big")
            dst.write(chunk)
    return to


@rust.either
def use(who: str, iid: str, uploads: str) -> str:
    """Copy a model to where printing and editing read from. Returns its name there."""
    d, path = store.get(who, iid), store.path(who, iid)
    name = inbox._free_name(uploads, inbox.clean(d["name"] + os.path.splitext(d["file"])[1]), inbox._same_as(path))
    shutil.copyfile(path, name)
    if pipeline.is_laid_out(path):
        pipeline.keep_as_laid(name)
    made = origin.of(path)
    origin.note(name, made if d["mine"] or _harmless(made) else None)
    return os.path.basename(name)


def _harmless(made: dict | None) -> bool:
    """May someone else open these settings? Never a script, nor a design that reads the maker's own files."""
    from ..tools import core
    try:
        t = core.get((made or {})["design"]["tool"])
    except (KeyError, TypeError, ValueError):
        return False
    return not any(p.type in (*core.FILES, "items") and made["design"]["params"].get(p.name) for p in t.params)


@rust.either
def copy(who: str, creator: str, iid: str) -> dict:
    """Somebody's shared item as one of your own. Credit stays with it."""
    d = store.get(who, iid)
    if d["mine"]:
        raise ValueError("that one is yours already")
    with tempfile.TemporaryDirectory(prefix="shelf-") as t:
        draft = os.path.join(t, "v")
        shutil.copytree(store.folder(who, iid), draft)
        about = dict(d["about"])
        if d["kind"] == "model" and not _harmless(origin.of(os.path.join(draft, d["file"]))):
            origin.note(os.path.join(draft, d["file"]), None)
            about["adjustable"] = False
        new = store.new_id(d["kind"])
        if d["kind"] == "template":
            p = os.path.join(draft, "template.json")
            with open(p, encoding="utf-8") as f:
                data = json.load(f)
            with open(p, "w", encoding="utf-8") as f:
                json.dump({**data, "id": new}, f, indent=1, ensure_ascii=False)
        about["by"] = about.get("by") or d["creator"]
        return {"id": store.add(who, d["kind"], d["name"], draft, iid=new, creator=creator, note=d["note"], file=d["file"], sha=d["sha"], about=about, copy_of=iid), "name": d["name"]}
