"""The activity log: what may be written down, that nothing private ever is, that it never gets in the way, and who may read what."""
import contextlib
import json
import os
import random
import signal
import sqlite3
import subprocess
import sys
import threading
import time
import types

import pytest

from conftest import HOME
from studio3d import journal, notices
from studio3d.app import agents, front, people, server, work
from studio3d.app.features import backups, updates
from studio3d.app.server import App
from studio3d.app.web import Feature
from studio3d.easy import pipeline, printer
from studio3d.maker import room
from studio3d.spools import track
from test_app import ROOT, pytestmark as needs_web, site  # noqa: F401
from test_chat import app, errors, tool  # noqa: F401
from test_front import ask
from test_people import add, agent, first, ok

SECRETS = {"access code": "48213377", "number": 48213377, "Meshy key": "msy_Qk39vLx02TtPq", "Claude key": "sk-ant-api03-Zz81kLmQ", "bearer": "Bearer eyJhbGciOiJ9.e30.Qx7",
           "cookie": "session_token=Vb6hTq0pLw", "serial": "01P00A3B1700982", "address": "192.168.47.203", "MAC": "a4:cf:12:9e:07:5b", "host": "someones-nas.local",
           "email": "ada.byron@example.org", "person": "Ada Byron", "home path": "/Users/adabyron/prints", "model": "gift for ben.stl", "print": "Bens birthday clip"}
HIDDEN = "; ".join(str(v) for v in SECRETS.values())


def clean():
    journal.close()
    while not journal._queue.empty():
        journal._queue.get_nowait()
    journal._lost, journal._writer = 0, None
    track._was.clear()


@pytest.fixture(autouse=True)
def fresh(monkeypatch):
    clean()
    monkeypatch.setattr(journal, "GATHER", 0.05)
    token = journal.home.set(None)
    yield
    journal.home.reset(token)
    clean()


def db():
    return contextlib.closing(sqlite3.connect(os.path.join(journal.config_dir(), journal.FILE)))


def every(may=people.RIGHTS, who="main", **asked):
    assert journal.flush()
    return journal.read(who, may, **asked)["entries"]


def codes(**asked):
    """Newest first, without the start."""
    return [e["code"] for e in every(**asked) if e["code"] != "server.started"]


def saved(name="Shelf", model="h3c"):
    printer.save_printer(name, model, SECRETS["address"], SECRETS["serial"], SECRETS["access code"], allow_start=True)
    return name


# ---- what may be written

def test_the_table_is_plain_and_whole():
    for code, c in journal.CODES.items():
        assert c.kind in journal.KINDS and c.whose in ("app", "person", "printer") and c.says[0].isupper() and c.says.endswith(".") and "—" not in c.says, code
    used = set()
    for folder, ends in ((os.path.join(ROOT, "harness", "studio3d"), ".py"), (os.path.join(ROOT, "web", "src", "server"), ".ts")):
        for d, _, files in os.walk(folder):
            for n in files:
                if n.endswith(ends) and n != "journal.py":
                    text = open(os.path.join(d, n), encoding="utf-8").read()
                    used |= {c for c in journal.CODES if f'"{c}"' in text}
    own = {"server.started", "server.cut_off", "updates.finished", "log.skipped", "prints.finished", "prints.stopped"}       # written by the log itself, or put together
    assert set(journal.CODES) - used == own


def test_only_what_the_table_allows_is_kept():
    journal.begin()
    journal.note("printer.problem", printer=saved(), problem="0300-8000", level="print error", help="The nozzle is blocked.")
    journal.note("server.feature", feature="nonsense", error="TypeError: no")
    journal.note("no.such.code", x=1)
    journal.note("engine.stopped", exit=True)
    journal.note("engine.stopped", exit=99999)
    journal.note(None)
    skipped, engine, feature, problem, _ = every()
    assert problem["fields"] == {"problem": "0300-8000", "level": "print error"} and problem["printer"] == {"id": 1, "model": "h3c", "name": "Shelf"}
    assert feature["fields"] == engine["fields"] == {} and engine["count"] == 2 and skipped["fields"] == {"number": 2}


class Link:
    """A printer that says private things wherever it can."""
    online = True

    def __init__(self, state="RUNNING", problems=(), **raw):
        self.raw = {"gcode_state": state, "subtask_name": SECRETS["print"], "gcode_file": SECRETS["model"], "wifi_signal": SECRETS["MAC"], **raw}
        self._s = {"state": state, "job": SECRETS["print"], "filaments": [], "layer": raw.get("layer_num"), "minutes_left": raw.get("mc_remaining_time"),
                   "problems": [{"code": c, "level": lv, "help": HIDDEN} for c, lv in problems]}

    def summary(self):
        return self._s


