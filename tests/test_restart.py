"""The app stops in the middle of things and comes back: killed, not asked. Needs Node and a build of web/."""
import http.cookiejar
import json
import os
import re
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.error
from pathlib import Path
import urllib.request

import pytest
import rust_app
import trimesh

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.join(HERE, "..", "harness"), HERE]
from fakes import claude  # noqa: E402
from fakes.claude import text, tool  # noqa: E402
from studio3d import keep  # noqa: E402
from studio3d.app.server import Web  # noqa: E402
from studio3d.maker import keys  # noqa: E402
from test_app import ME, ROOT, pytestmark  # noqa: E402, F401
from test_chat import HOOK, SLIDER, Person, custom, errors, read, words  # noqa: E402
from test_people import SOLID  # noqa: E402


class Home:
    """The whole app as `app serve` starts it, on one address, that can be killed and started again."""

    def __init__(self, tmp, env):
        self.tmp, self.env = tmp, env
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.me = Person(f"http://127.0.0.1:{self.port}", "me")
        self.p = None
        self.start()

    def start(self):
        self.log = open(self.tmp / "log", "a")
        self.p = subprocess.Popen([*rust_app.command(), "app", "serve", "--port", str(self.port), "--out", str(self.tmp / "out")],
                                  env=self.env, stdout=self.log, stderr=self.log)
        until(self.up, 30, self.said)

    def up(self):
        try:
            return self.me.ask("/health")[1].get("engine")
        except OSError:
            return False

    def said(self):
        return (self.tmp / "log").read_text()

    def kill(self, how=signal.SIGKILL):
        started = family(self.p.pid)
        self.p.send_signal(how)
        self.p.wait(15)
        gone(started)                                                # nothing of it stays behind, at work or holding the address
        until(lambda: not port_open(self.port), 10)

    def again(self, how=signal.SIGKILL):
        self.kill(how)
        self.start()


def processes():
    out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,stat=,args="], capture_output=True, text=True).stdout
    return [(int(a), int(b), s, c) for a, b, s, c in (x.split(None, 3) for x in out.splitlines() if len(x.split(None, 3)) == 4) if s[0] != "Z"]


def family(pid):
    """{pid: command} of everything this process started, and what those started."""
    all_, got, more = processes(), {}, [pid]
    while more:
        more = [p for p, parent, _, _ in all_ if parent in more]
        got |= {p: c for p, _, _, c in all_ if p in more}
    return got


def gone(started, seconds=5):
    left = lambda: {p: c for p, _, _, c in processes() if started.get(p) == c}  # noqa: E731
    try:
        until(lambda: not left(), seconds)
    except AssertionError:
        raise AssertionError(f"still running: {left()}") from None


def port_open(port):
    with socket.socket() as s:
        return s.connect_ex(("127.0.0.1", port)) == 0


def until(f, seconds=20, said=lambda: ""):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if r := f():
            return r
        time.sleep(0.05)
    raise AssertionError(f"that never happened\n{said()}")


