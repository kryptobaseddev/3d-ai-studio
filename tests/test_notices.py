"""Telling a phone what happened: what counts as news (the engine), who hears it, and what is really sent (the web server)."""
import base64
import contextlib
import json
import os
import random
import shutil
import sqlite3
import subprocess
import threading
import time
import types
from datetime import datetime, timedelta
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from zoneinfo import ZoneInfo

import pytest
from test_app import ME, ROOT, _code, cookies, pytestmark as needs_web, serving
from test_chat import app  # noqa: F401
from test_people import add, ok, has
from test_spools import h3c, tray

from studio3d import journal, keep, notices, rust
from studio3d.app import work
from studio3d.app.features import backups, printers, printing, updates
from studio3d.app.server import load_features
from studio3d.maker import asks
from studio3d.spools import store, track

FAKES = os.path.join(ROOT, "tests", "fakes")
with open(os.path.join(FAKES, "notices.json"), encoding="utf-8") as f:
    CASES = json.load(f)
with open(os.path.join(FAKES, "notices-more.json"), encoding="utf-8") as f:
    MORE = json.load(f)
# the example in RFC 8291, appendix A
PHONE = {"p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
         "private": "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94", "auth": "BTBZMqHH6r4Tts7J_aSIgg"}
EXAMPLE = ("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_"
           "yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN")


@pytest.fixture(params=["rust", "python"])
def language(request, monkeypatch):
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not rust.on():
        pytest.skip("the Rust part is not built")


both = pytest.mark.usefixtures("language")


def says(state, job="tag", problems=()):
    return {"state": state, "job": job, "problems": [{"code": c, "level": lv, "help": "The nozzle is blocked."} for c, lv in problems]}


@pytest.mark.parametrize("case", CASES, ids=lambda c: c["about"])
def test_what_is_news(case):
    known, told = None, []
    for at, state, job, problems in case["looks"]:
        known, n = notices.step(json.loads(json.dumps(known)), says(state, job, problems), at)
        if n:
            told.append([at, n["kind"], n["title"]])
    assert told == case["tells"]


@pytest.mark.parametrize("case", MORE, ids=lambda c: c["about"])
def test_what_else_is_news(case):
    known, told = None, []
    for at, s in case["looks"]:
        known, new = notices.more(json.loads(json.dumps(known)), s, at)
        told += [[at, n["kind"], n["title"], *([n["passed"]] if "passed" in n else []), *([n["value"]] if "value" in n else [])] for n in new]
    assert told == case["tells"]


def test_both_versions_think_the_same():
    """Random histories of a printer, each look on top of what was known before."""
    if not rust.on():
        pytest.skip("the Rust part is not built")
    r = random.Random(7)
    pick = lambda *a: r.choice(a)                                                   # noqa: E731
    told = {}
    for _ in range(int(os.environ.get("NOTICE_SEEDS", 150))):
        ends, others, now, percent, layer, jobs = None, None, 1.7e9 + r.random(), 0, 0, ["tag", "lid", None, "é" * 250, ""]
        job, stays, last = pick(*jobs), pick(True, False), None
        for _ in range(60):
            now += pick(1, 5, 10, 70, 130, 400, 700, 4000)
            state = pick(*["RUNNING"] * 7, "PAUSE", "PAUSE", "PREPARE", "SLICING", "FINISH", "FAILED", "IDLE", "", "odd", None)
            if r.random() < .12:
                job, percent, layer = pick(*jobs), 0, 0
            percent, layer = min(100, percent + r.randrange(9)), layer + r.randrange(2)
            s = {"state": state, "job": job, "layer": pick(layer, layer, None), "progress_percent": pick(percent, percent, None, 0), "minutes_left": pick(100 - percent, 100 - percent, None, 0),
                 "problems": [{"code": pick("0300-400C", "0500-400E", "A", "B"), "level": pick("print error", "fatal", "serious", "info"), "help": pick("Look.", "https://x", "é" * 400)} for _ in range(pick(0, 0, 1, 2))],
                 "filaments": [{"unit": u, "slot": 1, "loaded": pick(True, True, False), "label": f"A{u}", "remaining_percent": pick(None, 0, 5, 10, 15, 20, 90), "left_g": pick(None, 0.0, 99.5, 150, 170.5, 200, 800.25),
                                "spool": pick(None, 3), "material": pick("PLA", None), "color": "#fff", "name": pick("SUNLU PLA", None)} for u in range(2)],
                 "filament_units": [{"unit": 0, "name": "AMS", "zones": [{"slots": pick([1, 2], []), "humidity_percent": pick(None, 30, 36, 45, 55, 70), "drying_minutes_left": pick(None, 0, 0, 5, 60)} for _ in range(2)]}]}
            if stays and last and r.random() < .7:                  # one state for longer, or a pause and a problem would never last
                s.update({k: last[k] for k in ("state", "job", "problems")})
            last = s
            if r.random() < .05:
                s = {"state": state, "job": job}
            a, b = ((*f(ends, s, now),) for f in (notices.step.python, notices.step))
            assert a == b, (ends, s)
            assert notices.news.python(ends, *a, s) == notices.news(ends, *b, s)
            if a[1]:
                told[a[1]["kind"]] = 1
            seen = None if r.random() < .15 else s
            a2, b2 = ((*f(others, seen, now, notices.AWAY),) for f in (notices.more.python, notices.more))
            assert a2 == b2, (others, seen)
            told.update({n["kind"]: 1 for n in a2[1]})
            ends, others = json.loads(json.dumps([a[0], a2[0]]))
    assert set(told) == {"finished", "stopped", "paused", "started", "layer", "percent", "minutes", "lost", "problem", "low", "humidity", "dried"}


def test_the_limits_are_the_ones_people_can_choose():
    with open(os.path.join(ROOT, "web/src/lib/kinds.ts"), encoding="utf-8") as f:
        said = f.read()
    for name, limits in (("percent", notices.PERCENT), ("minutes", notices.MINUTES), ("humidity", notices.HUMID)):
        assert f"{name}: {list(limits)}" in said