def boom(*a, **k):
    raise OSError(HIDDEN)


def test_nothing_private_is_ever_written(tmp_path, monkeypatch):
    """Every kind of secret, through every place that writes to the log, and then the bytes on the disk."""
    journal.begin()
    name = saved(SECRETS["person"])
    for code, c in journal.CODES.items():
        for s in SECRETS.values():
            journal.note(code, printer=str(s), **{k: s for k in {*c.fields, "message", "at", "home"}})
            journal.note(code, printer=name, **{k: OSError(s) for k in {*c.fields, "message"}})
        journal.flush()
    for s in SECRETS.values():
        journal.note(s)
    problem = [("0300-8000", "print error"), (SECRETS["serial"], SECRETS["person"])]
    for x in (Link(), Link(problems=problem), Link("PAUSE"), Link("FINISH")):
        track.look(name, x)
    monkeypatch.setattr(notices, "look", boom)
    track.look(name, Link())
    stop = threading.Event()
    monkeypatch.setattr(track, "look", lambda *a: 1 / 0)
    for connect in (boom, lambda n: types.SimpleNamespace(online=True, wait_change=lambda v: 1)):
        t = threading.Thread(target=track._follow, args=(name, connect, stop), daemon=True)
        t.start()
        t.join(0.2)
    stop.set()
    monkeypatch.setattr(printer, "_ticket", lambda d: {"approved": True, "made": time.time(), "sha256": "", "printer": name, "material": "PLA", "slot": [0, 0]})
    for k, v in {"_sha": "", "link": None, "_ready": None, "_choose": None, "_save_ticket": None, "about": {"name": SECRETS["model"]}}.items():
        monkeypatch.setattr(printer, k, lambda *a, v=v: v)
    monkeypatch.setattr(printer, "_send_and_start", boom)
    with pytest.raises(OSError):
        printer._start(str(tmp_path))
    printer._count(name, SECRETS["model"], str(tmp_path / SECRETS["model"]), [])
    monkeypatch.setattr(printer, "link", lambda n: types.SimpleNamespace(summary=lambda: {"storage": None, "filaments": []}))
    monkeypatch.setattr(printer.brands, "on_printer", boom)
    printer.summary(name)
    with pytest.raises(OSError):
        pipeline._noted(boom)
    monkeypatch.setattr(pipeline, "bambu_exe", lambda: "x")
    assert pipeline._noted(lambda: {"sliced": False, "reason": HIDDEN, "exit": -9}) == {"sliced": False, "reason": HIDDEN}
    b = backups.Backups()
    monkeypatch.setattr(b, "_make", boom)
    monkeypatch.setattr(backups, "root", lambda: str(tmp_path))
    b._go()
    monkeypatch.setattr(updates, "newest", boom)
    monkeypatch.setattr(updates, "_theirs", boom)
    monkeypatch.setattr(updates, "is_newer", lambda *a: True)
    u = updates.Updates()
    u.look()
    u.new = {"revision": "b" * 40}
    u.changes()
    monkeypatch.setattr(u, "_run", boom)
    u._go(None)
    agents.explain(LookupError(HIDDEN))
    monkeypatch.setattr(front, "program", lambda: "/nowhere/" + SECRETS["person"])
    assert front.start(1, "x") is None
    from importlib import import_module as real
    monkeypatch.setattr(server.importlib, "import_module", lambda n: boom() if n.endswith("find") else real(n))
    server.load_features()
    (tmp_path / "_work").mkdir()
    (tmp_path / "_work" / "abcdefgh.json").write_text(json.dumps({"state": "working", "tries": 1, "at": 1, "asked": {}, "name": SECRETS["person"]}))
    space = server.Workspace(str(tmp_path))
    work.recover(space, boom)
    chat = room.Room(str(tmp_path)).new()
    monkeypatch.setattr(chat.work, "run", boom)
    assert list(chat.run("c1", "x", {}))[-1]["error"]
    monkeypatch.setattr(chat, "_write", lambda call, d: boom() if "result" in d else None)
    list(chat.run("c2", "x", {}))
    time.sleep(0.3)
    seen = {e["code"] for e in every(limit=100)}
    assert {"server.feature", "chat.step", "chat.unkept", "models.again_failed", "engine.fallback", "agents.failed", "updates.failed", "updates.notes", "updates.unread", "backups.failed", "slicing.failed",
            "filament.unread", "filament.uncounted", "filament.unfollowed", "prints.unsent", "printer.lost", "printer.problem", "prints.paused", "prints.report", "notifications.missed"} <= seen
    folder = journal.config_dir()
    files = [f for f in os.listdir(folder) if f.startswith(journal.FILE)]
    assert {"log.db", "log.db-wal"} <= set(files)
    raw = b"".join(open(os.path.join(folder, f), "rb").read() for f in files)
    assert b"printer.problem" in raw and b"OSError" in raw
    for what, s in SECRETS.items():
        for word in {str(s), *(w for w in str(s).split() if len(w) > 4 and w != "Bearer")}:
            assert word.encode() not in raw and word.encode("utf-16-le") not in raw, what
    with db() as c:
        assert "48213377" not in str(c.execute("select * from log").fetchall())
        assert 48213377 not in [x for r in c.execute("select * from log") for x in r]


