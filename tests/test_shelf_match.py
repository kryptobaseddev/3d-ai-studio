"""The library's records, kept by Rust (rust/shelf) and by Python: the same steps must leave the same things behind."""
import json
import os
import random
import sqlite3
import threading
import time

import pytest

from studio3d import rust
from studio3d.app.features import backups
from studio3d.profiles import config_dir
from studio3d.shelf import store
from studio3d.spools import store as spools, track

pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")


def test_the_same_steps_leave_the_same_library(tmp_path, monkeypatch):
    r = random.Random(int(os.environ.get("SHELF_SEED", 4)))
    pick = lambda *a: r.choice(a)                                                  # noqa: E731
    draft = tmp_path / "draft"
    (draft / "more").mkdir(parents=True)
    (draft / "model.stl").write_bytes(b"solid"), (draft / "more" / "é.txt").write_bytes(b"x" * 99)
    ids, seen = [], set()                                                          # [the id in Python's library, the one in Rust's]

    def side(on, what, args, new):
        home = tmp_path / f"side{on}"
        monkeypatch.setenv("STUDIO3D_CONFIG", str(home))
        monkeypatch.setenv("STUDIO3D_RUST", str(on))
        where = {pair[on]: n for n, pair in enumerate(ids)}                        # ids are random, so their order is too
        args = [ids[a[1]][on] if isinstance(a, tuple) else a for a in args]
        try:
            out = getattr(store, what)(*args, **new)
        except Exception as e:  # noqa: BLE001
            out = [type(e).__name__, str(e)]
        return out, [store.listing(w) for w in ("ann", "ben")], [{k: sorted(v, key=lambda i: str(where.get(i, i))) for k, v in store.marks(w).items()} for w in ("ann", "ben")]

    def plain(x, on):
        """Without what differs by nature: ids, times and folders."""
        x = json.dumps(x, sort_keys=True).replace(f"side{on}", "side")
        for n, pair in enumerate(ids):
            x = x.replace(pair[on], f"item{n}")
        def clean(v):
            if isinstance(v, dict):
                return {k: 0 if k in ("made", "changed") else clean(w) for k, w in v.items()}
            return [clean(w) for w in v] if isinstance(v, list) else v
        return clean(json.loads(x))
    for _ in range(400):
        who, other, i = pick("ann", "ben", "ben", ""), pick("ann", "ben"), ("id", r.randrange(len(ids))) if ids and r.random() < .95 else pick("m23456789abc", "../x", "", None, 5)
        yes, words = pick(True, False), pick("  A\t name\x1c with  é " + "x" * 90, "", "Hook", None)
        what, args, new = pick(*[("add", [who, pick("model", "template", "template", "odd"), words, str(draft)], {"shared": yes, "file": pick("model.stl", "", "gone.stl"), "sha": pick("a", "b", ""), "creator": "Ann " * pick(1, 40), "was": pick(None, "old"),
                                                                                     "about": pick(None, {"script": "x"}, {"licence": {"share": False}}, {"size_mm": [1.5, 2.0]}), "copy_of": pick(None, "m23456789abc")})] * 3,
                               *[("share", [who, i, yes, pick(True, False)], {})] * 3, ("get", [who, i, yes], {}), ("folder", [who, i, pick(None, 1, 2)], {}), ("path", [who, i], {}), ("same", [who, pick("a", "")], {}), ("versions", [i], {}),
                               ("renew", [who, i, str(draft), words], {"size_mm": [9.25]}), ("edit", [who, i], pick({"name": words}, {"note": "n\n n", "collection": "A/B"}, {"about": {"by": "Zoë"}}, {})),
                               ("delete", [who, i, yes], {}), *[("mark", [who, i if isinstance(i, tuple) else "wall-hook"], {"star": pick(None, True, False), "hide": pick(None, True, False)})] * 2,
                               ("was", [who, "old"], {}), ("fact", ["first", pick(None, "ann")], {}), *[("leave", [who, other], {})] * (r.random() < .2), *[("rename", [other, pick("ann", "ben")], {})] * (r.random() < .1))
        if what == "folder" and args[2]:
            args[2] = pick(1, 2)
        if r.random() < .02:                                                       # files that went missing
            for on in (0, 1):
                if isinstance(i, tuple):
                    (tmp_path / f"side{on}" / "studio3d" / "library" / ids[i[1]][on] / "v1" / "model.stl").unlink(missing_ok=True)
        got = [side(on, what, args, new) for on in (0, 1)]
        if what == "add" and isinstance(got[0][0], str):
            assert all(store.is_id(g[0]) and g[0][0] == args[1][0] for g in got)
            ids.append([g[0] for g in got])
            time.sleep(0.002)                                                      # so that newest first means the same in both
        a, b = (plain(g, on) for on, g in enumerate(got))
        assert a == b, (what, args, new)
        seen.add((what, isinstance(a[0], list) and a[0][:1] == ["PermissionError"]))
    assert len(seen) > 18
    trees = []
    for on in (0, 1):
        top = tmp_path / f"side{on}" / "studio3d" / "library"
        trees.append(plain(sorted([str(p.relative_to(top)), p.stat().st_mode, p.is_dir() or p.stat().st_mtime] for p in top.rglob("*")), on))
        assert os.stat(top.parent / "library.db").st_mode & 0o777 == 0o600
    assert sorted(trees[0]) == sorted(trees[1]) and len(trees[0]) > 20


def test_a_library_of_a_newer_version_stays_closed(tmp_path, monkeypatch):
    store.fact("a", "b")
    c = sqlite3.connect(os.path.join(config_dir(), "library.db"))
    c.execute("pragma user_version = 2"), c.close()
    assert store.fact("a") == "b"                                                  # already open here; the next start looks again
    os.rename(config_dir(), tmp_path / "studio3d")
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path))
    with pytest.raises(ValueError, match="newer version"):
        store.fact("a")


def test_a_backup_and_a_filament_update_at_the_same_moment(tmp_path, monkeypatch):
    """Python's SQLite and Rust's don't see each other's locks. When Python made the copy, every tenth of these failed."""
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path)), monkeypatch.setenv("STUDIO3D_SPOOLS_DB", str(tmp_path / "spools.db"))
    for i in range(60):
        spools.add({"material": "PETG", "color": f"#{i * 5000:06x}", "brand": "SUNLU", "left_g": 900, "notes": "x" * 300})
    store.fact("n", "0")
    wrong, wrote, stop = [], [0], threading.Event()

    def write():
        while not stop.is_set():
            try:
                track.observe("H3C", {"gcode_state": "RUNNING", "subtask_name": f"p{wrote[0]}", "mc_percent": 5}, [])
                store.fact("n", str(wrote[0]))
                wrote[0] += 1
            except Exception as e:  # noqa: BLE001
                wrong.append(repr(e))
    t = [threading.Thread(target=write) for _ in range(2)]
    [x.start() for x in t]
    try:
        for _ in range(150):
            backups.still(str(tmp_path))
            copies = [p for p in (tmp_path / backups.STILL).rglob("*") if p.is_file()]
            assert sorted(p.name for p in copies) == ["library.db", "spools.db"]
            for p in copies:
                c = sqlite3.connect(p)
                assert c.execute("pragma integrity_check").fetchone()[0] == "ok"
                c.close()
    finally:
        stop.set()
        [x.join() for x in t]
    assert not wrong and wrote[0] > 20
