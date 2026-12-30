"""Nightly backups: when, of what, and who may go back to one. The copies themselves: tests/test_updater.py, with real containers."""
import contextlib
import json
import os
import socket
import sqlite3
import threading
import time
import types
from datetime import datetime

import pytest

from studio3d.app.features import backups, updates
from test_app import pytestmark as needs_web, serving
from test_people import add, first, ok
from test_updates import until


@contextlib.contextmanager
def helper(tmp, fails=None, old=False):
    """Stands in for rust/updater. `slow` holds a copy until it is cleared."""
    path, heard, slow = str(tmp / "b.sock"), [], threading.Event()
    now = {"state": "idle", "percent": 0, "why": None, "last": None} | ({} if old else {"copies": [], "copied": None, "restored": None})
    s = socket.socket(socket.AF_UNIX)
    s.bind(path), s.listen()

    def run():
        while True:
            try:
                c, _ = s.accept()
            except OSError:
                return
            with c:
                word = c.makefile().readline().strip()
                if word != "status":
                    heard.append(word)
                if now["state"] == "copying" and not slow.is_set():
                    at = int(time.time())
                    now.update(state="idle", why=fails, copied={"ok": not fails, "at": at, "why": fails})
                    if not fails:
                        now["copies"].insert(0, {"name": f"copy-{at}.tar.gz", "at": at, "size": 1234})
                if word.startswith("copy ") and not old:
                    now["state"] = "copying"
                elif word.startswith("restore "):
                    now["state"] = "restoring"
                elif word == "fetch" and now["state"] == "idle":
                    now["state"] = "fetching"
                c.sendall(json.dumps(now).encode() + b"\n")
    threading.Thread(target=run, daemon=True).start()
    try:
        yield types.SimpleNamespace(path=path, now=now, heard=heard, slow=slow)
    finally:
        s.close()


@pytest.fixture
def data(tmp_path, monkeypatch):
    d = tmp_path / "data"
    d.mkdir()
    monkeypatch.setenv("STUDIO3D_DATA", str(d))
    monkeypatch.setenv("STUDIO3D_CONFIG", str(d / "config"))
    monkeypatch.setattr(updates._it, "state", "idle")
    monkeypatch.setattr(updates._it, "back", None)
    return d


def test_when_one_is_due():
    w, at = dict(backups.USUAL), lambda d, h: datetime(2026, 12, d, h, 30)
    assert backups.due(at(30, 3), w, at(29, 3).timestamp())
    assert not backups.due(at(30, 3), w, at(30, 3).timestamp())
    assert not backups.due(at(30, 2), w, at(29, 3).timestamp())
    assert backups.due(at(30, 15), w, at(29, 3).timestamp())                 # the night was missed
    assert backups.due(at(30, 1), w, 0)
    assert not backups.due(at(30, 3), {**w, "on": False}, 0)


def test_a_database_that_is_written_to_is_copied_whole(data):
    (data / "config").mkdir(exist_ok=True)
    p = str(data / "config" / "chats.db")
    c = sqlite3.connect(p, check_same_thread=False, isolation_level=None)
    c.execute("pragma journal_mode = wal"), c.execute("create table t(a)"), c.execute("create table u(a)")
    stop = threading.Event()

    def write():
        n = 0
        while not stop.is_set():
            c.execute("begin"), c.execute("insert into t values(?)", (n,)), c.execute("insert into u values(?)", (n,)), c.execute("commit")
            n += 1
    t = threading.Thread(target=write)
    t.start()
    try:
        time.sleep(0.3)
        (data / "notes.db").write_text("no database")
        os.symlink(p, data / "link.db")
        for _ in range(5):
            backups.still(str(data))
    finally:
        stop.set(), t.join(), c.close()
    assert sorted(os.path.relpath(os.path.join(d, f), data / ".copy") for d, _, fs in os.walk(data / ".copy") for f in fs) == ["config/chats.db"]
    assert os.stat(data / ".copy").st_mode & 0o777 == 0o700
    with contextlib.closing(sqlite3.connect(data / ".copy" / "config" / "chats.db")) as k:
        a, b = k.execute("select (select count(*) from t), (select count(*) from u)").fetchone()
        assert a == b > 0 and k.execute("pragma integrity_check").fetchone() == ("ok",)


