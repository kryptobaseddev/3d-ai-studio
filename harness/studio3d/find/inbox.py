"""Model files the person downloaded or added, with where they came from when the file says so.

Nothing is guessed: the site comes from the address the browser stored with the download, and the title,
creator and license from the 3MF itself (MakerWorld writes them in).
"""
from __future__ import annotations

import html
import os
import plistlib
import re
import shutil
import subprocess
import sys
import time
import zipfile

from ..easy.pipeline import EXTS
from ..rust import either
from . import licences, sites

DAYS = 14
MAX_INSIDE = 200 * 1024 * 1024
_WHERE = "com.apple.metadata:kMDItemWhereFroms"
_PICTURES = ("Auxiliaries/.thumbnails/thumbnail_3mf.png", "Auxiliaries/.thumbnails/thumbnail_middle.png",
             "Metadata/plate_1.png", "Metadata/thumbnail.png")
_known: dict[tuple, dict] = {}


def folder(given: str | None = None) -> str:
    return given or os.environ.get("STUDIO3D_DOWNLOADS") or os.path.expanduser("~/Downloads")


def _addresses(path: str) -> list[str]:
    """The addresses a browser stored with the file: Safari and Chrome on a Mac, Chrome on Linux."""
    try:
        if sys.platform == "darwin":
            r = subprocess.run(["/usr/bin/xattr", "-px", _WHERE, path], capture_output=True, text=True, timeout=5)
            got = plistlib.loads(bytes.fromhex("".join(r.stdout.split()))) if r.returncode == 0 else []
            return [x for x in got if isinstance(x, str)]
        if hasattr(os, "getxattr"):
            out = []
            for k in ("user.xdg.referrer.url", "user.xdg.origin.url"):
                try:
                    out.append(os.getxattr(path, k).decode("utf-8", "replace"))
                except OSError:
                    pass
            return out
    except (OSError, ValueError, subprocess.SubprocessError, plistlib.InvalidFileException):
        pass
    return []


def _origin(path: str) -> dict:
    found = {}
    for a in _addresses(path):
        site = sites.site_of(a)
        if site:
            link = sites.read_link(a)
            found.setdefault("site", site)
            if link["id"]:
                return {"site": site, "page": link["page"]}
    return found


def _written_inside(z: zipfile.ZipFile) -> dict:
    """Title, creator and license from a 3MF's first lines. The geometry after them can be huge, so it is not read."""
    try:
        with z.open("3D/3dmodel.model") as f:
            head = f.read(400_000).decode("utf-8", "replace").split("<resources", 1)[0]
    except (KeyError, zipfile.BadZipFile, NotImplementedError, RuntimeError, OSError):
        return {}
    tags = {k: html.unescape(html.unescape(v)).strip()[:300]
            for k, v in re.findall(r'<metadata\s+name="([^"]+)"[^>]*>([^<]*)</metadata>', head)}
    return {k: v for k, v in {"title": tags.get("Title"), "creator": tags.get("Designer"),
                              "licence": licences.explain(tags.get("License"))}.items() if v}


def _models_in(z: zipfile.ZipFile) -> list[str]:
    return [i.filename for i in z.infolist()
            if i.filename.lower().endswith(EXTS) and not i.is_dir() and 0 < i.file_size <= MAX_INSIDE
            and "__MACOSX" not in i.filename and not os.path.basename(i.filename).startswith(".")][:200]


def _wanted(name: str) -> bool:
    n = name.lower()
    return not n.startswith(".") and not n.endswith(".gcode.3mf") and n.endswith((*EXTS, ".zip"))


@either
def describe(path: str, where: str) -> dict | None:
    """One card for the screen, or None for a zip with no models in it."""
    st = os.stat(path)
    key = (path, st.st_mtime_ns, st.st_size)
    if key not in _known:
        name = os.path.basename(path)
        d = {"file": name, "where": where, "modified": st.st_mtime, "title": os.path.splitext(name)[0].replace("+", " ").replace("_", " "),
             "site": None, "page": None, "creator": None, "licence": None, "picture": False, "inside": []}
        try:
            if name.lower().endswith((".zip", ".3mf")):
                with zipfile.ZipFile(path) as z:
                    if name.lower().endswith(".zip"):
                        d["inside"] = _models_in(z)
                        if not d["inside"]:
                            return None
                    else:
                        d.update(_written_inside(z))
                        d["picture"] = any(p in z.NameToInfo for p in _PICTURES)
        except (zipfile.BadZipFile, OSError):
            return None                                    # still downloading, or broken
        d.update(_origin(path))
        if len(_known) > 500:
            _known.clear()
        _known[key] = d
    return dict(_known[key])