# ---- what a print leaves behind

def test_a_print_from_start_to_end():
    journal.begin()
    name = saved()
    humid = {"ams": {"ams": [{"id": "0", "zone_info": [{"humidity_raw": "20"}]}]}}
    track.look(name, Link("PREPARE", **humid))
    track.look(name, Link(layer_num=3, total_layer_num=90, mc_remaining_time=12, mc_percent=4, **humid))
    track.look(name, Link("PAUSE", [("0300-8000", "print error")], layer_num=88, mc_remaining_time=2, **humid))
    track.look(name, Link(layer_num=89, mc_remaining_time=1, **humid))
    track.look(name, Link("FINISH", layer_num=90, mc_remaining_time=0, **humid))
    track.look(name, Link("FINISH", layer_num=90, **humid))
    assert sorted(codes()) == sorted(["prints.report", "prints.finished", "printer.cleared", "prints.paused", "printer.problem", "prints.report", "prints.started"])
    end, start = [e["fields"] for e in every() if e["code"] == "prints.report"]
    none = dict.fromkeys(("layer", "layers", "minutes_left", "percent", "drying"), False)
    assert start == {"when": "start", **none, "humidity": True}
    assert end == {**start, "when": "end", "layer": True, "minutes_left": True, "last_layer": 89, "last_minutes_left": 1}


@pytest.mark.parametrize("how, code", [("0300-400C", "prints.canceled"), ("0300-8000", "prints.stopped")])
def test_canceled_or_stopped(how, code):
    known, told = None, []
    for at, state in enumerate(("RUNNING", "RUNNING", "FAILED", "FAILED", "FAILED", "IDLE")):
        s = {"state": state, "job": "x", "problems": [{"code": how, "level": "print error", "help": "x"}] if state == "FAILED" else []}
        was = known
        known, n = notices.step(was, s, at * 10.0)
        told.append(notices.news(was, known, n, s))
    assert [t for t in told if t] == ["prints.started", code]


def test_each_printer_keeps_its_number():
    journal.begin()
    for n in ("One", "Two"):
        journal.note("printer.lost", printer=saved(n))
    assert [(e["printer"]["id"], e["printer"]["name"]) for e in every(part="printer")] == [(2, "Two"), (1, "One")]
    printer.remove_printer("Two")
    journal.note("printer.connected", printer=saved("Three", "a1"))
    journal.note("printer.connected", printer="Two")
    assert [(e["printer"]["id"], e["printer"]["model"], e["printer"]["name"]) for e in every(kind="info", part="printer")] == [(0, None, None), (3, "a1", "Three")]
    assert [e["code"] for e in every(printer=1)] == ["printer.lost"]


# ---- it never gets in the way

def test_a_full_queue_holds_nobody_up_and_is_counted():
    began = time.perf_counter()
    for _ in range(20_000):
        journal.note("server.web_stopped", exit=1)
    took = time.perf_counter() - began
    print(f"20,000 notes, 18,000 of them into a full queue: {took:.3f} s")
    assert took < 2
    journal.begin()
    e = {e["code"]: e for e in every()}
    assert e["log.skipped"]["fields"] == {"number": 18_000} and e["server.web_stopped"]["count"] == 2000


