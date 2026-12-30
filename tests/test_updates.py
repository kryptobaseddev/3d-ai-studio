"""Noticing a newer version, and when the app may be replaced. The helper that replaces it: tests/test_updater.py."""
import contextlib
import http.server
import json
import os
import socket
import threading
import time
import types

import pytest

from studio3d.app.features import updates
from studio3d.easy import printer
from test_app import pytestmark as needs_web, serving
from test_people import add, first, ok

OLD, NEW = "a" * 40, "b" * 40
MINE = {"revision": OLD, "at": "2026-12-30T09:00:00Z"}


@contextlib.contextmanager
def registry(revision=NEW, at="2026-12-30T10:00:00.000Z", index=False):
    """Hands the description out by way of another address, as GHCR does, which must not see the sign-in."""
    asked = []

    class H(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            asked.append((self.path, self.headers.get("Authorization")))
            labels = {"org.opencontainers.image.revision": revision, "org.opencontainers.image.created": at, "org.opencontainers.image.source": "https://github.com/me/app"}
            kinds = {"amd64": "one", "arm64": "one"}
            r = {"/v2/me/app/manifests/edge": {"manifests": [{"digest": "att", "platform": {"os": "unknown"}}, *({"digest": d, "platform": {"os": "linux", "architecture": a}} for a, d in kinds.items())]}
                 if index else {"config": {"digest": "cfg"}}, "/v2/me/app/manifests/one": {"config": {"digest": "cfg"}}, "/store": {"config": {"Labels": labels}}}.get(self.path)
            if self.path.endswith("/blobs/cfg"):
                self.send_response(307)
                self.send_header("Location", "/store")
                return self.end_headers()
            self.send_response(200 if r else 404)
            self.end_headers()
            self.wfile.write(json.dumps(r).encode())

    s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    try:
        yield f"localhost:{s.server_port}/me/app:edge"
    finally:
        s.shutdown()


@contextlib.contextmanager
def helper(tmp, fails=None):
    """Stands in for rust/updater, with its three words."""
    path, now, heard = str(tmp / "u.sock"), {"state": "idle", "percent": 0, "why": None, "last": None}, []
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
                if word == "fetch":
                    now.update(state="fetching", percent=40)
                elif word == "install":
                    now.update(state="idle", why=fails or "nothing")
                c.sendall(json.dumps(now).encode() + b"\n")
    threading.Thread(target=run, daemon=True).start()
    try:
        yield types.SimpleNamespace(path=path, now=now, heard=heard)
    finally:
        s.close()


@pytest.mark.parametrize("index", [False, True])
def test_reads_the_newest_version(index):
    with registry(index=index) as name:
        assert updates.newest(name) == {"revision": NEW, "at": "2026-12-30T10:00:00.000Z", "source": "https://github.com/me/app"}


def test_what_counts_as_newer():
    new = {"revision": NEW, "at": "2026-12-30T10:00:00.000Z"}
    assert updates.is_newer(new, MINE)
    assert not updates.is_newer({**new, "revision": OLD}, MINE)
    assert not updates.is_newer({**new, "at": "2026-12-30T08:00:00Z"}, MINE)              # we run something newer than the tag
    assert updates.is_newer({**new, "at": None}, MINE)
    assert not updates.is_newer(new, {}) and not updates.is_newer({}, MINE)


def until(what, wait=15):
    end = time.monotonic() + wait
    while time.monotonic() < end:
        if r := what():
            return r
        time.sleep(0.1)
    raise AssertionError("it never came")


@pytest.fixture
def quiet(monkeypatch):
    """No printer, nothing sent a moment ago."""
    monkeypatch.setattr(printer, "_sent", 0.0)
    yield
    printer.hold(False)


def test_waits_for_everything_that_must_not_be_cut_off(quiet, tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")            # it looks inside; tests/test_bambu.py asks both versions
    from studio3d.app.server import Workspace
    main = Workspace(str(tmp_path / "out"))
    assert updates.waiting_for(main) is None
    with main.lock:
        assert "model" in updates.waiting_for(main)
    job = tmp_path / "out" / "_people" / "abcdefgh12" / "clip"
    job.mkdir(parents=True)
    (job / "ticket.json").write_text(json.dumps({"id": "x", "approved": False, "made": time.time(), "printer": "H3C"}))
    assert "yes or no" in updates.waiting_for(main)
    (job / "ticket.json").write_text(json.dumps({"id": "x", "approved": False, "made": time.time() - 3600, "printer": "H3C"}))
    assert updates.waiting_for(main) is None
    monkeypatch.setattr(printer, "now", lambda: [{"name": "H3C", "busy": True}])
    assert updates.waiting_for(main) == "the print on H3C"
    monkeypatch.setattr(printer, "now", lambda: [])
    with printer._sends():
        assert "being sent" in updates.waiting_for(main)
    assert "being sent" in updates.waiting_for(main)                      # until the printer itself says that it prints
    monkeypatch.setattr(printer, "_sent", 0.0)
    t = threading.Timer(60, print)
    t.start()
    monkeypatch.setitem(printer._cooling, ("H3C", "bed"), t)
    assert "heating" in updates.waiting_for(main)
    t.cancel()


def test_nothing_starts_while_it_is_replaced(quiet, tmp_path):
    printer.hold(True)
    for go in (lambda: printer.start(str(tmp_path)), lambda: printer.request_start("H3C", str(tmp_path)), lambda: printer.hands_on("H3C", "bed", 60)):
        with pytest.raises(printer.PrinterError, match="being updated"):
            go()


def test_an_update_waits_and_lets_go_when_it_fails(quiet, tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    main = types.SimpleNamespace(lock=threading.Lock(), out=str(tmp_path), agents=types.SimpleNamespace(unfinished=lambda: False))
    busy = [{"name": "H3C", "busy": True}]
    monkeypatch.setattr(printer, "now", lambda: busy)
    with helper(tmp_path, fails="the backup failed") as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        u = updates.Updates()
        u.begin(main), u.begin(main)
        until(lambda: h.heard == ["fetch"])
        h.now.update(state="ready")
        until(lambda: u.why == "the print on H3C")
        assert u.state == "waiting" and h.heard == ["fetch"]
        u.cancel()
        until(lambda: u.state == "idle")
        assert h.heard == ["fetch"] and u.why is None
        busy.clear()
        u.begin(main)
        until(lambda: h.now["state"] == "fetching")
        h.now.update(state="ready")
        until(lambda: u.state == "idle")
        assert h.heard == ["fetch", "fetch", "install"] and u.why == "The backup failed."
        assert not printer._held and not main.lock.locked()


@needs_web
def test_only_admins_at_the_page(tmp_path, monkeypatch):
    (tmp_path / "v.json").write_text(json.dumps(MINE))
    with registry() as name, helper(tmp_path) as h:
        for k, v in (("STUDIO3D_VERSION_FILE", str(tmp_path / "v.json")), ("STUDIO3D_IMAGE", name), ("STUDIO3D_UPDATES", h.path)):
            monkeypatch.setenv(k, v)
        with serving(tmp_path) as go:
            me = first(go)
            _, ben = add(go, me, prints=True, chat=True)
            for path, body in (("", None), ("/check", {}), ("/install", {}), ("/cancel", {})):
                assert go("/api/updates" + path, body, ben)[0] == 403 and go("/api/updates" + path, body)[0] == 401
            assert not h.heard
            s = ok(go("/api/updates/check", {}, me))
            assert s["new"]["revision"] == NEW and s["here"] == MINE and s["button"] and s["changes"].startswith("https://github.com/me/app/compare/aaaa")
            assert ok(go("/api/updates/install", {}, me))["state"] == "downloading"
            until(lambda: h.heard == ["fetch"])
