"""Telling a phone that a print ended: what counts as news (the engine), who hears it, and what is really sent (the web server)."""
import base64
import json
import os
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest
from test_app import ME, ROOT, cookies, pytestmark as needs_web, serving
from test_people import add, ok

from studio3d import notices
from studio3d.app.features import printing

FAKES = os.path.join(ROOT, "tests", "fakes")
with open(os.path.join(FAKES, "notices.json"), encoding="utf-8") as f:
    CASES = json.load(f)
# the example in RFC 8291, appendix A
PHONE = {"p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
         "private": "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94", "auth": "BTBZMqHH6r4Tts7J_aSIgg"}
EXAMPLE = ("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_"
           "yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN")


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
        assert on(ben, "ben")[0] == 403                                             # no right to the printers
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
