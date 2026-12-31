"""Keys and Meshy in Rust (rust/maker) must answer exactly as the Python version does, send the same requests, and never send one twice."""
import json
import os
import random
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

from studio3d import rust
from studio3d.maker import keys, meshy
from studio3d.profiles import config_dir

pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
SEEDS = int(os.environ.get("MAKER_SEEDS", "150"))
REFUSED = (ValueError, KeyError, RuntimeError, OSError)


class Service(BaseHTTPRequestHandler):
    """Claude and Meshy at once: answers what it is told to, or hangs up."""
    def log_message(self, *a):
        pass

    def do_GET(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(n)) if n else None
        who = {k: self.headers.get(k) for k in ("Authorization", "x-api-key", "anthropic-version")}
        self.server.asked.append((self.command, self.path, body, who))
        status, data = self.server.answer(self.path)
        if status is None:
            self.close_connection = True
            return self.connection.close()
        self.send_response(status)
        if 300 <= status < 400:
            self.send_header("Location", "/elsewhere")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    do_POST = do_GET


@pytest.fixture
def service(monkeypatch):
    s = ThreadingHTTPServer(("127.0.0.1", 0), Service)
    s.asked, s.url = [], f"http://127.0.0.1:{s.server_address[1]}"
    threading.Thread(target=s.serve_forever, daemon=True).start()
    for k in ("STUDIO3D_MESHY_URL", "ANTHROPIC_BASE_URL"):
        monkeypatch.setenv(k, s.url)
    for k in ("ANTHROPIC_API_KEY", "MESHY_API_KEY", "THINGIVERSE_TOKEN"):
        monkeypatch.delenv(k, raising=False)
    yield s
    s.shutdown()
    s.server_close()


@pytest.fixture
def both(service, monkeypatch):
    """Ask each version the same thing. Returns its answer, and the requests it sent."""
    def same(fn, *a, but=lambda x: x):
        got = []
        for on in ("0", "1"):
            monkeypatch.setenv("STUDIO3D_RUST", on)
            service.asked.clear()
            try:
                r = ("ok", fn(*a))
            except REFUSED as e:
                r = (type(e).__name__, but(str(e)))
            got.append((r, list(service.asked)))
        assert got[0] == got[1], (fn.__name__, a)
        return got[0]
    return same


def test_keys_are_kept_alike(both):
    r = random.Random(1)
    path = os.path.join(config_dir(), "maker.json")
    for _ in range(SEEDS):
        had = r.choice([None, "{}", '{"blender": true, "meshy": "msy_é", "claude": ""}', '{"claude": "sk-ant-old", "thingiverse": "t"}'])
        name = r.choice(["claude", "meshy", "thingiverse", "openai", ""])
        key = r.choice(["", "  ", "sk-ant-", "msy_"]) + r.choice(["", "abc", "a b", "é", "a\tb", " x ", "a\n"])

        def go():
            os.makedirs(config_dir(), exist_ok=True)
            if had is None:
                if os.path.exists(path):
                    os.remove(path)
            else:
                with open(path, "w", encoding="utf-8") as f:
                    f.write(had)
            why = None
            try:
                keys._keep(name, key)
            except ValueError as e:
                why = str(e)
            kept = json.load(open(path, encoding="utf-8")) if os.path.exists(path) else None
            if why is None:
                assert os.stat(path).st_mode & 0o777 == 0o600
            return why, kept, [keys.get(s) for s in keys.SERVICES]
        both(go)
    both(keys.get, "openai")


def test_a_key_from_the_environment(both, monkeypatch):
    monkeypatch.setenv("MESHY_API_KEY", "msy_env")
    assert both(keys.get, "meshy")[0] == ("ok", "msy_env")
    keys._keep("meshy", "msy_mine")
    assert both(keys.get, "meshy")[0] == ("ok", "msy_mine")


ODD = [(200, b"not json"), (200, b"[]"), (200, b"{}"), (401, b"{}"), (402, b"no"), (403, b""), (404, b"gone"), (429, b""), (500, b"\xff broken msy_mine " * 40), (302, b""), (None, b"")]


def test_which_claude(both, service):
    r = random.Random(2)
    for n in range(SEEDS):
        models = [{k: v for k, v in {"id": f"claude-{i}", "line": r.choice(["opus", "opus", "sonnet", None]), "lifecycle": r.choice(["active", "retired", None]), "display_name": r.choice([f"Claude {i}", "", None]),
                                     "created_at": r.choice(["2026-01-01", "2026-05-01", "2025-01-01", None])}.items() if v is not None or r.random() < .3} for i in range(r.randint(0, 5))]
        for m in models:
            m.setdefault("id", "x")
        answer = (200, json.dumps({"data": models}).encode()) if r.random() < .7 else r.choice([x for x in ODD if x[1] != b"[]"])
        service.answer = lambda path: answer
        both(keys._try, "claude", f"sk-ant-a{n}")
        r1, asked = both(keys.model, f"sk-ant-b{n}")
        assert len(asked) == 1 and asked[0][1] == "/v1/models?limit=1000" and r1[1]["id"]
    service.answer = lambda path: (200, json.dumps({"data": [{"id": "new", "line": "opus"}]}).encode())
    assert both(keys.model, "sk-ant-again")[0] == ("ok", {"id": "new", "name": "new"})
    service.answer = lambda path: (500, b"")
    assert both(keys.model, "sk-ant-again") == (("ok", {"id": "new", "name": "new"}), [])              # remembered for an hour