@both
def test_a_restart_neither_loses_nor_repeats():
    notices.started("H3C", "tag", "main", "tag-1")
    now = time.time()
    notices.look("H3C", says("RUNNING"), now)                # nothing is kept in memory, so each call is as after a restart
    notices.look("H3C", says("FINISH"), now + 10)
    notices.look("H3C", says("FINISH"), now + 20)
    [n] = notices.waiting()
    assert (n["kind"], n["title"], n["printer"], n["home"], n["job"]) == ("finished", "tag", "H3C", "main", "tag-1")
    notices.sent([n["id"]])
    notices.look("H3C", says("FINISH"), now + 30)
    assert notices.waiting() == []


def test_a_print_started_elsewhere_is_nobodys_and_old_news_is_dropped():
    notices.started("H3C", "tag", "main", "tag-1")
    now = time.time()
    notices.look("H3C", says("RUNNING", "from-studio"), now)
    notices.look("H3C", says("FINISH", "from-studio"), now)
    assert [(n["title"], n["home"], n["job"]) for n in notices.waiting()] == [("from-studio", None, None)]
    notices.look("A1", says("RUNNING"), now - 2 * notices.KEPT)
    notices.look("A1", says("FINISH"), now - 2 * notices.KEPT)
    assert len(notices.waiting()) == 1


def test_who_pressed_print_is_noted_before_it_starts(tmp_path, monkeypatch):
    class Desk:
        home = "abcdefgh12"
        job_dir = staticmethod(lambda j: str(tmp_path / j))
    (tmp_path / "tag-1").mkdir()
    (tmp_path / "tag-1" / "plan.json").write_text('{"name": "Name tag", "source": "tag.stl"}')
    seen = []
    monkeypatch.setattr(printing.printer, "waiting", lambda d: {"printer": "H3C"})
    monkeypatch.setattr(printing.printer, "approve", lambda d, t: None)
    monkeypatch.setattr(printing.printer, "start", lambda d: seen.append(notices._read()["started"]) or {})
    printing._approve(type("R", (), {"app": Desk, "json": lambda self: {"job": "tag-1", "ticket": "x"}})())
    assert seen == [{"H3C": {"title": "Name tag", "home": "abcdefgh12", "job": "tag-1"}}]


# ---- sending, with the real servers and a pretend push service

def read(messages):
    r = subprocess.run(["node", os.path.join(FAKES, "push.mjs")], input="\n".join(map(json.dumps, messages)), capture_output=True, text=True, check=True)
    return [json.loads(x) for x in r.stdout.splitlines()]


