"""Knows the first account, and carries what people saved before there was a library into it. The old folders are kept, renamed."""
from __future__ import annotations

import json
import os
import shutil
import tempfile
import threading

from ..profiles import config_dir
from .. import rust
from . import store

NOBODY_YET = "main"                       # owns what the command line saves before anyone has signed in
_known: set[tuple] = set()
_lock = threading.Lock()


@rust.either
def first() -> tuple[str, str]:
    """The first account, for work done on this computer without signing in."""
    old_templates(who := store.fact("first") or NOBODY_YET, store.fact("first name") or "", os.path.join(config_dir(), "templates"))
    return who, store.fact("first name") or ""


@rust.either
def arrive(user: str, name: str, home: str, out: str) -> None:
    """Called for every request, so it has to be quick when there is nothing to do."""
    main = home == NOBODY_YET
    seen = (config_dir(), user, name, home, out)
    if seen in _known:
        return
    with _lock:
        if main:
            was = store.fact("first") or NOBODY_YET
            if was != user:                     # the first sign-in, or a new account after `app reset`
                store.rename(was, user)
                store.fact("first", user)
            store.fact("first name", name)
        old_templates(user, name, os.path.join(config_dir(), "templates") if main else os.path.join(out, "_templates"))
        _known.add(seen)


def old_templates(user: str, name: str, folder: str) -> None:
    """Templates used to be folders under their own name. Each becomes an item of its owner's, private until they share it."""
    if not os.path.isdir(folder):
        return
    from .. import templates
    ids = {}
    for old in sorted(os.listdir(folder)):
        path = os.path.join(folder, old, "template.json")
        if old.startswith(".") or not os.path.isfile(path):
            continue
        if had := store.was(user, old):         # stopped halfway the last time
            ids[old] = had
            continue
        try:
            with open(path, encoding="utf-8") as f:
                d = json.load(f)
            tid = store.new_id("template")
            with tempfile.TemporaryDirectory(prefix="shelf-") as t:
                draft = os.path.join(t, "v")
                shutil.copytree(os.path.dirname(path), draft)
                with open(os.path.join(draft, "template.json"), "w", encoding="utf-8") as f:
                    json.dump({**d, "id": tid}, f, indent=1, ensure_ascii=False)
                ids[old] = store.add(user, "template", str(d["name"]), draft, iid=tid, creator=name, about=templates.about(d), was=old, made=d.get("made"))
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as e:
            print(f"template {old} stays where it was: {e}")
    try:
        with open(os.path.join(folder, "marks.json"), encoding="utf-8") as f:
            m = json.load(f)
        for k in ("star", "hide"):
            for i in m.get(k, []):
                store.mark(user, ids.get(i, i), **{k: True})
    except (OSError, ValueError, AttributeError, TypeError):
        pass
    to, n = folder + "-before-library", 2
    while os.path.exists(to):
        to, n = f"{folder}-before-library-{n}", n + 1
    os.rename(folder, to)