@either
def recent(downloads: str | None, days: float = DAYS, limit: int = 12) -> dict:
    where = folder(downloads)
    try:
        with os.scandir(where) as it:
            files = [(e.stat().st_mtime, e.path) for e in it if _wanted(e.name) and e.is_file()]
    except PermissionError:
        return {"watching": False, "files": [], "why": "This computer hasn't let the app look in Downloads. Add the file here instead."}
    except OSError:
        return {"watching": False, "files": [], "why": "The app can't see a Downloads folder where it runs. Add the file here instead."}
    out = []
    for modified, path in sorted(files, reverse=True):
        if modified < time.time() - days * 86400 or len(out) == limit:
            break
        try:
            if d := describe(path, "downloads"):
                out.append(d)
        except OSError:
            continue
    return {"watching": True, "files": out}


def locate(where: str, name: str, downloads: str | None, added: str) -> str:
    """The only way a name becomes a path: it must be a model file directly inside one of two folders."""
    base = {"downloads": folder(downloads), "added": added}.get(where)
    p = os.path.join(base, os.path.basename(name or "")) if base else ""
    if not base or name != os.path.basename(name or "") or not _wanted(name) or not os.path.isfile(p):
        raise FileNotFoundError("that file is gone")
    return p


def picture(path: str) -> bytes:
    with zipfile.ZipFile(path) as z:
        for p in _PICTURES:
            if p in z.NameToInfo and z.NameToInfo[p].file_size < 8_000_000:
                return z.read(p)
    raise FileNotFoundError("no picture")


def _free_name(folder_: str, name: str, same) -> str:
    """Keep the name, unless another model already has it."""
    stem, ext = os.path.splitext(name)
    for n in range(1, 1000):
        p = os.path.join(folder_, f"{stem}-{n}{ext}" if n > 1 else name)
        if not os.path.exists(p) or same(p):
            return p
    raise ValueError("too many files with that name")


def _same_as(path: str):
    def same(p):
        if os.path.getsize(p) != os.path.getsize(path):
            return False
        with open(p, "rb") as a, open(path, "rb") as b:
            while x := a.read(1 << 20):
                if x != b.read(1 << 20):
                    return False
        return True
    return same


@either
def bring_in(path: str, inside: str | None, uploads: str) -> str:
    """Copy a model, or one model out of a zip, to where printing reads from. Returns its new name."""
    os.makedirs(uploads, exist_ok=True)
    zipped = path.lower().endswith(".zip")
    if zipped:
        with zipfile.ZipFile(path) as z:
            names = _models_in(z)
            inside = inside or (names[0] if len(names) == 1 else None)
            if inside not in names:
                raise ValueError("choose which model you want from the zip")
            tmp = os.path.join(uploads, f".part-{os.getpid()}-{time.time_ns()}")
            left = MAX_INSIDE
            try:
                with z.open(inside) as src, open(tmp, "wb") as dst:
                    while chunk := src.read(1 << 20):
                        left -= len(chunk)
                        if left < 0:
                            raise ValueError("that model is too big")
                        dst.write(chunk)
                to = _free_name(uploads, clean(inside), _same_as(tmp))
                os.replace(tmp, to)
            finally:
                if os.path.exists(tmp):
                    os.remove(tmp)
    else:
        to = _free_name(uploads, clean(path), _same_as(path))
        shutil.copyfile(path, to)
    return os.path.basename(to)


def put(name: str, body: bytes, folder_: str) -> str:
    os.makedirs(folder_, exist_ok=True)
    tmp = os.path.join(folder_, f".part-{os.getpid()}-{time.time_ns()}")
    try:
        with open(tmp, "wb") as f:
            f.write(body)
        to = _free_name(folder_, clean(name), _same_as(tmp))
        os.replace(tmp, to)
    finally:
        if os.path.exists(tmp):
            os.remove(tmp)
    return os.path.basename(to)


def clean(name: str) -> str:
    """A safe file name out of whatever a site or zip called it."""
    stem, ext = os.path.splitext(re.split(r"[/\\]", name)[-1])
    stem = re.sub(r"[^\w .()+-]", "_", stem).strip(" .")[:120]
    return (stem or "model") + ext.lower()