def test_it_says_how_it_went(data, tmp_path, monkeypatch):
    with helper(tmp_path) as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        b = backups.Backups()
        assert b.show()["last"] is None and b.show()["copies"] == []
        b.make()
        s = b.show()
        assert h.heard == ["copy 7"] and s["last"] and s["why"] is None and s["copies"][0]["kind"] == "made" and not (data / ".copy").exists()
        monkeypatch.setattr(updates._it, "state", "waiting")
        with pytest.raises(RuntimeError, match="under way"):
            b.make()


def test_it_says_why_not(data, tmp_path, monkeypatch):
    with helper(tmp_path, fails="there isn't enough space for a backup") as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        b = backups.Backups()
        b.make()
        assert b.show()["why"] == backups.Backups().show()["why"] == "There isn't enough space for a backup."


def test_an_updater_that_cannot_do_it_yet_shows_nothing(data, tmp_path, monkeypatch):
    with helper(tmp_path, old=True) as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        b = backups.Backups()
        assert b.show()["copies"] is None
        with pytest.raises(RuntimeError, match="isn't running"):
            b.begin()


def test_an_update_waits_for_a_backup(data, tmp_path, monkeypatch):
    main = types.SimpleNamespace(lock=threading.Lock(), out=str(tmp_path), agents=types.SimpleNamespace(unfinished=lambda: False))
    with helper(tmp_path) as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        h.slow.set()
        updates.helper("copy 7")
        u = updates.Updates()
        u.begin(main)
        time.sleep(1.5)
        assert h.now["state"] == "copying" and u.state == "downloading"
        h.slow.clear()
        until(lambda: h.now["state"] == "fetching")
        u.cancel()
        until(lambda: u.state == "idle")


@needs_web
def test_only_admins_and_with_the_same_care_as_an_update(tmp_path, monkeypatch):
    with helper(tmp_path) as h:
        (tmp_path / "cfg").mkdir()
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        monkeypatch.setenv("STUDIO3D_DATA", str(tmp_path / "cfg"))
        with serving(tmp_path) as go:
            me = first(go)
            _, ben = add(go, me, prints=True, chat=True)
            for path, body in (("", None), ("", {"on": False}), ("/now", {}), ("/restore", {"name": "x"}), ("/cancel", {})):
                assert go("/api/backups" + path, body, ben)[0] == 403 and go("/api/backups" + path, body)[0] == 401
            assert not h.heard
            s = ok(go("/api/backups", {"hour": 4, "keep": 14}, me))
            assert (s["on"], s["hour"], s["keep"]) == (True, 4, 14)
            for bad in ({"hour": 24}, {"hour": "3"}, {"keep": 1000}):
                assert go("/api/backups", bad, me)[0] == 400
            h.slow.set()
            assert ok(go("/api/backups/now", {}, me))["busy"]
            h.slow.clear()
            s = until(lambda: (x := ok(go("/api/backups", None, me)))["last"] and not x["busy"] and x)
            assert h.heard == ["copy 14"] and s["why"] is None
            assert go("/api/backups/restore", {"name": "../state.json"}, me)[0] == 400
            ok(go("/api/backups/restore", {"name": s["copies"][0]["name"]}, me))
            assert h.heard == ["copy 14"] and ok(go("/api/backups", None, me))["restoring"]["state"] == "waiting"      # the page is answered first
            until(lambda: h.heard == ["copy 14", "restore " + s["copies"][0]["name"]])
            assert ok(go("/api/backups", None, me))["restoring"]["state"] == "installing"
            assert ok(go("/api/updates", None, me))["state"] == "idle"