@pytest.fixture
def home(tmp_path, monkeypatch):
    for k in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "MESHY_API_KEY", "STUDIO3D_BAMBU"):
        monkeypatch.delenv(k, raising=False)
    fake = claude.start()
    keys.save("claude", claude.KEY)
    h = Home(tmp_path, {**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness"), "ANTHROPIC_BASE_URL": fake.url, "STUDIO3D_MESHY_URL": "http://127.0.0.1:9"})
    h.fake = fake
    assert h.me.ask("/api/auth/sign-up/email", ME)[0] == 200
    yield h
    h.p.terminate()
    h.p.wait(15)
    fake.shutdown()


def begin(me, chat, what, until_):
    """Send a message and leave as soon as `until_` is true of something that came back."""
    class Gone(Exception):
        pass

    def on(e):
        if until_(e):
            raise Gone
    with pytest.raises(Gone):
        me.say(chat, what, on=on)


def carry_on(me, chat):
    run = me.ask("/api/chat/continue", {"chat": chat})[1]["runId"]
    with me.open(f"/api/chat?runId={run}&offset=-1") as r:
        return read(r)


@pytest.mark.parametrize("how", [signal.SIGKILL, signal.SIGTERM], ids=["crash", "update"])
def test_an_answer_cut_off_in_its_words_is_written_again(home, how):
    me, chat = home.me, home.me.new()
    home.fake.slow, home.fake.script = 0.1, [[text("one two three four five six seven eight nine ten")], [text("one two done")], [text("Fine.")]]
    begin(me, chat, "count", lambda e: e["type"] == "TEXT_MESSAGE_CONTENT")
    home.again(how)
    got = me.ask(f"/api/chat?threadId={chat}")[1]                    # still signed in, and the question is there
    assert got["cutOff"] == {"again": True} and got["activeRun"] is None and "count" in json.dumps(got["messages"])
    ev = carry_on(me, chat)
    assert not errors(ev) and words(ev) == "one two done"
    assert home.fake.seen[1][0]["messages"] == home.fake.seen[0][0]["messages"]        # nothing was added or said twice
    got = me.ask(f"/api/chat?threadId={chat}")[1]
    assert got["cutOff"] is None and "one two done" in json.dumps(got["messages"])
    assert me.ask("/api/chat/continue", {"chat": chat})[1] == {"runId": None}
    home.fake.slow = 0
    assert words(me.say(chat, "thanks", run="r2")) == "Fine."


SLOW = "def build():\n    n = 0\n    while True:\n        n += 1\n    return box(10, 10, 10).on_bed()\n"


def test_a_dropped_connection_never_sends_a_message_twice(home):
    """The page sends the same message again with the last thing it heard. That is the same answer, or gone, never a new one."""
    me, chat = home.me, home.me.new()
    home.fake.slow, home.fake.script = 0.05, [[text("one two three four five six")], [text("not this")]]
    ids = []

    def resend():
        body = {"threadId": chat, "runId": "r1", "state": {}, "tools": [], "context": [], "forwardedProps": {},
                "messages": [{"id": "m-r1", "role": "user", "content": "count", "parts": [{"type": "text", "content": "count"}]}]}
        return me.open("/api/chat", body, {"X-Run-Id": "r1", "Last-Event-ID": ids[-1]})
    begin(me, chat, "count", lambda e: e["type"] == "TEXT_MESSAGE_CONTENT")
    with me.open("/api/chat?runId=r1&offset=-1") as r:
        ids.append(next(x for x in r if x.startswith(b"id: "))[4:].strip().decode())
    with resend() as r:
        assert words(read(r)).endswith("six")
    assert len(home.fake.seen) == 1
    home.again()
    with pytest.raises(urllib.error.HTTPError) as e:
        resend()
    assert e.value.code == 410 and len(home.fake.seen) == 1
    assert json.dumps(me.ask(f"/api/chat?threadId={chat}")[1]["messages"]).count('"count"') == 1


def test_the_installed_app_has_what_it_needs_to_open_alone(home):
    with home.me.open("/sw.js") as r:
        first = r.read().decode().split("\n", 1)[0]
    shell, files = json.JSONDecoder().raw_decode(first[first.index("SHELL = ") + 8:])[0], json.JSONDecoder().raw_decode(first[first.index("FILES = ") + 8:])[0]
    assert "script-src 'self' 'sha256-" in shell["csp"] and "unsafe-inline'" not in shell["csp"].split("style-src")[0]
    for f in files:
        with home.me.open(f) as r:
            assert r.status == 200, f
    needs = set(re.findall(r'(?:src|href)="(/assets/[^"]+)"', shell["html"]))
    assert needs and needs <= set(files) and "@" not in shell["html"].split("<body>")[1].split("<script")[0]


@pytest.mark.parametrize("how", [signal.SIGKILL, signal.SIGTERM], ids=["crash", "update"])
def test_a_tool_that_may_have_run_is_not_run_again(home, how):
    me, chat = home.me, home.me.new()
    home.fake.script = [[text("Building."), tool("t1", "build_model", name="Slow", script=SLOW)], [text("I looked. Shall I build it again?")]]
    begin(me, chat, "a box", lambda e: e["type"] == "CUSTOM" and e["name"] == "working")
    home.again(how)
    ev = carry_on(me, chat)
    assert not errors(ev) and words(ev).startswith("I looked")
    asked, answered = home.fake.seen[1][0]["messages"][-2:]
    assert [b["type"] for b in asked["content"]] == ["thinking", "text", "tool_use"] and asked["content"][0]["signature"] == "sig-1"
    assert "unclear if it finished" in json.dumps(answered) and len(home.fake.seen) == 2
    assert not [e for e in me.ask(f"/api/maker/made?chat={chat}")[1]["events"] if e["type"] == "model"]


def test_what_a_tool_finished_is_handed_over_after_the_restart(home):
    """The tool was done, and the app stopped before Claude heard about it."""
    me = home.me
    for _ in range(12):                                              # both are asked for at once, and either may get its turn first
        chat, first = me.new(), []
        home.fake.script = [[tool("t1", "build_model", name="Desk hook", script=HOOK, sliders=[SLIDER]), tool("t2", "build_model", name="Slow", script=SLOW.replace("while True", "for i in range(150_000_000)"))],
                            [text("Your hook is ready.")]]
        begin(me, chat, "two things", lambda e: e["type"] == "CUSTOM" and e["name"] == "working" and not first.append(e["value"]["call"]))
        if first == ["t1"]:
            break
        me.ask("/api/chat/stop", {"chat": chat})
    calls = home.tmp / "out" / "_maker" / chat / "calls"
    until(lambda: (calls / "t2.json").exists())                      # t1 is done, t2 has its turn
    home.again()
    ev = carry_on(me, chat)
    assert words(ev) == "Your hook is ready."
    one, two = [b for b in home.fake.seen[-1][0]["messages"][-1]["content"] if b["type"] == "tool_result"]
    assert one["tool_use_id"] == "t1" and [b["type"] for b in one["content"]] == ["text", "image"] and "Desk hook" in one["content"][0]["text"]
    assert two["tool_use_id"] == "t2" and "The app restarted" in json.dumps(two)
    assert len([e for e in me.ask(f"/api/maker/made?chat={chat}")[1]["events"] if e["type"] == "model"]) == 1


def test_a_tool_is_not_called_failed_when_the_engine_goes_first(home):
    """The engine is gone while the web server still runs: Claude must not hear anything yet."""
    me, chat = home.me, home.me.new()
    home.fake.script = [[tool("t1", "build_model", name="Slow", script=SLOW)], [text("I looked.")]]
    begin(me, chat, "a box", lambda e: e["type"] == "CUSTOM" and e["name"] == "working")
    web, = [int(p) for p in subprocess.run(["pgrep", "-P", str(home.p.pid), "node"], capture_output=True, text=True).stdout.split()]
    os.kill(web, signal.SIGSTOP)                                     # it can't stop along with the engine
    home.p.send_signal(signal.SIGKILL)
    home.p.wait()
    # it notices both at once now: that the engine is gone and that it should stop itself
    os.kill(web, signal.SIGCONT)
    until(lambda: not port_open(home.port), 10)
    assert len(home.fake.seen) == 1
    home.start()
    ev = carry_on(me, chat)
    assert words(ev) == "I looked." and "it is unclear if it finished" in json.dumps(home.fake.seen[1][0]["messages"][-1])


def test_a_lost_line_to_the_engine_is_picked_up_again(home, tmp_path):
    """Only the way to the engine breaks (the Rust front started again). The tool goes on, runs once, and its result still arrives."""
    fronts = [p for p, parent, _, c in processes() if parent == home.p.pid and "node" not in c and "python" not in c.lower()]
    if not fronts:
        pytest.skip("the Rust front is not built")
    me, chat = home.me, home.me.new()
    slow = HOOK.replace("def build():", "def build():\n    for i in range(60_000_000):\n        pass", 1)
    home.fake.script = [[tool("t1", "build_model", name="Desk hook", script=slow, sliders=[SLIDER])], [text("Ready.")]]
    done = []

    def on(e):
        if e["type"] == "CUSTOM" and e["name"] == "working" and not done:
            done.append(1)
            os.kill(fronts[0], signal.SIGKILL)
    ev = me.say(chat, "a hook", on=on)
    assert done and words(ev) == "Ready." and "Desk hook" in json.dumps(home.fake.seen[1][0]["messages"][-1])
    assert len([e for e in me.ask(f"/api/maker/made?chat={chat}")[1]["events"] if e["type"] == "model"]) == 1


def test_a_new_message_after_a_restart_works_too_and_it_stops_trying(home):
    me, chat = home.me, home.me.new()
    home.fake.script = [[tool("t1", "build_model", name="Slow", script=SLOW)], [text("Hello.")]]
    begin(me, chat, "a box", lambda e: e["type"] == "CUSTOM" and e["name"] == "working")
    home.again()
    ev = me.say(chat, "never mind", run="r2")
    assert not errors(ev) and words(ev) == "Hello."
    home.fake.slow, home.fake.script = 0.2, [[text("a b c d e f g h i j k")] for _ in range(4)]
    begin(me, chat, "again", lambda e: e["type"] == "TEXT_MESSAGE_CONTENT")
    for more in (True, True, False):
        home.again()
        assert me.ask(f"/api/chat?threadId={chat}")[1]["cutOff"] == {"again": more}
        assert me.ask("/api/chat/continue", {"chat": chat})[1]["runId"]                  # a person can still ask for it


def test_a_model_being_made_ready_is_finished_after_a_restart(home):
    me, out = home.me, home.tmp / "out"
    status, r = me.ask("/api/upload", SOLID, {"X-File-Name": "corner.stl", "Content-Type": "application/octet-stream"})
    assert status == 200
    asked = {"upload": r["upload"], "printer": "a1", "material": "PLA", "goal": "everyday"}
    assert me.ask("/api/prepare?work=abcdefgh01")[1]["state"] == "unknown"
    home.kill()
    # what the app leaves when it is killed halfway, and one that already stopped it twice
    os.makedirs(out / "_work", exist_ok=True)
    left = {"state": "working", "asked": asked, "at": time.time(), "tries": 1, "user": "", "name": "", "may": ["prints"]}
    keep.write_json(str(out / "_work" / "abcdefgh01.json"), left)
    keep.write_json(str(out / "_work" / "abcdefgh02.json"), {**left, "tries": 2})
    (out / "_work" / "abcdefgh03.json").write_text('{"state": "wor')
    home.start()
    how = lambda n: me.ask(f"/api/prepare?work=abcdefgh0{n}")[1]
    until(lambda: how(1)["state"] == "done", 60, home.said)
    assert [j["job"] for j in me.ask("/api/jobs")[1]["jobs"]] == [how(1)["job"]]
    assert how(2)["state"] == "failed" and "gave up" in how(2)["error"]
    # the same work sent twice is done once
    made = me.ask("/api/jobs")[1]["jobs"][0]["made"]
    assert me.ask("/api/prepare", {**asked, "work": "abcdefgh01"})[1]["job"] == how(1)["job"]
    assert me.ask("/api/jobs")[1]["jobs"][0]["made"] == made
    assert me.ask("/api/prepare", {**asked, "work": "../../../x"})[0] == 400


def test_an_update_may_stop_it_while_a_model_is_made_ready(home):
    """Docker asks it to stop, rather than killing it. That must not be written down as a failure."""
    me = home.me
    big = trimesh.creation.icosphere(subdivisions=7, radius=30).export(file_type="stl")            # takes a while
    r = me.ask("/api/upload", big, {"X-File-Name": "ball.stl", "Content-Type": "application/octet-stream"})[1]

    def ask():
        try:
            me.ask("/api/prepare", {"upload": r["upload"], "printer": "a1", "material": "PLA", "goal": "everyday", "work": "abcdefgh01"})
        except OSError:
            pass                                                     # it went away, as expected
    t = threading.Thread(target=ask)
    t.start()
    kept = home.tmp / "out" / "_work" / "abcdefgh01.json"
    until(kept.exists)
    home.p.terminate()
    home.p.wait(15)
    t.join(15)
    assert json.loads(kept.read_text())["state"] == "working"
    home.start()
    until(lambda: me.ask("/api/prepare?work=abcdefgh01")[1]["state"] == "done", 60, home.said)
    assert len(me.ask("/api/jobs")[1]["jobs"]) == 1


def test_the_web_server_is_started_again_without_the_engine(home):
    def web():
        r = subprocess.run(["pgrep", "-P", str(home.p.pid), "-f", "serve.mjs"], capture_output=True, text=True)
        return int(r.stdout.split()[0]) if r.stdout.strip() else None
    was = web()
    os.kill(was, signal.SIGKILL)
    until(lambda: web() not in (None, was) and home.up(), 20, home.said)
    assert home.p.poll() is None and home.me.ask("/api/jobs")[0] == 200


def test_a_script_at_work_ends_with_the_app(home):
    me, chat = home.me, home.me.new()
    home.fake.script = [[tool("t1", "build_model", name="Slow", script=SLOW)]]
    begin(me, chat, "a box", lambda e: e["type"] == "CUSTOM" and e["name"] == "working")
    until(lambda: any("setrlimit" in c or "studio3d.sandbox" in c or "script-job" in c for c in family(home.p.pid).values()))
    home.kill()                                                      # looks for itself that nothing is left
    home.start()


def test_helpers_never_outlive_us(tmp_path):
    """Whatever we start, such as the slicer or Blender, and what those start themselves. Also when it takes too long."""
    def mine():
        return {p: c for p, _, _, c in processes() if "sleep 98" in c}
    code = "import sys; from studio3d import helper; helper.run(['sh', '-c', 'sleep 987 & sleep 986'], timeout=float(sys.argv[1]))"
    env = {**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness")}
    p = subprocess.Popen([sys.executable, "-c", code, "60"], env=env)
    until(lambda: len(mine()) >= 3)
    started = family(p.pid)
    assert len(started) >= 4                                         # the shell, two sleeps and the watcher
    p.kill()
    p.wait()
    gone(started)
    r = subprocess.run([sys.executable, "-c", code, "0.5"], env=env, capture_output=True, text=True, timeout=20)
    assert "TimeoutExpired" in r.stderr
    until(lambda: not mine(), 5)


def test_a_watcher_that_is_gone_is_replaced(tmp_path):
    from studio3d import helper
    assert helper.run(["cat"], input="hello", capture_output=True, text=True).stdout == "hello"
    old = helper._watcher
    old.kill()
    old.wait()
    assert helper.run(["cat"], input="again", capture_output=True, text=True, timeout=5).stdout == "again"
    assert helper._watcher is not old and helper._watcher.poll() is None and not helper._going


def test_a_web_server_that_hangs_is_replaced(tmp_path):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    # answers three times and then never again; the second start is fine
    script = tmp_path / "s.py"
    script.write_text(f"""
import http.server, os, time
first = not os.path.exists({str(tmp_path / 'seen')!r}); open({str(tmp_path / 'seen')!r}, 'a').write('x')
n = 0
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        global n
        n += 1
        if first and n > 2: time.sleep(99)
        self.send_response(200); self.end_headers()
    def log_message(self, *a): pass
http.server.HTTPServer.allow_reuse_address = True
http.server.HTTPServer(('127.0.0.1', {port}), H).serve_forever()
""")
    w = Web([sys.executable, str(script)], dict(os.environ), f"http://127.0.0.1:{port}/health")
    w.EVERY, w.MISSES, w.WAIT = 0.2, 2, 0.5
    import threading
    t = threading.Thread(target=w.run)
    t.start()
    try:
        until(lambda: (tmp_path / "seen").exists() and (tmp_path / "seen").read_text() == "xx", 20)
    finally:
        until(lambda: w._run)
        time.sleep(0.5)
        w.close()
        t.join(10)
    assert not t.is_alive()


def test_a_file_is_whole_even_when_writing_it_fails(tmp_path):
    p = tmp_path / "x.json"
    keep.write_json(str(p), {"a": 1}, 0o600)
    assert oct(p.stat().st_mode & 0o777) == "0o600"
    with pytest.raises(TypeError):
        keep.write_json(str(p), {"a": object()})
    with pytest.raises(TypeError):
        keep.write(str(p), None)
    assert json.loads(p.read_text()) == {"a": 1} and os.listdir(tmp_path) == ["x.json"]


@pytest.mark.skipif(not sys.platform.startswith("linux"), reason="signals one thread by hand")
def test_a_stop_is_heard_whichever_thread_gets_it_and_a_stuck_web_server_does_not_hold_it_up(tmp_path):
    """The kernel may give the signal to any thread, and Python answers it only in the main one."""
    script = tmp_path / "main.py"
    script.write_text(
        "import os, signal, sys, threading, time\n"
        "from studio3d.app.server import Web\n"
        "Web.GRACE = 1\n"
        "child = 'import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); print(1, flush=True); time.sleep(60)'\n"
        "w = Web([sys.executable, '-c', child], dict(os.environ), 'http://127.0.0.1:9/health')\n"
        "signal.signal(signal.SIGTERM, lambda *_: w.close())\n"
        "t = threading.Thread(target=lambda: time.sleep(60), daemon=True)\n"
        "t.start()\n"
        "threading.Timer(1.5, lambda: signal.pthread_kill(t.ident, signal.SIGTERM)).start()\n"
        "sys.exit(w.run())\n")
    r = subprocess.run([sys.executable, str(script)], env={**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness")}, timeout=20, capture_output=True, text=True)
    assert r.returncode == 0, r.stderr


def test_a_thread_that_still_waits_does_not_hold_up_the_end(tmp_path):
    code = """if 1:
        import sys, threading, time
        from studio3d.app import server
        server.Web.run = lambda self: threading.Thread(target=time.sleep, args=(60,)).start() or 0
        server.os.path.exists = lambda p, real=server.os.path.exists: True if str(p).endswith("server.js") else real(p)
        sys.exit(server.serve(0, sys.argv[1]))"""
    t = time.time()
    r = subprocess.run([sys.executable, "-c", code, str(tmp_path / "out")], capture_output=True, text=True, timeout=55,
                       env={**os.environ, "XDG_CONFIG_HOME": str(tmp_path / "config"), "PYTHONPATH": os.path.join(ROOT, "harness")})
    assert r.returncode == 0, r.stderr
    assert time.time() - t < 30
