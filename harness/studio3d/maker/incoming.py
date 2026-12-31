"""Files a person puts in a chat, and models found on other sites.

A photo waits in `_maker/_attached/ID.jpg`. A model goes where every other model goes, `_uploads/NAME`, with its creator and license
kept by find.api.Place, and `_attached/ID.json` points to it. A zip with several models waits in Find's folder until one is chosen.
"""
from __future__ import annotations

import json
import os
import re
import secrets
import zipfile

from .. import keep
from ..find import api as find
from ..find import sites
from ..rust import either

ID = re.compile(r"[0-9a-f]{12}")
GONE = "that file was cleared away; ask the person to add it again"
FOUND = ("site", "id", "title", "creator", "page", "picture", "likes", "makes", "licence")


def _out(root: str) -> str:
    return os.path.dirname(os.path.abspath(root))


@either
def _point(root: str, d: dict) -> dict:
    folder, aid = os.path.join(root, "_attached"), secrets.token_hex(6)
    os.makedirs(folder, exist_ok=True)
    keep.write_json(os.path.join(folder, aid + ".json"), d)
    return {"attachment": aid, "kind": "zip" if d.get("inside") else "model", "name": d["name"]}


def take(root: str, name: str, data: bytes) -> dict:
    """A model or a zip of them, from the person's device."""
    folder = find.Place(_out(root)).added
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, f".part-{secrets.token_hex(8)}")
    try:
        with open(path, "xb") as f:
            f.write(data)
        return _take(root, name, path)
    finally:
        os.remove(path)


@either
def _take(root: str, name: str, path: str) -> dict:
    place = find.Place(_out(root))
    with open(path, "rb") as f:
        card = find.add(place, name, f.read())
    if len(card["inside"]) > 1:
        return _point(root, {"name": name[:120], "zip": card["file"], "inside": card["inside"]})
    upload = find.use(place, "added", card["file"])["upload"]
    os.remove(os.path.join(place.added, card["file"]))                # one copy is enough
    return _point(root, {"name": name[:120], "upload": upload})


@either
def have(root: str, upload: str) -> dict:
    """A model the app already keeps, such as one from the Library."""
    path = _upload(root, upload)
    return _point(root, {"name": os.path.basename(path), "upload": os.path.basename(path)})


def _upload(root: str, name: str) -> str:
    path = os.path.join(_out(root), "_uploads", os.path.basename(str(name)).lstrip("."))
    if not os.path.isfile(path):
        raise ValueError(GONE)
    return path