@pytest.fixture
def service(monkeypatch):
    class It(ThreadingHTTPServer):
        got, answer = [], 201

        def wait(self, n, most=15):
            end = time.time() + most
            while len(self.got) < n and time.time() < end:
                time.sleep(0.05)
            assert len(self.got) == n, self.got
            return [json.loads(x["text"])["notification"] for x in read(self.got)]

    class One(BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            s.got.append({**PHONE, "to": self.path, "body": base64.urlsafe_b64encode(body).decode().rstrip("="), "authorization": self.headers["Authorization"],
                          "ttl": self.headers["TTL"], "encoding": self.headers["Content-Encoding"]})
            self.send_response(s.answer)
            self.send_header("Content-Length", "0")
            self.end_headers()

        def log_message(self, *a):
            pass
    s = It(("127.0.0.1", 0), One)
    s.got = []
    threading.Thread(target=s.serve_forever, daemon=True).start()
    monkeypatch.setenv("STUDIO3D_PUSH_TEST", f"http://127.0.0.1:{s.server_address[1]}")
    yield s
    s.shutdown()
    s.server_close()


def device(name):
    return {"endpoint": f"https://web.push.apple.com/{name}", "p256dh": PHONE["p256dh"], "auth": PHONE["auth"]}


def ends(title, home=None, job=None, state="FINISH"):
    if home:
        notices.started("H3C", title, home, job)
    notices.look("H3C", says("RUNNING", title), time.time() - 20)
    if state == "FAILED":
        notices.look("H3C", says(state, title, [("0300-8000", "print error")]), time.time() - 10)
    notices.look("H3C", says(state, title, [("0300-8000", "print error")] if state == "FAILED" else ()), time.time())


@needs_web
def test_the_phone_side_reads_the_standards_own_example():
    assert read([{**PHONE, "body": EXAMPLE}])[0]["text"] == "When I grow up, I want to be a watermelon"


@needs_web
def test_a_phone_is_told_and_only_the_right_ones(tmp_path, service):
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        _, ann = add(site, me, {"name": "Ann", "email": "ann@example.com"}, prints=True)
        _, ben = add(site, me)
        on = lambda who, name: site("/api/notify", {"do": "on", **device(name)}, who)  # noqa: E731
        assert site("/api/notify", {"do": "on", **device("x")})[0] == 401 and site("/api/notify", {"do": "on", **device("x")}, me, X_App="")[0] == 403
        ok(on(ben, "ben"))                                                          # no right to the printers: hears nothing of them
        for bad in ("http://web.push.apple.com/x", "https://127.0.0.1/x", "https://web.push.apple.com.evil.example/x", "https://web.push.apple.com:8443/x", "https://evilpush.apple.com/x"):
            assert site("/api/notify", {"do": "on", **device("x"), "endpoint": bad}, me)[0] == 400
        assert site("/api/notify", {"do": "on", **device("x"), "p256dh": "B" + "A" * 86}, me)[0] == 400
        ok(on(me, "mine")), ok(on(ann, "anns"))
        key = ok(site("/api/notify", cookie=me))["key"]

        ends("tag", "main", "tag-1")                                                # mine: Ann hears nothing
        [n] = service.wait(1)
        assert (n["title"], n["body"], n["navigate"]) == ("Print finished", "tag on H3C", f"http://127.0.0.1:{site.port}/prints/tag-1")
        x = service.got[0]
        assert "mine" in x["to"] and x["encoding"] == "aes128gcm" and int(x["ttl"]) > 0
        said = read([x])[0]["said"]
        assert said["k"] == key and said["aud"] == "https://web.push.apple.com" and said["sub"].startswith("https://") and 0 < said["exp"] - time.time() < 86400

        ends("bracket", state="FAILED")                                             # started elsewhere: everyone with the printers
        got = service.wait(3)[1:]
        assert {(g["title"], g["body"], g["navigate"].rpartition("/")[2]) for g in got} == {("Print stopped early", "bracket on H3C. The nozzle is blocked.", "printing")}
        assert {g["to"].rpartition("%2F")[2] for g in service.got[1:]} == {"mine", "anns"}

        assert site("/api/auth/sign-out", {}, ann)[0] == 200                        # a login that ended hears nothing
        ends("hook")
        service.wait(4)
        assert ok(site("/api/notify", {"do": "test", "endpoint": device("mine")["endpoint"]}, me)) == {"ok": True}
        assert service.wait(5)[4]["title"] == "Notifications work"
        time.sleep(6)
        assert len(service.got) == 5 and notices.waiting() == []

        service.answer = 410                                                        # the phone removed the app
        ends("clip")
        service.wait(6)
        assert site("/api/notify", {"do": "test", "endpoint": device("mine")["endpoint"]}, me)[0] == 400 and len(service.got) == 6
        assert not any("mine" in line for line in (tmp_path / "log").read_text().splitlines())


@needs_web
def test_one_that_could_not_be_sent_is_tried_again(tmp_path, service):
    service.answer = 503
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ok(site("/api/notify", {"do": "on", **device("mine")}, me))
        ends("tag")
        service.wait(1)
        assert len(notices.waiting()) == 1
        service.answer = 201
        a, b = service.wait(2, 30)
        assert a["tag"] == b["tag"]
        time.sleep(1)
        assert notices.waiting() == []
        assert not site("/api/notify", {"do": "off", "endpoint": device("mine")["endpoint"]}, me)[0] != 200
        ends("hook")
        time.sleep(7)
        assert len(service.got) == 2 and notices.waiting() == []


# ---- the other kinds, up to the engine's list

def kinds():
    return [n["kind"] for n in notices._read()["waiting"]]


@both
def test_the_starter_hears_about_the_print_and_everyone_about_the_printer():
    now = time.time()
    notices.started("H3C", "tag", "main", "tag-1")
    notices.also("H3C", {"state": "IDLE", "job": None}, now)
    notices.also("H3C", {"state": "RUNNING", "job": "tag"}, now)
    notices.also("H3C", {"state": "RUNNING", "job": "tag", "filaments": [{"unit": 0, "slot": 0, "label": "Slot 1", "loaded": True, "material": "PLA", "remaining_percent": 4}]}, now)
    assert [(n["kind"], n["home"], n["job"]) for n in notices.waiting()] == [("started", "main", "tag-1"), ("low", None, None)]


@both
def test_a_printer_that_goes_away_is_noticed_where_it_is_followed(monkeypatch):
    def gone(name):
        raise RuntimeError("no answer at 192.168.1.9")

    class Twice(threading.Event):
        left = 2

        def wait(self, timeout=None):
            self.left -= 1
            if not self.left:
                self.set()
    monkeypatch.setattr(notices, "AWAY", 0)
    notices.also("H3C", {"state": "RUNNING", "job": "tag"})
    track._follow("H3C", gone, Twice())
    [n] = notices.waiting()
    assert (n["kind"], n["title"], n["printer"]) == ("lost", "tag", "H3C") and "192.168" not in json.dumps(n)


@both
def test_our_own_count_only_for_a_spool_we_know():
    raw = h3c({0: tray(0, "PETG", "FFFFFFFF"), 1: tray(1, "PLA", "000000FF")})
    store.sync("H3C", raw)
    spool = store.add({"material": "PETG", "color": "#ffffff", "brand": "SUNLU", "left_g": 90})
    store.place(spool["id"], "H3C", "Slot 1")
    now = {"filaments": [{"unit": 32, "slot": i, "loaded": True} for i in (0, 1)]}
    a, b = track._counted("H3C", raw, now)["filaments"]
    assert a["left_g"] == 90 and "left_g" not in b


@both
def test_a_report_reaches_both_and_one_that_fails_stops_nothing():
    def report(state, job):
        return types.SimpleNamespace(raw={"gcode_state": state, "subtask_name": job, "mc_percent": 40},
                                     summary=lambda: {"state": state, "job": job, "filaments": [], "problems": []})

    def prints():
        with store.db() as c:
            return [(r["title"], r["state"]) for r in c.execute("SELECT * FROM prints ORDER BY id")]
    track.look("H3C", report("RUNNING", "tag"))
    assert "H3C" in notices._read()["more"] and "H3C" in notices._read()["printers"] and prints() == [("tag", "running")]
    os.remove(notices._path()), os.mkdir(notices._path())                          # now nothing can be written there
    track.look("H3C", report("FINISH", "tag")), track.look("H3C", report("RUNNING", "lid"))
    assert prints() == [("tag", "done"), ("lid", "running")]


@both
def test_a_failed_backup_is_told_once_until_one_works(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_DATA", str(tmp_path))
    b, how = backups.Backups(), iter(["no space", "no space", None, "no space", OSError("/private/path")])

    def make(self):
        r = next(how)
        if isinstance(r, Exception):
            raise r
        return r
    monkeypatch.setattr(backups.Backups, "_make", make)
    told = []
    for _ in range(5):
        b.make()
        told.append(len(kinds()))
    assert told == [1, 1, 0, 1, 1] and set(kinds()) == {"backup"} and "path" not in json.dumps(notices.waiting())


@both
def test_an_update_is_told_once_for_the_version_that_runs(monkeypatch):
    mine, new = {"revision": "a", "at": "2026-01-01T00:00:00Z"}, iter("bbcc")
    monkeypatch.setattr(updates, "here", lambda: mine)
    monkeypatch.setattr(updates, "newest", lambda name: {"revision": next(new), "at": "2026-02-01T00:00:00Z"})
    for _ in range(3):
        updates.Updates().look()                             # each as after a restart
    assert kinds() == ["update"]
    mine["revision"] = "b"
    updates.Updates().look()
    assert kinds() == ["update", "update"]


@both
def test_a_print_that_is_made_ready_waits_a_moment_for_the_page(tmp_path):
    desk = types.SimpleNamespace(out=str(tmp_path), home="main", user="u", name="Ada", may={"prints"})
    assert work.do(desk, "abcdefgh", {}, lambda a, d: {"job": "tag-1", "name": "Name tag"})["job"] == "tag-1"
    work.do(desk, "abcdefgh", {}, None)                      # asked for again: the same work
    with pytest.raises(ValueError):
        work.do(desk, "bbcdefgh", {}, lambda a, d: (_ for _ in ()).throw(ValueError("too big")))
    assert kinds() == ["ready"] and notices.waiting() == []
    notices.seen("abcdefgh12", "job:tag-1"), notices.seen("main", "job:tag-2"), notices.seen("main", "chat:tag-1")
    assert kinds() == ["ready"]
    notices.seen("main", "job:tag-1")
    assert kinds() == []


def request_print(folder, ticket="t"):
    """A print someone asked for, as easy.printer keeps it."""
    (folder / "ticket.json").write_text(json.dumps({"id": ticket, "approved": False, "made": time.time(), "printer": "H3C", "filament": None}))


@both
def test_a_question_counts_only_while_it_is_open(tmp_path, monkeypatch):
    monkeypatch.setattr(notices, "LOOKING", 0)
    monkeypatch.setattr(journal, "home", types.SimpleNamespace(get=lambda: "abcdefgh12"))
    root = str(tmp_path)
    for _ in range(2):                                       # raised again: the same question
        with pytest.raises(asks.NeedsYes) as e:
            asks.raise_or_use(root, "chat1", "Make it from this photo of Ben?", "x", "30 credits")
    [n] = notices.waiting()
    assert (n["kind"], n["home"], n["chat"], n["paid"]) == ("yes", "abcdefgh12", "chat1", True) and "Ben" not in json.dumps(n) and root not in json.dumps(n)
    asks.answer(root, e.value.ask["id"], False)
    assert notices.waiting() == [] == kinds()


@both
def test_a_print_an_agent_asks_for_waits_for_a_yes(tmp_path, monkeypatch):
    monkeypatch.setattr(notices, "LOOKING", 0)
    (tmp_path / "tag-1").mkdir()
    (tmp_path / "tag-1" / "plan.json").write_text('{"name": "Name tag", "source": "tag.stl"}')
    request_print(tmp_path / "tag-1", "t1")
    monkeypatch.setattr(printing.printer, "request_start", lambda *a: {"ticket": "t1", "filament": None})
    call = types.SimpleNamespace(app=types.SimpleNamespace(job_dir=lambda j: str(tmp_path / j)), may=lambda r: False, page=lambda p: p)
    printing._t_request(call, "tag-1", "H3C")
    assert [(n["kind"], n["title"], n["printer"], n["job"]) for n in notices.waiting()] == [("yes", "Name tag", "H3C", "tag-1")]
    request_print(tmp_path / "tag-1", "t2")
    assert notices.waiting() == []


@both
def test_no_notice_is_worth_more_than_the_work():
    os.makedirs(notices._path())
    notices.app("backup", "failed"), notices.ready("main", "x", "x-1"), notices.asks({"root": "", "ask": ""}), notices.seen("main", "job:x")
    notices.asks({"folder": "/gone", "ticket": "t"}, "H3C", "x-1")


def on_disk():
    with open(notices._path(), encoding="utf-8") as f:
        return json.load(f)


@both
def test_an_older_version_never_sees_a_kind_it_does_not_know():
    """It refuses the whole list then, and sends nothing. It reads "waiting" and leaves out every other key when it writes."""
    put("lost", title="a", printer="H3C"), put("finished", title="b", printer="H3C"), put("ready", title="c", home="main", job="c-1", after=0)
    d = on_disk()
    assert [n["kind"] for n in d["waiting"]] == ["finished"] and [n["kind"] for n in d["waiting_more"]] == ["lost", "ready"]
    assert [n["kind"] for n in notices.waiting()] == ["lost", "finished", "ready"]
    notices.seen("main", "job:c-1"), notices.sent([d["waiting_more"][0]["id"]])
    assert on_disk()["waiting_more"] == [] and len(on_disk()["waiting"]) == 1
    put("ready", title="d", home="abcdefgh12", job="d-1")
    notices.forget("abcdefgh12")
    assert kinds() == ["finished"]


@both
def test_what_is_over_before_it_was_told_is_dropped():
    now = time.time()
    run = {"state": "RUNNING", "job": "tag"}

    def away(at):
        notices.also("H3C", None, at), notices.also("H3C", None, at + 200)
    notices.also("H3C", run, now - 900), notices.also("A1", run, now - 900)
    away(now - 800), notices.also("A1", None, now - 800), notices.also("A1", None, now - 600)
    assert kinds() == ["lost", "lost"]
    notices.also("H3C", {"state": "UNKNOWN", "job": None}, now - 500)
    assert kinds() == ["lost", "lost"]                       # it has not said a thing yet
    notices.also("H3C", run, now - 500)
    assert [n["printer"] for n in notices.waiting()] == ["A1"]
    away(now - 400)                                          # nobody was told, so this one counts
    assert [n["printer"] for n in notices.waiting()] == ["A1", "H3C"]
    notices.app("backup", "failed"), notices.app("backup", None)
    assert kinds() == ["lost", "lost"]


@both
def test_minutes_out_of_reach_from_before_a_stop_do_not_count():
    now = time.time()
    notices.also("H3C", {"state": "RUNNING", "job": "tag"}, now - 9000)
    notices.also("H3C", None, now - 8000)
    stop = threading.Event()
    stop.set()
    track.watch(stop=stop)
    for _ in range(50):
        if "lost" not in notices._read()["more"]["H3C"]["marks"]:
            break
        time.sleep(0.05)
    notices.also("H3C", None, now)
    assert kinds() == []
    notices.also("H3C", None, now + 200)
    assert kinds() == ["lost"]
    notices.begin()                                          # told is told, also after another restart
    notices.also("H3C", None, now + 400)
    assert kinds() == ["lost"]


@both
def test_a_removed_printer_leaves_nothing_for_the_next_of_its_name():
    now = time.time()
    printing.printer.save_printer("H3C", "h3c", "127.0.0.1", "x", "x")
    notices.also("H3C", {"state": "RUNNING", "job": "tag"}, now - 900)
    notices.also("H3C", None, now - 800), notices.also("H3C", None, now - 600)
    printers.remove("H3C")
    assert kinds() == []
    notices.also("H3C", None, now)
    assert "H3C" not in notices._read()["more"] and kinds() == []


@both
def test_a_question_that_can_not_be_read_holds_nothing_up(tmp_path):
    root = tmp_path / "asks"
    for name in ("bad", "good"):
        with pytest.raises(asks.NeedsYes) as e:
            asks.raise_or_use(str(root / name), "chat1", "Make it?", "x", "30 credits")
        put("yes", home="main", chat="chat1", still={"root": str(root / name), "ask": e.value.ask["id"]}, after=0, title=name)
    [kept] = [f for f in (root / "bad").rglob("*.json")]
    whole = kept.read_text()
    kept.write_text("{")
    put("finished", title="tag", printer="H3C")
    told = [n["title"] for n in notices.waiting() if n["title"]]
    assert told == ["good", "tag"] and kinds().count("yes") == 4
    kept.write_text(whole)
    assert [n["title"] for n in notices.waiting() if n["title"]] == ["bad", "good", "tag"]


@both
def test_a_problem_that_comes_and_goes_in_a_print_is_written_once():
    now, written = time.time(), []
    bad = [{"code": "A", "level": "serious", "help": "x"}]
    for i in range(20):
        notices.also("H3C", {"state": "RUNNING", "job": "tag", "problems": bad if i % 2 else []}, now + i * 10)
        written.append(os.stat(notices._path()).st_mtime_ns)
    assert len(set(written)) == 2                            # the print, and the problem


@both
def test_a_chat_that_waits_for_a_yes_says_so(tmp_path):
    request_print(tmp_path)
    (tmp_path / "plan.json").write_text('{"name": "Name tag", "source": "tag.stl"}')
    notices.asks({"folder": str(tmp_path), "ticket": "t"}, "H3C", "tag-1", chat="c1")
    [n] = notices._read()["waiting"]
    notices.sent([n["id"]])                                  # sent or not
    assert notices.asking("c1") and not notices.asking("c2")
    request_print(tmp_path, "u")
    assert not notices.asking("c1")


@pytest.mark.skipif(not shutil.which("node"), reason="needs Node")
def test_changes_that_fail_come_back_once_nothing_is_left_to_save():
    """web/src/lib/queue.ts, with a server that refuses the first of two."""
    code = """
    const { queue } = await import(process.argv[1]);
    let on = { a: 0, b: 0 }, asked = 0; const seen = [], tick = () => new Promise((r) => setTimeout(r, 5));
    const add = queue(() => on, (x) => { on = x; seen.push({ ...x }); }, () => { asked++; seen.push("again"); });
    add((x) => ({ ...x, a: 1 }), async () => { await tick(); throw new Error("full"); }, (e) => seen.push(e.message));
    await add((x) => ({ ...x, b: 1 }), tick, () => {});
    await add((x) => ({ ...x, a: 2 }), tick, () => {});
    console.log(JSON.stringify(seen));"""
    r = subprocess.run(["node", "--experimental-strip-types", "--no-warnings", "--input-type=module", "-e", code, "file://" + os.path.join(ROOT, "web/src/lib/queue.ts")], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    assert json.loads(r.stdout) == [{"a": 1, "b": 0}, {"a": 1, "b": 1}, "full", {"a": 0, "b": 1}, "again", {"a": 2, "b": 1}]


def test_a_whole_entry_of_the_history_is_the_link():
    """Its words alone are only a line high, too little for a thumb."""
    with open(os.path.join(ROOT, "web/src/features/settings/notifications.css"), encoding="utf-8") as f:
        css = f.read()
    assert ".sent a::after { content: \"\"; position: absolute; inset: 0; }" in css and ".sent li { position: relative;" in css


def test_agents_can_change_nothing():
    names = [t.name for f in load_features() for t in f.tools]
    assert len(names) > 20 and not [n for n in names if "noti" in n]
    assert not [r for f in load_features() for r in f.routes if "noti" in r]


# ---- who chose what

def put(kind, **n):
    notices._put({"kind": kind, **n})


def drained(service, n, most=20):
    """Everything the engine had is dealt with, and exactly n went out."""
    end = time.time() + most
    while notices._read()["waiting"] and time.time() < end:
        time.sleep(0.1)
    assert notices._read()["waiting"] == []
    return service.wait(n)


EVERY = ["finished", "stopped", "paused", "started", "layer", "percent", "minutes", "lost", "problem", "low", "humidity", "dried", "ready", "yes", "backup", "update"]


def all_kinds(printer="H3C", home=None):
    for k in EVERY:
        put(k, title="tag", printer=None if k in ("ready", "yes", "backup", "update") else printer, home=home or ("main" if k in ("ready", "yes") else None),
            **{"percent": {"passed": [25, 50], "value": 52}, "minutes": {"passed": [30], "value": 29}, "humidity": {"passed": [40], "value": 44}}.get(k, {}))


def to(service, since=0):
    """Device -> titles."""
    out = {}
    for g, m in zip(service.got[since:], read(service.got[since:])):
        out.setdefault(g["to"].rpartition("%2F")[2], []).append(json.loads(m["text"])["notification"]["title"])
    return out


def says_(site, who, **d):
    return site("/api/notify", d, who)


def mine(site, who, name=None):
    return ok(says_(site, who, do="read", **({"endpoint": device(name)["endpoint"]} if name else {})))


THREE = {"Print finished", "Print stopped early", "Print paused, needs you"}


@needs_web
def test_who_had_them_before_keeps_exactly_those_three(tmp_path, service):
    """The table is the old version's, word for word."""
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        _, ann = add(site, me, {"name": "Ann", "email": "ann@example.com"}, prints=True)
    with contextlib.closing(sqlite3.connect(tmp_path / "cfg" / "studio3d" / "accounts.db")) as db, db:
        for t in ("devices", "notify_choices", "notify_own", "notify_sent"):
            db.execute(f"drop table {t}")
        db.execute("create table if not exists devices(endpoint text primary key, p256dh text not null, auth text not null, user text not null, session text not null, site text not null, at integer not null)")
        user, session = db.execute('select s."userId", s.id from session s join "user" u on u.id=s."userId" where u.email=?', (ME["email"],)).fetchone()
        d = device("old")
        db.execute("insert into devices(endpoint, p256dh, auth, user, session, site, at) values(?,?,?,?,?,?,?)", (d["endpoint"], d["p256dh"], d["auth"], user, session, "http://127.0.0.1", 1))
    for _ in range(2):                                       # and the second start changes nothing
        with serving(tmp_path) as site:
            assert mine(site, me)["choices"]["on"] == ["finished", "stopped", "paused"]
            before = len(service.got)
            all_kinds()
            drained(service, before + 3)
            assert {k: set(v) for k, v in to(service, before).items()} == {"old": THREE}
            assert mine(site, ann)["choices"]["on"] == ["finished", "stopped", "paused", "lost", "signin"]          # she had none, so she starts like anyone new
            ok(site("/api/notify", {"do": "on", **device("old")}, me))                                 # also on a device they add later
            assert mine(site, me)["choices"]["on"] == ["finished", "stopped", "paused"]


@needs_web
def test_what_someone_starts_with_stays_theirs(tmp_path, service):
    path = tmp_path / "cfg" / "studio3d" / "accounts.db"
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ann_id, ann = add(site, me, {"name": "Ann", "email": "ann@example.com"}, prints=True)
        cat_id, cat = add(site, me, {"name": "Cat", "email": "cat@example.com"}, prints=True)
        ok(site("/api/notify", {"do": "on", **device("anns")}, ann))
        was = mine(site, ann)["choices"]["on"]
        ok(site("/api/auth/people/change", {"id": ann_id, **has(admin=True)}, me))
        assert mine(site, ann)["choices"]["on"] == was and "backup" not in was      # an admin only now, and chose nothing new
        assert "backup" in mine(site, me)["choices"]["on"]
    # back to the version before for a while: Cat turns them on there, which knows nothing of choices
    with contextlib.closing(sqlite3.connect(path)) as db, db:
        session = db.execute('select id from session where "userId"=?', (cat_id,)).fetchone()[0]
        d = device("cats")
        db.execute("insert into devices(endpoint, p256dh, auth, user, session, site, at) values(?,?,?,?,?,?,?)", (d["endpoint"], d["p256dh"], d["auth"], cat_id, session, "http://127.0.0.1", 1))
    with serving(tmp_path) as site:
        assert mine(site, cat)["choices"]["on"] == ["finished", "stopped", "paused"] and mine(site, ann)["choices"]["on"] == was
        assert says_(site, cat, do="kind", kind="finished", on=False, one=True)[0] == 400           # one device, but which? Never all of them
        assert "finished" in mine(site, cat)["choices"]["on"]


@needs_web
def test_what_a_first_device_starts_with_and_each_kind_by_right(tmp_path, service):
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        _, ann = add(site, me, {"name": "Ann", "email": "ann@example.com"}, prints=True)
        _, ben = add(site, me)
        for who, name in ((me, "mine"), (ann, "anns"), (ben, "bens")):
            ok(site("/api/notify", {"do": "on", **device(name)}, who))
        all_kinds()
        drained(service, 9)
        assert {k: set(v) for k, v in to(service).items()} == {"mine": THREE | {"Can't reach H3C", "The backup failed"}, "anns": THREE | {"Can't reach H3C"}}
        assert mine(site, ben)["kinds"] == ["ready", "yes", "signin"] and "backup" not in mine(site, ann)["kinds"]
        assert says_(site, ann, do="kind", kind="backup", on=True)[0] == 403 == says_(site, ben, do="kind", kind="finished", on=True)[0]

        # everything on, for everyone who may. A right is looked at when it is sent, whatever is saved
        for who in (me, ann):
            for k in mine(site, who)["kinds"]:
                if k not in ("percent", "minutes", "humidity"):
                    ok(says_(site, who, do="kind", kind=k, on=True))
            ok(says_(site, who, do="choose", said={"percent": 50, "minutes": 30, "humidity": 40}))
        people = {p["name"]: p["id"] for p in ok(site("/api/auth/people/list", cookie=me))["people"]}
        all_kinds()
        got = drained(service, 9 + 16 + 12)[9:]
        assert {g["title"] for g in got} == THREE | {
            "Print started", "First layer done", "Print 52% done", "About 29 minutes left", "Can't reach H3C", "H3C reports a problem", "Filament is low",
            "Filament is getting damp", "Drying has ended", "Ready to print", "A question waits for you", "The backup failed", "An update is ready"}
        ok(site("/api/auth/people/change", {"id": people["Ann"], **has(prints=False)}, me))
        all_kinds()
        drained(service, 37 + 16)
        assert "anns" not in to(service, 37)
        ok(site("/api/auth/people/change", {"id": people["Ann"], **has(admin=True)}, me))
        ok(says_(site, ann, do="kind", kind="backup", on=True))
        put("backup")
        drained(service, 55)


@needs_web
def test_limits_printers_and_what_one_device_leaves_out(tmp_path, service):
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ok(site("/api/notify", {"do": "on", **device("phone")}, me)), ok(site("/api/notify", {"do": "on", **device("desk")}, me))
        for bad in ({"percent": 33}, {"zone": "Mars/Base"}, {"quiet": {"on": True, "from": "25:00", "to": "07:00", "urgent": True}}, {"without": "H3C"}):
            assert says_(site, me, do="choose", said=bad)[0] == 400
        assert says_(site, me, do="kind", kind="nonsense", on=True)[0] == 400
        ok(says_(site, me, do="choose", said={"percent": 75, "without": ["A1"]}))
        at = {"endpoint": device("desk")["endpoint"]}
        assert ok(says_(site, me, do="kind", kind="finished", on=False, **at))["off"] == ["finished"]
        assert says_(site, me, do="kind", kind="finished", on=False, endpoint=device("not-mine")["endpoint"])[0] == 400
        put("percent", title="tag", printer="H3C", passed=[25, 50], value=60)       # not the one they chose
        put("percent", title="tag", printer="A1", passed=[75], value=75)            # a printer they left out
        put("finished", title="tag", printer="A1")
        put("percent", title="tag", printer="H3C", passed=[75], value=76)
        put("finished", title="tag", printer="H3C")
        drained(service, 3)
        assert {k: set(v) for k, v in to(service).items()} == {"phone": {"Print 76% done", "Print finished"}, "desk": {"Print 76% done"}}
        # the app tells at each start that the device is still the one: that changes nothing
        ok(site("/api/notify", {"do": "on", **device("desk")}, me))
        assert mine(site, me, "desk")["off"] == ["finished"] and mine(site, me, "phone")["off"] == []


@needs_web
def test_quiet_hours(tmp_path, service):
    zone = "Asia/Kathmandu"                                                         # 5:45 ahead, so a mix-up with any other zone shows
    at = lambda h: (datetime.now(ZoneInfo(zone)) + timedelta(hours=h)).strftime("%H:%M")  # noqa: E731
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ok(site("/api/notify", {"do": "on", **device("mine")}, me))

        def hours(a, b, on=True, urgent=True):
            ok(says_(site, me, do="choose", said={"quiet": {"on": on, "from": at(a), "to": at(b), "urgent": urgent}, "zone": zone}))
        sent = lambda: [(n["kind"], n["how"]) for n in ok(site("/api/notify?history", cookie=me))["sent"]]  # noqa: E731
        hours(-1, 1)
        put("finished", title="a", printer="H3C")
        for k in ("paused", "stopped", "lost"):
            put(k, title="b", printer="H3C")
        drained(service, 3)
        assert sorted(sent()) == [("finished", "quiet"), ("lost", "sent"), ("paused", "sent"), ("stopped", "sent")]
        hours(-1, -2, urgent=False)                                                 # 23 hours, over midnight
        put("stopped", title="c", printer="H3C")
        drained(service, 3)
        hours(-1, 1, on=False)                                                      # over: nothing comes afterwards
        time.sleep(6)
        assert len(service.got) == 3
        hours(1, -1)                                                                # 22 hours, but not now
        put("finished", title="d", printer="H3C")
        assert drained(service, 4)[3]["body"] == "d on H3C"
        service.answer = 503                                                        # not sent before it got quiet: then not in the night either
        put("finished", title="e", printer="H3C")
        service.wait(5)
        hours(-1, 1)
        service.answer = 201
        drained(service, 5, 40)
        assert ("finished", "quiet") == sent()[0]


@needs_web
def test_what_was_sent_is_ones_own_and_goes_with_the_account(tmp_path, service):
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ann_id, ann = add(site, me, {"name": "Ann", "email": "ann@example.com"}, prints=True)
        ok(site("/api/notify", {"do": "on", **device("mine")}, me)), ok(site("/api/notify", {"do": "on", **device("anns")}, ann))
        ok(says_(site, ann, do="choose", said={"percent": 50}))
        put("finished", title="mine", printer="H3C", home="main", job="mine-1")
        put("finished", title="any", printer="H3C")
        drained(service, 3)
        sent = lambda who: ok(site("/api/notify?history", cookie=who))["sent"]  # noqa: E731
        assert [(n["body"], n["path"]) for n in sent(me)] == [("any on H3C", "/printing"), ("mine on H3C", "/prints/mine-1")]
        assert [n["body"] for n in sent(ann)] == ["any on H3C"] and site("/api/notify?history")[0] == 401
        service.answer = 400
        put("finished", title="no", printer="H3C")
        drained(service, 5)
        assert sent(me)[0]["how"] == "unsent"
        with contextlib.closing(sqlite3.connect(tmp_path / "cfg" / "studio3d" / "accounts.db", timeout=20)) as db:
            with db:
                old = (time.time() - 31 * 86400) * 1000
                user = db.execute('select id from "user" where email=?', (ME["email"],)).fetchone()[0]
                db.executemany("insert into notify_sent values(?,?,?,'finished','t','b','/','sent')", [("old", user, old), *((f"n{i}", user, time.time() * 1000 - 9e6 - i) for i in range(150))])
            assert "old" not in [n["id"] for n in sent(me)]
            service.answer = 201
            put("finished", title="new", printer="H3C")
            drained(service, 7)
            assert len(sent(me)) == 100 and db.execute("select count(*) from notify_sent where id='old'").fetchone() == (0,)
            put("ready", title="hers", home=db.execute('select home from "user" where id=?', (ann_id,)).fetchone()[0], job="hers-1", after=time.time() + 999)
            ok(site("/api/auth/people/remove", {"id": ann_id}, me))
            for t in ("devices", "notify_choices", "notify_own", "notify_sent"):
                assert db.execute(f"select count(*) from {t} where user=?", (ann_id,)).fetchone() == (0,), t
            assert kinds() == []


@needs_web
def test_how_far_it_is_is_no_news_after_half_an_hour(tmp_path, service):
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ok(site("/api/notify", {"do": "on", **device("mine")}, me))
        ok(says_(site, me, do="choose", said={"percent": 50}))
        put("percent", title="tag", printer="H3C", passed=[50], value=50, at=time.time() - 2000)
        put("finished", title="tag", printer="H3C", at=time.time() - 2000)
        assert [n["title"] for n in drained(service, 1)] == ["Print finished"]
        put("percent", title="tag", printer="H3C", passed=[50], value=50)
        drained(service, 2)
        assert [int(x["ttl"]) for x in service.got] == [43200, 1800]


@needs_web
def test_a_new_sign_in_is_told_on_the_other_devices(tmp_path, service):
    phone = {"User_Agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 Version/26.0 Safari/604.1"}
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ok(site("/api/notify", {"do": "on", **device("mine")}, me))
        assert site("/api/auth/sign-in/email", {**ME, "password": "wrong horse"})[0] == 401
        new = cookies(site("/api/auth/sign-in/email", ME, **phone)[2])
        ok(site("/api/notify", {"do": "on", **device("phone")}, new))
        [n] = service.wait(1)
        assert n["title"] == "New sign-in to your account" and n["body"].startswith("iPhone, Safari.") and "127" not in n["body"]
        assert list(to(service)) == ["mine"]

        # turning two-step on gives this device a fresh login, and the password alone opens nothing: neither is a sign-in
        setup = json.loads(site("/api/auth/two-factor/enable", {"password": ME["password"]}, me)[1])
        h = site("/api/auth/two-factor/verify-totp", {"code": _code(setup["totpURI"])}, me)[2]
        me = cookies(h) or me
        ok(site("/api/notify", {"do": "on", **device("mine")}, me))
        half = "; ".join(c for c in cookies(site("/api/auth/sign-in/email", ME)[2]).split("; ") if not c.endswith("="))
        time.sleep(7)
        assert len(service.got) == 1
        status, _, h = site("/api/auth/two-factor/verify-backup-code", {"code": setup["backupCodes"][0], "trustDevice": True}, half)
        assert status == 200
        service.wait(3)
        assert set(to(service, 1)) == {"mine", "phone"}
        # on a device it trusts, the password is enough: that is a sign-in too
        trusted = "; ".join(c for c in cookies(h).split("; ") if "trust" in c)
        r = site("/api/auth/sign-in/email", ME, trusted)
        assert trusted and "twoFactorRedirect" not in json.loads(r[1])
        service.wait(5)
        assert set(to(service, 3)) == {"mine", "phone"}


@needs_web
def test_a_chat_answer_is_told_unless_it_is_on_screen(app, tmp_path, monkeypatch):  # noqa: F811
    from fakes.claude import text
    me, d = app.me, device("mine")
    assert me.ask("/api/notify", {"do": "on", **d})[0] == 200

    def waiting():
        time.sleep(0.5)
        with contextlib.closing(sqlite3.connect(tmp_path / "cfg" / "accounts.db", timeout=20)) as db:
            return [(json.loads(s), after - at) for s, at, after in db.execute("select said, at, after from notify_own order by at")]
    app.fake.script = [[text("My secret answer.")]] * 3
    chat = me.new()
    me.say(chat, "my secret question")
    assert waiting() == [({"kind": "ready", "chat": chat, "failed": False, "asking": False}, 25_000)]            # and nothing of what was said
    other = me.new()
    me.say(other, "another", run="r2")
    assert me.ask("/api/notify", {"do": "seen", "what": f"chat:{chat}"})[0] == 200
    assert [s["chat"] for s, _ in waiting()] == [other]
    monkeypatch.setattr(notices, "asking", lambda c: True)
    me.say(chat, "print it", run="r3")
    assert waiting()[-1][0] == {"kind": "ready", "chat": chat, "failed": False, "asking": True}


@needs_web
def test_a_chat_that_ends_with_a_question_sends_only_the_question(tmp_path, service):
    with serving(tmp_path) as site:
        me = cookies(site("/api/auth/sign-up/email", ME)[2])
        ok(site("/api/notify", {"do": "on", **device("mine")}, me)), ok(site("/api/notify", {"do": "on", **device("desk")}, me))
        ok(says_(site, me, do="kind", kind="ready", on=True)), ok(says_(site, me, do="kind", kind="yes", on=True))
        ok(says_(site, me, do="kind", kind="yes", on=False, one=True, endpoint=device("desk")["endpoint"]))

        def chat(**said):
            with contextlib.closing(sqlite3.connect(tmp_path / "cfg" / "studio3d" / "accounts.db", timeout=20)) as db, db:
                user = db.execute('select id from "user"').fetchone()[0]
                db.execute("insert into notify_own values(?,?,?,?,?)", (said["chat"], user, time.time() * 1000, 0, json.dumps({"kind": "ready", **said})))
        put("yes", title="tag", printer="H3C", home="main", job="tag-1")
        chat(chat="c1", asking=True)
        service.wait(2)
        time.sleep(6)
        assert to(service) == {"mine": ["A print waits for your yes"], "desk": ["Claude has answered"]}          # desk doesn't hear of questions
        chat(chat="c2", asking=False)
        service.wait(4)