def test_meshys_answers(both, service, tmp_path):
    keys._keep("meshy", "msy_mine")
    photo = tmp_path / "a.jpg"
    photo.write_bytes(bytes(range(256)) * 9)
    dropped = lambda s: s.split("trying again")[0]                             # what went wrong has another name in each language
    good = [{"balance": n} for n in (0, 5, 1000, 1234567, None, "x")] + [{"id": "t-1"}, {"id": None, "result": "t-2"}, {"id": 5}, {"result": ""}, {"status": "SUCCEEDED", "output": {}, "progress": 50}]
    for answer in [*ODD, *((200, json.dumps(g).encode()) for g in good)]:
        service.answer = lambda path: answer
        if answer[1] != b"[]":
            both(keys._try, "meshy", "msy_mine")
            both(meshy.balance)
        both(meshy._look, "ab-12")
        for fn, a in ((meshy.start, (str(photo), None)), (meshy.start, (None, "é" * 900)), (meshy.start, ("", None)), (meshy.start_picture, ("a cat", None)), (meshy.start_picture, ("x" * 2100, str(photo)))):
            if answer[1] != b"[]":
                _, asked = both(fn, *a, but=dropped)
                assert len(asked) == 1 and asked[0][3]["Authorization"] == "Bearer msy_mine"        # paid for once at most
    for task in ("", "-", "../x", "a/b", "é", "a?b"):
        assert both(meshy._look, task)[0][0] == "ValueError"
    keys._keep("meshy", "")
    assert both(meshy.start, None, "cat")[0][0] == "RuntimeError"


def test_downloads(both, service, tmp_path):
    to = tmp_path / "m.glb"

    def get(url, most):
        to.write_bytes(b"old")
        try:
            meshy._download(url, "model file", str(to), most)
        finally:
            get.left = to.read_bytes()
        return get.left
    data = os.urandom(300_000)
    for answer in ((200, data), (200, b""), (404, b"x"), (None, b"")):
        service.answer = lambda path: answer
        for most in (300_000, 299_999):
            (how, _), asked = both(get, service.url + "/m.glb", most)
            assert not asked[0][3]["Authorization"] and (how == "ok" or get.left == b"old")
    for url in (None, "", "http://elsewhere.example/x", "file:///etc/passwd"):
        assert both(get, url, 10)[1] == []
    assert os.listdir(tmp_path / "") and not [f for f in os.listdir(tmp_path) if f.endswith((".part", ".new"))]


def test_questions(tmp_path, monkeypatch):
    """A long random walk: each version sees what the other one wrote, and both say the same about it."""
    from studio3d.maker import asks
    told, pick = [], random.Random(5)
    monkeypatch.setattr(asks.notices, "asks", lambda *a, **k: told.append(k))
    root, ids, model, keys_of = str(tmp_path), [], {}, {}

    def ask(on, fn, *a):
        monkeypatch.setenv("STUDIO3D_RUST", on)
        try:
            return fn(*a)
        except asks.NeedsYes as e:
            return ("needs a yes", e.ask)
        except ValueError as e:
            return str(e)
    for _ in range(400):
        what, chat, once, on = pick.choice("abc"), pick.choice(["c1", "c2"]), pick.random() < .7, pick.choice("01")
        open_ = [i for i in ids if model[i] == "waiting"]
        if pick.random() < .5 or not ids:
            mine = [i for i in ids if keys_of[i] == (chat, what)]
            before = len(told)
            r = ask(on, asks.raise_or_use, root, chat, "Spend “5”?", what, pick.choice([None, "5 credits"]), once)
            if yes := next((i for i in mine if model[i] == "yes"), None):
                assert model[r["id"]] == "yes" and r["id"] in mine and len(told) == before, yes
                if once:
                    model[r["id"]] = "used"
            else:
                a = r[1]
                if waits := [i for i in mine if model[i] == "waiting"]:
                    assert a["id"] == waits[0] and len(told) == before
                else:
                    assert len(told) == before + 1 and told[-1] == {"chat": chat, "ask": a["id"], "paid": bool(a["cost"])}
                    ids.append(a["id"])
                    model[a["id"]], keys_of[a["id"]] = "waiting", (chat, what)
        else:
            i, yes, only = pick.choice(ids), pick.random() < .5, pick.random() < .8
            r = ask(on, asks.answer, root, i, yes, only)
            if only and i not in open_:
                assert r == "that question is no longer open"
            else:
                model[i] = r["state"]
                assert r["state"] == ("yes" if yes else "no")
        assert ask("0", asks.pending, root) == ask("1", asks.pending, root)
        assert [a["id"] for a in asks.pending(root)] == [i for i in ids if model[i] == "waiting"]
        i = pick.choice(ids)
        assert ask("0", asks.state, root, i) == ask("1", asks.state, root, i) == model[i]
    for bad in ("", "../../x", "0" * 15, "G" * 16):
        assert ask("0", asks.state, root, bad) == ask("1", asks.state, root, bad) == "unknown question"
    assert ask("0", asks.state, root, "0" * 16) == ask("1", asks.state, root, "0" * 16) == "expired"
    old = os.path.join(root, "_asks", ids[0] + ".json")
    with open(old, encoding="utf-8") as f:
        a = json.load(f)
    for on in "01":
        with open(old, "w", encoding="utf-8") as f:
            json.dump({**a, "made": 5}, f)
        assert ids[0] not in str(ask(on, asks.pending, root)) and not os.path.exists(old)