@either
def read(root: str, aid: str) -> dict | None:
    """What an attached model is, or None for a photo."""
    if not ID.fullmatch(aid or ""):
        raise ValueError(f"no attachment {aid!r}")
    try:
        with open(os.path.join(root, "_attached", aid + ".json"), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return None


@either
def path(root: str, d: dict, inside: str | None = None) -> str:
    if "zip" not in d:
        return _upload(root, d["upload"])
    if inside not in d["inside"]:
        raise ValueError(f"that zip holds several models; give `inside`, one of {d['inside'][:40]}")
    try:
        return _upload(root, find.use(find.Place(_out(root)), "added", d["zip"], inside)["upload"])
    except FileNotFoundError:
        raise ValueError(GONE) from None


@either
def said(root: str, aid: str) -> str:
    """One line for Claude. Names come from strangers, so they are quoted and short."""
    d = read(root, aid)
    if d is None:
        return f"Attached {'photo' if os.path.isfile(os.path.join(root, '_attached', aid + '.jpg')) else '3D file'}, id {aid}."
    if d.get("inside"):
        more = len(d["inside"]) - 40
        return f"Attached zip {json.dumps(d['name'])}, id {aid}, with {len(d['inside'])} models: {json.dumps(d['inside'][:40], separators=(',', ':'))}{f' and {more} more' if more > 0 else ''}."
    return f"Attached 3D file {json.dumps(d['name'])}, id {aid}, source {json.dumps('file:' + d['upload'])}.{_credit(_out(root), d['upload'])}"


def _credit(out: str, upload: str) -> str:
    c = credit(out, upload)
    return f" Its credit: {json.dumps(c, separators=(',', ':'))}." if c else ""


@either
def credit(out: str, upload: str) -> dict:
    """Whose model it is, when that is known. A title alone is no credit."""
    s = find.Place(out).source(upload)
    got = {**{k: s.get(k) for k in ("creator", "site", "page")}, "license": (s.get("licence") or {}).get("plain")}
    return {k: v for k, v in {"title": s.get("title"), **got}.items() if v} if any(got.values()) else {}


@either
def about_3mf(path: str) -> str | None:
    """What is lost when a 3MF becomes one plain shape. Only looks; it doesn't build anything."""
    if not path.lower().endswith(".3mf"):
        return None
    colors, objects = set(), 0
    try:
        with zipfile.ZipFile(path) as z:
            names = z.namelist()
            if "Metadata/model_settings.config" in names:
                colors |= set(re.findall(rb'key="extruder"\s+value="(\d+)"', z.read("Metadata/model_settings.config")))
            for n in names:
                if not n.lower().endswith(".model"):
                    continue
                tail = b""
                with z.open(n) as f:
                    while chunk := f.read(1 << 20):
                        part = tail + chunk
                        if len(colors) < 2 and re.search(rb"(paint_color|mmu_segmentation)=\"[^\"]", part):
                            colors |= {b"painted", b"plain"}
                        if n.lower() == "3d/3dmodel.model":
                            objects += len(re.findall(rb"<item\b", part)) - len(re.findall(rb"<item\b", tail))
                        tail = part[-40:]
    except (zipfile.BadZipFile, KeyError, OSError):
        return None
    has = [w for w, yes in (("several colors", len(colors) > 1), (f"{objects} separate objects", objects > 1)) if yes]
    return f"The file has {' and '.join(has)}. This is its plain shape in one piece. To keep them, use `plate` with the source instead." if has else None


# ---- models on other sites

def search(work, words: str, page: int = 1, sort: str = "relevant") -> dict:
    work.emit(type="working", text="Looking for models")
    r = find.run("search", {"query": words, "page": page, "sort": sort}, work.out)
    if "site" in r:                                                    # a pasted address
        m = r.get("model")
        if m:
            work.emit(type="found", words=m["title"], results=[_card(m)], sites=[])
            return {**_card(m), "license": (m.get("licence") or {}).get("plain"), "files": [{k: f[k] for k in ("id", "name", "size")} for f in m["files"][:60]]}
        if r["can_import"]:
            return {"link": r["page"], "can_import": True, "next": "get_model with this link. It works if it is the address of a file"}
        work.emit(type="found", words=words[:200], results=[], sites=[{"name": r["name"], "url": r["page"], "tip": r["tip"]}])
        return {"link": r["page"], "site": r["name"], "can_import": False, "they_do": r["tip"]}
    hits = r["results"][:12]
    if hits:
        work.emit(type="found", words=words[:200], results=[_card(x) for x in hits], sites=[])
    return {"results": [{**{k: x.get(k) for k in ("site", "id", "title", "creator", "page", "makes")}, "can_import": True,
                         "license": (x.get("licence") or {}).get("plain")} for x in hits],
            "more": r["more"], "problem": r["problem"], "search_pages": {s["name"]: s["url"] for s in r["sites"] if s["searches"]},
            **({} if r["connected"] else {"note": "Thingiverse isn't connected, so it gave nothing. Connecting it once, in Settings, is free."})}


def _card(m: dict) -> dict:
    return {**{k: m.get(k) for k in FOUND}, "can_import": True}


def fetch(work, link: str | None = None, model: str | None = None, file: str | None = None) -> str | dict:
    """Bring one in. Returns its name in _uploads, or what there is to choose from."""
    if link and file and not model:                                    # a page, and the file they chose on it
        model = sites.read_link(link)["id"]
    if not link and not (model and file):
        raise ValueError("give a link, or model and file")
    work.emit(type="working", text="Getting the model")
    r = find.run("import", {"model": model, "file": file} if model and file else {"link": link}, work.out)
    if not (c := r.get("choose")):
        return r["upload"]
    if "files" in c:
        return {"choose": [{k: f[k] for k in ("id", "name")} for f in c["files"][:60]], "model": c["model"], "next": "get_model with model and file"}
    a = _point(work.root, {"name": c["file"], "zip": c["file"], "inside": c["inside"]})
    return {"choose": c["inside"][:60], "file": a["attachment"], "next": "use_file with file and inside"}