def test_a_locked_file_holds_nobody_up():
    journal.begin()
    assert codes() == []
    with db() as c:
        c.execute("begin immediate")
        began = time.perf_counter()
        for _ in range(500):
            journal.note("server.web_silent")
        assert time.perf_counter() - began < 0.5
        c.rollback()
    assert codes() == ["server.web_silent"]


def test_no_place_to_write_is_harmless(tmp_path, monkeypatch):
    (tmp_path / "file").write_text("")
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "file"))
    monkeypatch.setattr(journal, "AGAIN", 0)
    journal.begin()
    for _ in range(5):
        journal.note("server.web_silent")
    assert journal.flush() and journal._writer.is_alive()
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))          # the disk is back
    journal.note("server.web_silent")
    assert [(e["code"], e["fields"]) for e in every()] == [("log.skipped", {"number": 5}), ("server.web_silent", {}), ("server.started", {})]


@pytest.mark.skipif(os.name == "nt" or not hasattr(os, "geteuid") or os.geteuid() == 0, reason="root may write anywhere")
def test_a_folder_that_may_only_be_read_is_harmless():
    folder = journal.config_dir()
    os.chmod(folder, 0o500)
    try:
        journal.begin()
        journal.note("server.web_silent")
        assert journal.flush() and journal._writer.is_alive() and journal.read("main", people.RIGHTS)["entries"] == []
    finally:
        os.chmod(folder, 0o700)


def test_a_damaged_file_is_set_aside():
    path = os.path.join(journal.config_dir(), journal.FILE)
    for damage in (lambda f: f.write(b"not a database " * 1000), lambda f: (f.seek(4096), f.write(b"\xff" * 9000))):
        with open(path, "r+b" if os.path.exists(path) else "wb") as f:
            damage(f)
        journal.begin()
        journal.note("server.web_silent")
        assert codes() == ["server.web_silent"] and os.path.exists(os.path.join(journal.config_dir(), journal.BROKEN))
        os.remove(os.path.join(journal.config_dir(), journal.BROKEN))
        clean()


KILLED = """
import itertools, sys
from studio3d import journal
journal.GATHER = 0.02
journal.begin()
for i in itertools.count():
    journal.note("slicing.finished", seconds=i % 900000)
    if i % 200 == 0:
        journal.flush()
        print(i, flush=True)
"""


