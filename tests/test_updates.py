"""Noticing a newer version, and when the app may be replaced. The helper that replaces it: tests/test_updater.py."""
import contextlib
import http.server
import io
import json
import os
import socket
import threading
import time
import types

import pytest

from studio3d.app import work
from studio3d.app.features import updates
from studio3d.easy import printer
from test_app import pytestmark as needs_web, serving
from test_people import add, first, ok

OLD, NEW = "a" * 40, "b" * 40
MINE = {"revision": OLD, "at": "2026-12-30T09:00:00Z"}


@contextlib.contextmanager
def registry(revision=NEW, at="2026-12-30T10:00:00.000Z", index=False, more=None):
    """Hands the description out by way of another address, as GHCR does, which must not see the sign-in."""
    asked = []

    class H(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            asked.append((self.path, self.headers.get("Authorization")))
            labels = {"org.opencontainers.image.revision": revision, "org.opencontainers.image.created": at, "org.opencontainers.image.source": "https://github.com/me/app",
                      "org.opencontainers.image.version": "latest", **(more or {})}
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


def test_reads_the_number_of_the_newest_version():
    good = "2026-12-30T09:50:00Z=2026.12.80/2026-12-30T09:55:00Z"
    with registry(more={"org.opencontainers.image.version": "2026.12.81", updates.NOTES: f"{good} x=<b>/y 2026-12-30T09:00:00Z=2026.12.79/soon 2026-12-30T09:00:00Z=2026.12/x"}) as name:
        new = updates.newest(name)
    assert new["version"] == "2026.12.81" and new["notes"] == {"2026-12-30T09:50:00Z": {"version": "2026.12.80", "at": "2026-12-30T09:55:00Z"}}
    for odd in ("<b>1</b>", 7, ["2026.12.81"]):
        with registry(more={"org.opencontainers.image.version": odd}) as name:
            assert "version" not in updates.newest(name)
    began = time.monotonic()
    with registry(more={"org.opencontainers.image.version": "2026.12.81", updates.NOTES: "1" * 500_000}) as name:
        assert updates.newest(name)["notes"] == {} and time.monotonic() - began < 5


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
    job = tmp_path / "out" / "clip"
    job.mkdir(parents=True)
    (job / "ticket.json").write_text(json.dumps({"id": "x", "approved": False, "made": time.time(), "printer": "H3C"}))
    monkeypatch.setattr(printer, "now", lambda: [{"name": "H3C", "busy": True}])
    assert updates.waiting_for(main) is None                              # a running print, and one waiting for a yes, carry on afterwards
    with printer._sends():
        assert "being sent" in updates.waiting_for(main)
    assert "being sent" in updates.waiting_for(main)                      # until the printer itself says that it prints
    monkeypatch.setattr(printer, "_sent", 0.0)
    t = threading.Timer(60, print)
    t.start()
    monkeypatch.setitem(printer._cooling, ("H3C", "bed"), t)
    assert updates.waiting_for(main) is None                              # it still goes off, after the restart
    t.cancel()
    with work.holding(main.lock):
        assert main.lock.locked() and updates.waiting_for(main) is None   # done again after the restart
    with main.lock:
        assert "model" in updates.waiting_for(main)


def test_waits_until_a_paid_order_is_written_down(quiet, tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")            # it looks inside; the same for Rust is in tests/test_chat_match.py
    """From Meshy taking the order until its number is in the chat's file: cut off there, the credits would be lost."""
    from studio3d.app.server import Workspace
    from studio3d.maker import extras, keys, meshy, tools
    main, seen, sent = Workspace(str(tmp_path / "out")), [], []

    def start(*a):
        sent.append(a)
        seen.append(updates.waiting_for(main))
        return "task-1"

    def look(task):
        assert kept[-1]["task"] == "task-1" and len(kept) == len(sent)     # written down before anything else is asked
        raise RuntimeError("enough")
    kept = []

    def emit(**e):
        if e["type"] == "task":
            seen.append(updates.waiting_for(main))
            kept.append(e)
    for name, fn in {"start": start, "start_picture": start, "_look": look, "balance": lambda: 100}.items():
        monkeypatch.setattr(meshy, name, fn)
    monkeypatch.setattr(extras, "call", lambda *a: seen.append(updates.waiting_for(main)) or [])
    keys.save("meshy", "msy_test_1")
    w = tools.Work(str(tmp_path / "chats"), "c", main.out, emit, wait_for_yes=False, may_spend=lambda: True)
    orders = [("sculpt", {"words": "a round owl", "longest_mm": 60}), ("make_picture", {"words": "a round owl"})]
    for name, inputs in orders:
        with pytest.raises(RuntimeError, match="enough"):
            w.run(name, inputs)
    w.run("use_extra", {"service": "meshy", "tool": "remesh_model", "inputs": {"id": "1"}})
    assert seen == ["Meshy to take an order"] * 5
    assert updates.waiting_for(main) == "Meshy to take an order"          # a moment longer, until the chat has it
    monkeypatch.setattr(meshy, "_paid", float("-inf"))
    assert updates.waiting_for(main) is None                              # not for the minutes Meshy works
    updates._hold(True)
    try:
        for name, inputs in [*orders, ("use_extra", {"service": "meshy", "tool": "remesh_model", "inputs": {"id": "1"}})]:
            with pytest.raises(RuntimeError, match="nothing was sent"):
                w.run(name, inputs)
        assert len(sent) == 2 and len(seen) == 5
    finally:
        updates._hold(False)


def test_nothing_starts_while_it_is_replaced(quiet, tmp_path):
    printer.hold(True)
    for go in (lambda: printer.start(str(tmp_path)), lambda: printer.request_start("H3C", str(tmp_path)), lambda: printer.hands_on("H3C", "bed", 60)):
        with pytest.raises(printer.PrinterError, match="being updated"):
            go()


def test_an_update_waits_and_lets_go_when_it_fails(quiet, tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    main = types.SimpleNamespace(lock=threading.Lock(), out=str(tmp_path), agents=types.SimpleNamespace(unfinished=lambda: False))
    main.lock.acquire()
    with helper(tmp_path, fails="the backup failed") as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        u = updates.Updates()
        u.begin(main), u.begin(main)
        until(lambda: h.heard == ["fetch"])
        h.now.update(state="ready")
        until(lambda: u.why == "a model that is being made")
        assert u.state == "waiting" and h.heard == ["fetch"]
        u.cancel()
        until(lambda: u.state == "idle")
        assert h.heard == ["fetch"] and u.why is None
        main.lock.release()
        u.begin(main)
        until(lambda: h.now["state"] == "fetching")
        h.now.update(state="ready")
        until(lambda: u.state == "idle")
        assert h.heard == ["fetch", "fetch", "install"] and u.why == "The backup failed."
        assert not printer._held and not main.lock.locked()


def test_a_busy_helper_is_not_given_up_on(quiet, tmp_path, monkeypatch, capsys):
    """Writing a new version to the disk can keep a small computer so busy that the helper answers late."""
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    ask, silent = updates.helper, []
    main = types.SimpleNamespace(lock=threading.Lock(), out=str(tmp_path), agents=types.SimpleNamespace(unfinished=lambda: False))
    with helper(tmp_path, fails="the backup failed") as h:
        monkeypatch.setenv("STUDIO3D_UPDATES", h.path)
        monkeypatch.setattr(updates, "helper", lambda word="status": ask(word) if not silent else None)
        u = updates.Updates()
        u.begin(main)
        until(lambda: h.heard == ["fetch"])
        silent.append(1)
        time.sleep(1.5)
        assert u.state == "downloading" and u.show()["button"]
        silent.clear()
        h.now.update(state="ready")
        until(lambda: u.state == "idle")
        assert h.heard == ["fetch", "install"] and u.why == "The backup failed."
        assert "while installing: The backup failed." in capsys.readouterr().err
        # while it is being replaced nothing may start, however long the helper is silent
        h.now.update(state="idle", why=None)
        monkeypatch.setattr(updates, "SILENT", 4)
        monkeypatch.setattr(updates, "helper", lambda word="status": None if silent else h.now.update(state="installing") or dict(h.now) if word == "install" else ask(word))
        u.begin(main)
        until(lambda: h.now["state"] == "fetching")
        h.now.update(state="ready")
        until(lambda: u.state == "installing")
        silent.append(1)
        time.sleep(1.5)
        assert u.state == "installing" and printer._held
        until(lambda: u.state == "idle")
        assert u.why == "The update helper did not finish." and not printer._held


def test_what_changed(monkeypatch, tmp_path):
    (tmp_path / "v.json").write_text(json.dumps(MINE))
    monkeypatch.setenv("STUDIO3D_VERSION_FILE", str(tmp_path / "v.json"))
    ours = updates._ours()
    assert ours == sorted(ours, key=lambda r: r["at"], reverse=True) and len({r["at"] for r in ours}) == len(ours)
    with open(os.path.join(updates.ROOT, "CHANGELOG.md"), encoding="utf-8") as f:       # a line written another way would silently be left out
        lines = f.read().splitlines()
    assert sum(x.startswith("## ") for x in lines) == len(ours) and sum(x.startswith("- ") for x in lines) == sum(len(r["items"]) for r in ours)

    top = "## 2030-01-02 03:04 Next\n- New: **Tea.** Makes <b>tea</b>.\n- Fixed: A leak.\n- Odd: no\nmore\n## 2030-99-99 03:04 Not a day\n- New: x\n"
    asked = []

    def answer(r, timeout):
        asked.append(r.full_url)
        if len(asked) == 1:
            raise OSError("no internet")
        return io.BytesIO((top + "\n".join(lines)).encode())

    monkeypatch.setattr(updates.urllib.request, "urlopen", answer)
    u = updates.Updates()
    mine = {**MINE, "version": None}
    assert u.changes() == {"here": mine, "new": None, "update": None, "coming": [], "releases": ours} and not asked
    u.new = {"revision": NEW, "at": "2026-12-30T10:00:00Z", "source": "https://github.com/me/app", "version": "2030.1.7",
             "notes": {"2030-01-02T03:04:00Z": {"version": "2030.1.6", "at": "2030-01-02T04:00:00Z"}}}
    new = {"revision": NEW, "at": "2026-12-30T10:00:00Z", "version": "2030.1.7"}
    assert u.changes() == {"here": mine, "new": new, "update": "unread", "coming": [], "releases": ours}
    s = u.changes()
    assert s["update"] == "read" and s["releases"] == ours and u.changes() == s
    assert s["coming"] == [{"at": "2030-01-02T03:04:00Z", "title": "Next", "version": "2030.1.6", "out": "2030-01-02T04:00:00Z", "items": [
        {"kind": "new", "name": "Tea.", "text": "Makes <b>tea</b>."}, {"kind": "fixed", "name": None, "text": "A leak."}]}]
    assert asked == [f"https://raw.githubusercontent.com/me/app/{NEW}/CHANGELOG.md"] * 2
    first_one = ours[-1]["at"]
    (tmp_path / "v.json").write_text(json.dumps({**MINE, "version": "2026.12.79", "notes": {first_one: {"version": "2026.12.62", "at": "2026-12-30T08:08:42Z"}}}))
    s = u.changes()
    assert s["here"]["version"] == "2026.12.79" and s["releases"][-1]["version"] == "2026.12.62" and s["releases"][-1]["out"] == "2026-12-30T08:08:42Z"
    assert s["releases"][0]["version"] is None and s["releases"][0]["out"] == ours[0]["at"]          # not known: the time in the file
    u.new, u.notes = {**u.new, "source": "https://example.com/me/app"}, ("", [])
    assert u.changes()["update"] == "unread" and len(asked) == 2


@needs_web
def test_only_admins_at_the_page(tmp_path, monkeypatch):
    (tmp_path / "v.json").write_text(json.dumps(MINE))
    with registry() as name, helper(tmp_path) as h:
        for k, v in (("STUDIO3D_VERSION_FILE", str(tmp_path / "v.json")), ("STUDIO3D_IMAGE", name), ("STUDIO3D_UPDATES", h.path)):
            monkeypatch.setenv(k, v)
        with serving(tmp_path) as go:
            me = first(go)
            _, ben = add(go, me, prints=True, chat=True)
            for path, body in (("", None), ("/changes", None), ("/check", {}), ("/install", {}), ("/cancel", {})):
                assert go("/api/updates" + path, body, ben)[0] == 403 and go("/api/updates" + path, body)[0] == 401
            assert not h.heard
            s = ok(go("/api/updates/check", {}, me))
            assert s["new"]["revision"] == NEW and s["here"] == {**MINE, "version": None} and s["button"] and s["changes"].startswith("https://github.com/me/app/compare/aaaa")
            assert ok(go("/api/updates/install", {}, me))["state"] == "downloading"
            until(lambda: h.heard == ["fetch"])
