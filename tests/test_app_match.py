"""The app's server in Rust (rust/app) must answer exactly as Python's does. Both use the same folders: each question is asked both ways.
Python's side runs with its Rust parts on, so that only one language opens the databases."""
import json
import threading
import time

import pytest

import rust_app
from studio3d.app.server import App, load_features
from newer import older
from test_front import ask
from test_front import meant as said

pytestmark = pytest.mark.skipif(not rust_app.program(), reason="rust/app is not built: cargo build --example engine -p studio3d-app")
SECRET = "a secret"
# Asking twice gives two answers (a new id, a new key), looks around the network or the internet, or takes something away.
NOT_TWICE = {"/api/plates/start", "/api/account/agent", "/api/printer/discover", "/api/updates/check"}
NEW = {"/api/maker/new", "/api/maker/tool"}


def meant(answer):
    return older(said(answer))


@pytest.fixture
def both(tmp_path):
    app = App(0, str(tmp_path / "out"), str(tmp_path / "downloads"), SECRET)
    threading.Thread(target=app.serve_forever, daemon=True).start()
    rust = rust_app.App(0, tmp_path / "out", tmp_path / "downloads", SECRET)
    yield app.server_address[1], rust.port
    rust.shutdown()
    rust.server_close()
    app.shutdown()
    app.server_close()


def alike(x, y):
    """The same answer, or both say no to something that no screen ever sends: only the words differ."""
    return meant(x) == meant(y) or (x[0] == y[0] == 400 and any(w in x[2] + y[2] for w in (b"missing '", b"'None'", b"bad request", b"Expecting")))


def same(both, *a, **k):
    x, y = (ask(p, *a, **k) for p in both)
    assert meant(x) == meant(y), a
    return y


def routes():
    for f in load_features():
        for private, table in ((False, f.routes), (True, f.private)):
            for key in table:
                yield (private, *key.split(" ", 1))


def test_every_route_answers_the_same(both):
    wrong = []
    for private, method, path in routes():
        if path in NOT_TWICE | NEW:
            continue
        who = {"person": None, "X_Private": "1"} if private else {}
        path = path.replace("*", "nothing-here")
        for m in ("GET", "POST") if method == "*" else (method,):
            for body in ((None,) if m == "GET" else (b"{}", b"", b"[1]", b"{")):
                x, y = (ask(p, m, path, body, **who) for p in both)
                if not alike(x, y):
                    wrong.append(f"{m} {path} {body}\n  python {str(x)[:700]}\n  rust   {str(y)[:700]}")
    assert not wrong, "\n".join(wrong)


def test_who_may_ask(both):
    for path in ("/api/jobs", "/mcp", "/mcp/files/x", "/nothing"):
        for secret in (None, "", "wrong", SECRET + "x"):
            assert same(both, "GET", path, secret=secret)[0] == 403
        same(both, "GET", path)
        same(both, "PUT", path, b"x")
    assert same(both, "GET", "/api/jobs", person=None)[0] == 401
    assert same(both, "GET", "/health", secret=None)[0] == 200
    assert same(both, "POST", "/mcp", b"{}")[0] == 401
    assert b'"key"' not in same(both, "GET", "/api/maker/claude-key")[2]
    for home in (None, "", "../main", "a/b/c/d/e/f", "short", "MAIN", "x" * 65):
        assert same(both, "GET", "/api/jobs", X_Home=home)[0] == 403, home


def test_people_without_rights_hear_the_same(both):
    who = {"X_Home": "someoneElse1", "X_May": "", "X_User": "u2", "X_Name": "Bea"}
    wrong = []
    for private, method, path in routes():
        if private or path in NOT_TWICE | NEW:
            continue
        for m in ("GET", "POST") if method == "*" else (method,):
            x, y = (ask(p, m, path.replace("*", "x"), None if m == "GET" else b"{}", **who) for p in both)
            if not alike(x, y):
                wrong.append(f"{m} {path}\n  python {str(x)[:500]}\n  rust   {str(y)[:500]}")
    assert not wrong, "\n".join(wrong)


def rpc(port, key, method, params=None, every=False):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}).encode()
    status, _, said = ask(port, "POST", "/mcp" + ("?tools=all" if every else ""), body, person=None, Authorization=f"Bearer {key}", X_App_Url="http://nas:8765")
    return status, json.loads(said)


@pytest.fixture
def key(both):
    return json.loads(ask(both[0], "POST", "/api/account/agent", b'{"name": "Tester"}')[2])["key"]


def test_agents_see_the_same(both, key):
    for method, params in (("initialize", {"protocolVersion": "2025-06-18"}), ("server/discover", {}), ("tools/list", {}), ("resources/list", {}), ("ping", {}), ("nothing", {})):
        a, b = (rpc(p, key, method, params) for p in both)
        assert older(a) == older(b), method
    a, b = (rpc(p, key, "tools/list", every=True)[1]["result"]["tools"] for p in both)
    assert older(a) == older(b)


# starts something, asks the internet, gives a new address each time, or changes what the other side then finds
TOO_MUCH = {"backup_now", "file_send", "find_models", "find_model", "find_fetch", "printers_discover", "template_bring",
            "settings_save", "settings_undo", "settings_delete"}


def test_every_tool_answers_the_same_without_anything(both, key):
    wrong = []
    for t in rpc(both[0], key, "tools/list", every=True)[1]["result"]["tools"]:
        name, need = t["name"], t["inputSchema"].get("required", [])
        if name in TOO_MUCH:
            continue
        usual = {k: {"string": "nothing-here", "integer": 1, "number": 1, "boolean": False, "array": ["nothing-here"], "object": {}}.get(str(v.get("type")), "x")
                 for k, v in t["inputSchema"]["properties"].items()}
        usual = {k: (t["inputSchema"]["properties"][k].get("enum") or [v])[0] for k, v in usual.items()}
        for given in ({}, {k: usual[k] for k in need}, {"wrong": 1}):
            x, y = (rpc(p, key, "tools/call", {"name": name, "arguments": given})[1] for p in both)
            if tidy(x) != tidy(y):
                wrong.append(f"{name} {given}\n  python {str(tidy(x))[:700]}\n  rust   {str(tidy(y))[:700]}")
    assert not wrong, "\n".join(wrong)


def tidy(said):
    out = []
    for b in said.get("result", {}).get("content", []):
        try:
            out.append(json.loads(b["text"]))
        except (KeyError, ValueError):
            out.append(b)
    return older(out or said)


def test_long_work_is_handed_over_and_picked_up_by_the_same_agent_only(tmp_path):
    from studio3d.app import auth
    a = rust_app.App(0, tmp_path / "out", None, SECRET, ENGINE_HOLD="1")
    try:
        key, other = (auth.new_agent(n)["key"] for n in ("One", "Two"))
        use = lambda k, tool, **given: rpc(a.port, k, "tools/call", {"name": tool, "arguments": given})[1]["result"]      # noqa: E731
        first = tidy({"result": use(key, "build_model", project="b", name="b", script="result = box(9, 9, 9)")})[0]
        assert "no such work" in use(other, "work_wait", id=first["working"])["content"][0]["text"]
        got, end = first, time.time() + 60
        while "working" in got and time.time() < end:
            got = tidy({"result": use(key, "work_wait", id=first["working"])})[0]
        assert "model.stl" in got["links"]
    finally:
        a.shutdown()
