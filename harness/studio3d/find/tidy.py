"""Clearing out files that came in and are not needed any more.

Two kinds: files still waiting in _find/added and 3D files attached to a chat, and models in _uploads that nothing in the app
mentions. The first are cleared by themselves after STUDIO3D_KEEP_DAYS days (30; 0 turns it off). The second go only when a
person presses Clear, because someone may still want them. Nothing from the last day is ever touched.
"""
from __future__ import annotations

import contextlib
import json
import os
import threading
import time

from ..easy.pipeline import EXTS
from ..profiles import config_dir
from ..rust import either

DAY = 86400
BESIDE = (".as-is", ".origin")                             # kept next to a model, under its name
TEXT = (".json", ".jsonl", ".template", ".yaml")


def days() -> float:
    try:
        return max(0.0, float(os.environ.get("STUDIO3D_KEEP_DAYS") or 30))
    except ValueError:
        return 30.0


def _files(folder: str) -> list[os.DirEntry]:
    try:
        with os.scandir(folder) as it:
            return [e for e in it if e.is_file(follow_symlinks=False)]
    except OSError:
        return []


def _old(e: os.DirEntry, than: float) -> bool:
    try:
        return e.stat().st_mtime < time.time() - than
    except OSError:
        return False


@either
def _waiting(out: str, than: float) -> list[str]:
    here = [e for e in _files(os.path.join(out, "_find", "added"))]
    here += [e for e in _files(os.path.join(out, "_maker", "_attached")) if e.name.lower().endswith((*EXTS, ".zip"))]
    here += [e for e in _files(os.path.join(out, "_uploads")) if e.name.startswith(".part-")]
    return [e.path for e in here if _old(e, than)]


@either
def _unused(out: str, than: float) -> list[str]:
    """Models no print, plate, design or chat mentions. Reads every note the app keeps, so a new kind of note counts too."""
    files = _files(os.path.join(out, "_uploads"))
    left = {e.name: e.path for e in files if not e.name.startswith(".") and not e.name.endswith(BESIDE) and _old(e, than)}
    skip = {os.path.join(out, "_people"), os.path.join(out, "_uploads"), os.path.join(out, "_find")}
    for top in (out, config_dir()) if left else ():
        for where, folders, names in os.walk(top):
            folders[:] = [f for f in folders if os.path.join(where, f) not in skip]
            for n in names:
                if not n.endswith(TEXT):
                    continue
                try:
                    with open(os.path.join(where, n), encoding="utf-8", errors="replace") as f:
                        text = f.read()
                except FileNotFoundError:
                    continue
                for name in [k for k in left if k in text or json.dumps(k)[1:-1] in text or json.dumps(k, ensure_ascii=False)[1:-1] in text]:
                    del left[name]
    gone = []
    for name, path in left.items():
        gone += [path, *(p for b in BESIDE if os.path.isfile(p := path + b))]
        if os.path.isfile(p := os.path.join(out, "_find", "sources", name + ".json")):
            gone.append(p)
    return gone


def _found(out: str) -> list[str]:
    return _waiting(out, DAY) + _unused(out, DAY)


def look(out: str) -> tuple[int, int]:
    """How many files Clear would remove, and their size."""
    sizes = []
    for p in _found(out):
        with contextlib.suppress(OSError):
            sizes.append(os.path.getsize(p))
    return len(sizes), sum(sizes)


def _remove(paths: list[str]) -> tuple[int, int]:
    n = size = 0
    for p in paths:
        with contextlib.suppress(OSError):
            b = os.path.getsize(p)
            os.remove(p)
            n, size = n + 1, size + b
    return n, size


def clear(out: str) -> tuple[int, int]:
    return _remove(_found(out))


def sweep(out: str) -> None:
    """The part that happens by itself, for everyone's folders."""
    if not days():
        return
    people = os.path.join(out, "_people")
    for home in [out, *(os.path.join(people, p) for p in (os.listdir(people) if os.path.isdir(people) else ()))]:
        _remove(_waiting(home, max(DAY, days() * DAY)))


def start(app) -> None:
    def every():
        while True:
            try:
                sweep(app.out)
            except OSError:
                pass                                     # the disk may be away; try again later
            time.sleep(6 * 3600)
    threading.Thread(target=every, daemon=True).start()