def test_killed_while_writing():
    env = {**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness")}
    for n in range(3):
        p = subprocess.Popen([sys.executable, "-c", KILLED], env=env, stdout=subprocess.PIPE, text=True)
        reached = 0
        while reached < 2000:
            reached = int(p.stdout.readline())
        time.sleep(random.random() / 20)
        p.send_signal(signal.SIGKILL)
        p.wait()
        reached = max([reached, *(int(x) for x in p.stdout.read().split())])
        with db() as c:
            assert c.execute("pragma integrity_check").fetchone()[0] == "ok"
            assert c.execute("select count(*) from log where code = 'slicing.finished'").fetchone()[0] >= (n + 1) * 2000
            assert c.execute("select max(cast(json_extract(fields, '$.seconds') as integer)) from log").fetchone()[0] >= reached
    journal.begin()
    assert "server.cut_off" in codes()


def test_thirty_days_and_a_size(monkeypatch):
    monkeypatch.setattr(journal, "MOST", 400_000)
    journal.begin()
    assert journal.flush()
    with db() as c, c:
        c.executemany("insert into log values (?,?,?,1,'server.web_silent',null,null,null,null,null,'{}')",
                      [(i, t, t) for i in range(9000) for t in [time.time() - (31 * 86400 if i < 100 else i)]])
    clean()
    journal.begin()
    journal.note("engine.stopped", exit=1)
    assert codes(part="engine") == ["engine.stopped"]
    with db() as c:
        assert c.execute("select min(last) from log").fetchone()[0] > time.time() - 30 * 86400
        assert 1000 < c.execute("select count(*) from log").fetchone()[0] < 9000 and journal._size(c) <= 400_000


def test_the_same_again_is_one_entry():
    journal.begin()
    name = saved()
    for _ in range(40):
        journal.note("printer.lost", printer=name, error=TimeoutError())
        journal.note("server.web_silent")
    journal.note("printer.lost", printer=name, error=RuntimeError())
    for _ in range(2):
        journal.note("prints.started", printer=name)
    got = [(e["code"], e["count"], e["fields"].get("error")) for e in every() if e["code"] != "server.started"]
    assert sorted(got) == sorted([("printer.lost", 40, "TimeoutError"), ("printer.lost", 1, "RuntimeError"), ("server.web_silent", 40, None), ("prints.started", 1, None), ("prints.started", 1, None)])
    e = next(e for e in every() if e["count"] == 40)
    assert e["last"] >= e["at"]


def test_a_start_says_how_the_last_one_ended(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_VERSION_FILE", str(tmp_path / "v.json"))

    def run(version, revision, stop=True):
        (tmp_path / "v.json").write_text(json.dumps({"version": version, "revision": revision * 40}))
        clean()
        journal.begin()
        if stop:
            journal.note("server.stopped")
        time.sleep(0.05)
        return [(e["code"], e["version"], e["fields"]) for e in every()]
    assert run("2026.12.80", "a") == [("server.stopped", "2026.12.80", {}), ("server.started", "2026.12.80", {})]
    got = run("2026.12.81", "b", stop=False)
    assert got[:2] == [("server.started", "2026.12.81", {}), ("updates.finished", "2026.12.81", {"before": "2026.12.80"})] and len(got) == 4
    assert [c for c, *_ in run("2026.12.81", "b")[:3]] == ["server.stopped", "server.started", "server.cut_off"]
    assert run(SECRETS["address"], "c")[0][1] == "ccccccc"               # no number: the start of the commit


# ---- who may read what

ANN, BEN = "annsfolder12", "bensfolder12"


@pytest.fixture
def filled():
    journal.begin()
    for who in (ANN, BEN, None):
        journal.home.set(who)
        journal.note("slicing.finished", seconds=1)
    journal.note("printer.lost", printer=saved())
    journal.note("backups.finished", seconds=1)
    assert journal.flush()


@pytest.mark.parametrize("may", [(), ("chat", "credits"), ("prints",), ("admin",), people.RIGHTS])
@pytest.mark.parametrize("who", [ANN, BEN, "someoneelse1", "nobody"])
def test_everyone_sees_only_their_own(filled, who, may):
    want = (["slicing.finished"] if who in (ANN, BEN) else []) + (["printer.lost"] if "prints" in may else []) \
        + (["slicing.finished", "backups.finished", "server.started"] if "admin" in may else [])
    r = journal.read(who, may)
    assert sorted(e["code"] for e in r["entries"]) == sorted(want) and r["next"] is None
    assert not {"home", ANN, BEN} & set(json.dumps(r).replace('"', " ").split())
    for kind in journal.KINDS:
        assert [e["code"] for e in journal.read(who, may, kind=kind)["entries"]] == [e["code"] for e in r["entries"] if e["kind"] == kind]
    assert [e["code"] for e in journal.read(who, may, printer=1)["entries"]] == [c for c in want if c == "printer.lost"]
    assert bool(r["printers"]) == ("prints" in may)
    assert ("backups" in r["parts"], "printer" in r["parts"], "slicing" in r["parts"]) == ("admin" in may, bool({"admin", "prints"} & set(may)), True)


def test_pages_and_numbers_tell_nothing_about_others():
    journal.begin()
    alone = None
    for others in (0, 300):
        for i in range(others):
            journal.home.set(BEN)
            journal.note("slicing.finished", seconds=i)
        journal.home.set(ANN)
        if not others:
            for i in range(25):
                journal.note("slicing.failed", seconds=i)
        journal.flush()
        got, before, pages = [], None, 0
        while pages == 0 or before:
            r = journal.read(ANN, (), before=before, limit=10)
            got, before, pages = got + r["entries"], r["next"], pages + 1
            if before:
                assert before.endswith("-" + r["entries"][-1]["id"])           # it names the last one seen, never the next one
        assert pages == 3 and [e["fields"]["seconds"] for e in got] == list(range(24, -1, -1)) and {e["count"] for e in got} == {1}
        alone = alone or got
        assert got == alone
    ids = [int(e["id"]) for e in alone]
    assert ids != sorted(ids) and ids != sorted(ids, reverse=True) and max(ids) > 1e12           # random, so they don't count anything
    for bad in ("x", "1", "1-2 or 1=1", "-1-1"):
        with pytest.raises(ValueError):
            journal.read(ANN, (), before=bad)


def test_the_route_and_the_tool_agree(tmp_path, filled):
    a = App(0, str(tmp_path / "out"), None, "s")
    a.features.append(Feature("print-settings", {"GET /api/broken": lambda r: 1 / 0}))
    threading.Thread(target=a.serve_forever, daemon=True).start()
    port = a.server_address[1]
    try:
        for home, may in ((ANN, ""), (BEN, "prints"), ("main", "admin,prints,chat,credits"), (ANN, "admin")):
            who = {"X_Home": home, "X_May": may}
            r = json.loads(ask(port, "GET", "/api/log?kind=&part=&before=", secret="s", **who)[2])
            assert r == journal.read(home, may.split(","))
            desk = a.desk(home, people.rights(may))
            assert json.loads(a.agents.call("activity_log", {}, agents.Call(desk, "test"))[0]["text"]) == r
        assert a.agents.tools["activity_log"].kind == "read"
        for bad in ("kind=x", "part=x", "before=x", "printer=x", "limit=-1", "printer=1%20or%201"):
            assert ask(port, "GET", "/api/log?" + bad, secret="s")[0] == 400
        # what the web server says goes through the same table, and a browser can't say it
        private = {"secret": "s", "person": None, "X_Private": "1"}
        say = lambda code, fields, **k: ask(port, "POST", "/private/log", json.dumps({"code": code, "fields": fields}), **{**private, **k})[0]  # noqa: E731
        assert say("chat.failed", {"why": "busy", "message": HIDDEN}, X_Home=ANN, X_May="") == 200
        assert say("notifications.refused", {"service": SECRETS["host"], "status": 403}, X_Home="nobody") == 200
        assert say("server.web_error", {"error": HIDDEN, "printer": SECRETS["person"], "code": "x"}, X_Home="nobody") == 200
        assert say("server.web_error", HIDDEN, X_Home="nobody") == 200
        assert ask(port, "POST", "/private/log", b"{}", secret="s")[0] == 404
        assert ask(port, "GET", "/api/broken", secret="s", X_Home=ANN)[0] == 500
        got = {e["code"]: e["fields"] for e in every((), ANN)}
        assert got == {"chat.failed": {"why": "busy"}, "server.request": {"feature": "print-settings", "error": "ZeroDivisionError"}, "slicing.finished": {"seconds": 1}}
        got = {e["code"]: e["fields"] for e in every() if e["part"] in ("notifications", "server")}
        assert got == {"notifications.refused": {"status": 403}, "server.web_error": {}, "server.started": {}}
        raw = b"".join(open(os.path.join(journal.config_dir(), f), "rb").read() for f in os.listdir(journal.config_dir()) if f.startswith("log.db"))
        assert not [k for k, s in SECRETS.items() if str(s).encode() in raw]
    finally:
        a.shutdown()
        a.server_close()


def test_who_leaves_takes_theirs_along(filled):
    journal.forget(ANN)
    assert every((), ANN) == [] and len(every((), BEN)) == 1


@needs_web
def test_through_the_whole_app(site):
    me = first(site)
    uid, ben = add(site, me)
    _, use = agent(site, ben)
    deadline = time.time() + 10
    while not (mine := ok(site("/api/log", cookie=me))["entries"]) and time.time() < deadline:
        time.sleep(0.2)
    assert "server.started" in [e["code"] for e in mine]
    for forged in ({}, {"X_May": "admin"}, {"X_Home": "main"}):
        r = ok(site("/api/log", cookie=ben, **forged))
        assert r["entries"] == [] and r["next"] is None and "server" in r["parts"] and "backups" not in r["parts"]
    assert json.loads(use("use_tool", name="activity_log", inputs={})["content"][0]["text"])["entries"] == []
    assert site("/api/log")[0] == 401 and site("/private/log", {"code": "server.web_silent", "fields": {}}, me)[0] in (404, 405)


@needs_web
def test_a_chat_that_fails(app):
    from fakes import claude
    from studio3d.maker import keys
    journal.begin()
    app.fake.script = [[tool("t1", "build_model", name="x", script="def build():\n    return nope")], [{"type": "text", "text": "Sorry."}]]
    app.me.say(app.me.new(), "hi")
    keys.save("claude", "sk-ant-wrong")
    assert errors(app.me.say(app.me.new(), "hi"))
    deadline, got = time.time() + 10, {}
    while "chat.failed" not in got and time.time() < deadline:
        time.sleep(0.2)
        got = {e["code"]: e["fields"] for e in app.me.ask("/api/log")[1]["entries"]}
    assert got["chat.failed"] == {"why": "key refused"} and "chat.step" in got, claude.KEY
