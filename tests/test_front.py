"""The Rust front must answer exactly as Python does. Every route is asked both ways, on the same running engine."""
import http.client
import json
import os
import re
import signal
import socket
import threading
import time
import zipfile

import pytest

from conftest import HOME
from newer import older
from studio3d.app import front
from studio3d.app.server import App
from studio3d.app.web import Feature, Response
from studio3d.easy import settings

pytestmark = pytest.mark.skipif(not front.program(), reason="the Rust engine is not built (bin/build-native)")
SECRET = "a secret"
ENDLESS_CLOSED = threading.Event()


def endless():
    try:
        while True:
            yield b"x" * 1000
            time.sleep(0.01)
    finally:
        ENDLESS_CLOSED.set()


ECHO = Feature("echo", {
    "* /api/echo/*": lambda r: {"method": r.method, "path": r.path, "query": r.query, "person": r.person, "size": len(r.body),
                                "sum": sum(r.body) % 65521, "name": r.headers.get("X-File-Name"), "host": r.headers.get("X-Forwarded-Host")},
    "GET /api/parts": lambda r: Response(b"", "text/plain", stream=(b"part %d\n" % i for i in range(50))),
    "GET /api/endless": lambda r: Response(b"", "text/plain", stream=endless()),
    "GET /api/big": lambda r: Response(bytes(range(256)) * 80_000, headers={"Content-Disposition": 'attachment; filename="a b.bin"'}),
    "GET /api/broken": lambda r: 1 / 0,
})


@pytest.fixture
def both(tmp_path, monkeypatch):
    """The Rust front, and a Python engine that does everything itself: or it would ask the same Rust, and nothing would be compared."""
    app = App(0, str(tmp_path / "out"), str(tmp_path / "downloads"), SECRET)
    app.features.append(ECHO)
    threading.Thread(target=app.serve_forever, daemon=True).start()
    f = front.start(app.server_address[1], SECRET, app)
    assert f
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    yield app.server_address[1], f
    f.close()
    app.shutdown()
    app.server_close()


def ask(port, method, path, body=None, secret=SECRET, person="ada", **headers):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    h = {**HOME, "X-Engine-Secret": secret, **({"X-Person": person} if person else {}), **{k.replace("_", "-"): v for k, v in headers.items()}}
    try:
        c.request(method, path, body, {k: v for k, v in h.items() if v is not None})
        r = c.getresponse()
        kept = {k.lower(): v for k, v in r.getheaders() if k.lower() not in ("date", "server", "connection", "transfer-encoding")}
        body = r.read()
        if kept.get("content-type") == "application/json" and body:       # spaces between the parts may differ
            kept.pop("content-length", None)
            body = json.dumps(json.loads(body)).encode()
            body = re.sub(rb'"free": \d+', b'"free": 0', body)              # the disk fills a little between two calls
        return r.status, kept, body
    finally:
        c.close()


def same(both, *a, **k):
    python, f = both
    x, y = ask(python, *a, **k), ask(f.port, *a, **k)
    assert meant(x) == meant(y), a
    return y


def meant(answer):
    """What it says, whatever the order, and with 20 the same as 20.0: a browser can't tell them apart."""
    status, head, body = answer
    return status, head, older(json.loads(body)) if head.get("content-type") == "application/json" and body else body


def routes():
    app_routes = []
    from studio3d.app.server import load_features
    for f in load_features():
        for private, table in ((False, f.routes), (True, f.private)):
            app_routes += [(private, *key.split(" ", 1)) for key in table]
    return app_routes


# Asking twice gives two answers (a new id, a new key), looks around the network or the internet, or takes something away.
NOT_TWICE = {"/api/plates/start", "/api/account/agent", "/api/printer/discover", "/api/updates/check"}


def test_every_route_answers_the_same(both):
    seen = 0
    for private, method, path in routes():
        if path in NOT_TWICE:
            continue
        who = {"person": None, "X_Private": "1"} if private else {}
        path = path.replace("*", "nothing-here")
        for m in ("GET", "POST") if method == "*" else (method,):
            same(both, m, path, b"{}" if m != "GET" else None, **who)
            seen += 1
    assert seen > 70


def test_who_may_ask(both):
    for path in ("/api/jobs", "/mcp", "/mcp/files/x", "/nothing"):
        for secret in (None, "", "wrong", SECRET + "x"):
            assert same(both, "GET", path, secret=secret)[0] == 403
    assert same(both, "GET", "/api/jobs", person=None)[0] == 401
    assert same(both, "GET", "/health", secret=None)[0] == 200
    assert same(both, "POST", "/mcp", b"{}")[0] == 401
    assert b'"key"' not in same(both, "GET", "/api/maker/claude-key")[2]     # only for the web server itself


@pytest.mark.parametrize("path", ["/api/echo/a?x=1&y=%C3%A9&x=2", "/api/echo/caf%C3%A9%20one", "/api/echo/a%2Fb", "/api/echo/%2e%2e/x",
                                  "/api/echo/a?", "/api/echo/a?b=+%2B&c", "/api/echo//double"])
def test_addresses_arrive_untouched(both, path):
    assert same(both, "GET", path)[0] == 200


def test_bodies_and_headers_arrive_untouched(both):
    big = os.urandom(5_000_000)
    for method, body in (("POST", b""), ("POST", big), ("PUT", b"abc"), ("DELETE", None)):
        r = json.loads(same(both, method, "/api/echo/x", body, X_File_Name="a%20b.stl", X_Forwarded_Host="nas.local:8765")[2])
        assert r["size"] == len(body or b"") and r["name"] == "a%20b.stl" and r["host"] == "nas.local:8765"


def test_answers_come_back_untouched(both):
    assert len(same(both, "GET", "/api/big")[2]) == 20_480_000
    assert same(both, "HEAD", "/api/big")[2] == b""
    assert same(both, "GET", "/api/parts")[2].count(b"\n") == 50
    assert same(both, "GET", "/api/broken")[0] == 500
    assert same(both, "GET", "/api/no-such-thing")[0] == 404


def test_pieces_arrive_as_they_are_made_and_stop_when_the_browser_leaves(both):
    ENDLESS_CLOSED.clear()
    c = http.client.HTTPConnection("127.0.0.1", both[1].port, timeout=5)
    c.request("GET", "/api/endless", headers={**HOME, "X-Engine-Secret": SECRET, "X-Person": "ada"})
    r = c.getresponse()
    assert r.read(3000)
    r.close()
    c.close()
    assert ENDLESS_CLOSED.wait(5)


def test_a_file_too_big_is_refused(both):
    for port in (both[0], both[1].port):
        with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
            s.sendall(b"POST /api/echo/x HTTP/1.1\r\nHost: x\r\nX-Person: a\r\nX-Home: main\r\nX-Engine-Secret: " + SECRET.encode()
                      + b"\r\nContent-Length: 999999999\r\n\r\n")
            assert b" 413 " in s.recv(200)


def test_many_at_once(both):
    got = []
    ts = [threading.Thread(target=lambda i=i: got.append(ask(both[1].port, "POST", f"/api/echo/{i}", b"z" * i * 1000)[0])) for i in range(60)]
    [t.start() for t in ts]
    [t.join() for t in ts]
    assert got == [200] * 60


def test_it_comes_back_and_never_outlives_the_app(both):
    f = both[1]
    first = f._run
    os.kill(first.pid, signal.SIGKILL)
    end = time.monotonic() + 8
    while time.monotonic() < end and (f._run is first or not f.ready(0.2)):
        time.sleep(0.05)
    assert f._run is not first and ask(f.port, "GET", "/api/jobs")[0] == 200
    f._closed.set()
    f._run.stdin.close()                       # what the system does when the app is killed
    assert f._run.wait(5) == 0


def test_python_alone_when_it_is_missing_broken_or_switched_off(monkeypatch, tmp_path, capfd):
    monkeypatch.setenv("STUDIO3D_ENGINE", str(tmp_path / "missing"))
    assert front.start(1, SECRET) is None
    bad = tmp_path / "bad"
    bad.write_text("#!/bin/sh\nexit 3\n")
    bad.chmod(0o755)
    monkeypatch.setenv("STUDIO3D_ENGINE", str(bad))
    assert front.start(1, SECRET) is None
    monkeypatch.delenv("STUDIO3D_ENGINE")
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    assert front.program() is None


def test_filament_is_kept_in_one_list_whoever_writes_it(both, tmp_path, monkeypatch):
    port = both[1].port
    post = lambda to, action, **d: json.loads(ask(to, "POST", f"/api/spools/{action}", json.dumps(d).encode())[2])      # noqa: E731
    assert post(port, "add", brand="SUNLU", line="PETG", name="Ceramic", net_g=20000)["color"] == "#F4F9FF"
    assert post(both[0], "add", material="PLA", color="#112233")["added"] == [2]
    ts = [threading.Thread(target=post, args=(both[0] if i % 2 else port, "use"), kwargs={"spool": 1, "grams": 1, "job": f"job {i // 4}"}) for i in range(80)]
    [t.start() for t in ts]
    [t.join() for t in ts]
    assert post(port, "get", spool=1)["left_g"] == 19980                    # each job once, though four asked at the same time
    for path in ("/api/spools", "/api/spools/", "/api/spools/catalog", "/api/spools/nothing", "/api/spools%2Fcatalog"):
        same(both, "GET", path)
    for action, d in (("get", {"spool": 2}), ("get", {}), ("get", {"spool": 9}), ("list", {"need_g": 5}), ("find", {"code": "18200"}), ("use-file", {"file": "/etc/passwd"}),
                      ("weigh", {"spool": 1}), ("update", {"spool": 1, "color": "red"}), ("nothing", {}), ("photo", {}), ("address", {"address": "http://localhost"})):
        same(both, "POST", f"/api/spools/{action}", json.dumps(d).encode())
    for who in ({"person": None}, {"secret": "wrong"}, {"person": None, "X_Private": "1"}):
        assert same(both, "GET", "/api/spools", **who)[0] in (401, 403, 404)
    assert ask(port, "POST", "/api/spools/add", b"[1")[0] == 400


@pytest.mark.skipif(not settings.profiles_dir(), reason="needs Bambu Studio's own profiles")
def test_print_settings_answer_the_same(both):
    port = both[1].port
    ask_for = {"printer": "h3c", "material": "PETG", "goal": "strong", "brand": "SUNLU PETG"}
    changes = {"process": {"wall_loops": 6}, "filament": {"nozzle_temperature": 240}}
    kept = json.loads(ask(port, "POST", "/api/print-settings/save", json.dumps({**ask_for, "name": "Hooks", "changes": changes}).encode())[2])
    assert kept["said"] and not kept["can_undo"]
    for path, d in (("", {}), ("", {**ask_for, "every": True, "changes": changes}), ("", {"search": "fan"}), ("", {"kind": "fins"}), ("", {"goal": "x"}), ("/check", ask_for),
                    ("/check", {"changes": {"process": {"wall_loops": 99}}}), ("/save", {}), ("/save", {"name": "x"}), ("/undo", {"name": "Hooks"}),
                    ("/undo", {}), ("/delete", {"name": "nope"})):
        same(both, "POST", "/api/print-settings" + path, json.dumps(d).encode())
    assert ask(port, "POST", "/api/print-settings/check", b'{"changes": 3}')[0] == 400
    assert len(json.loads(same(both, "GET", "/api/print-settings/saved")[2])["saved"]) == 1
    assert ask(port, "POST", "/api/print-settings/delete", b'{"name": "Hooks"}')[0] == 200
    assert json.loads(same(both, "GET", "/api/print-settings/saved")[2]) == {"saved": []}


def test_finding_models_answers_the_same(both, tmp_path):
    port = both[1].port
    (tmp_path / "downloads").mkdir()
    with zipfile.ZipFile(tmp_path / "downloads" / "set.zip", "w") as z:
        z.writestr("a/left.stl", b"solid left")
        z.writestr("right.STL", b"solid right")
    with zipfile.ZipFile(tmp_path / "downloads" / "plate.3mf", "w") as z:
        z.writestr("3D/3dmodel.model", '<model><metadata name="Title">Plate</metadata><metadata name="License">BY-NC</metadata></model>')
        z.writestr("Metadata/plate_1.png", b"PNG")
    other = {"X_Home": "someoneElse1"}
    for path in ("", "/search", "/search?q=", "/search?q=phone+stand", "/search?q=hook&page=x", "/search?q=https://www.printables.com/model/1-x", "/licences", "/licences?ids=1,x",
                 "/model?id=1", "/downloads", "/picture", "/picture?where=downloads&file=plate.3mf", "/picture?where=downloads&file=set.zip", "/picture?u=https://evil.example/a.png",
                 "/picture?where=downloads&file=..%2Fplate.3mf", "/source?upload=nothing.stl"):
        for who in ({}, other):
            same(both, "GET", "/api/find" + path, **who)
    for path, d in (("/use", {"where": "downloads", "file": "set.zip"}), ("/use", {"where": "downloads", "file": "set.zip", "inside": "a/left.stl"}), ("/use", {}),
                    ("/use", {"where": "downloads", "file": "plate.3mf"}), ("/fetch", {}), ("/fetch", {"model": "1"}), ("/fetch", {"model": "1", "file": "2"}), ("/connect", {"token": "a b"}),
                    ("/connect", {})):
        same(both, "POST", "/api/find" + path, json.dumps(d).encode())
    same(both, "GET", "/api/find/source?upload=plate.3mf")
    for name, body in (("my%20set.zip", (tmp_path / "downloads" / "set.zip").read_bytes()), ("b%C3%A9.stl", os.urandom(3_000_000)), ("a.exe", b"x"), ("bad.zip", b"x"), ("", b"x")):
        a, b = (json.loads(ask(p, "POST", "/api/find/add", body, X_File_Name=name)[2]) for p in (both[0], port))
        assert {**a, "modified": 0} == {**b, "modified": 0}


def test_one_persons_files_stay_theirs_in_rust(both, tmp_path):
    port, mine, theirs = both[1].port, {}, {"X_Home": "someoneElse1"}
    (tmp_path / "downloads").mkdir()
    (tmp_path / "downloads" / "hook.stl").write_bytes(b"solid hook")
    get = lambda path, **who: json.loads(ask(port, "GET", path, **who)[2])                          # noqa: E731
    assert [f["file"] for f in get("/api/find/downloads", **mine)["files"]] == ["hook.stl"]
    assert get("/api/find/downloads", **theirs)["files"] == []
    use = json.dumps({"where": "downloads", "file": "hook.stl"}).encode()
    assert ask(port, "POST", "/api/find/use", use, **theirs)[0] == 400
    assert ask(port, "POST", "/api/find/add", b"solid mine", X_File_Name="mine.stl", **theirs)[0] == 200
    assert os.listdir(tmp_path / "out" / "_people" / "someoneElse1" / "_find" / "added") == ["mine.stl"]
    assert not (tmp_path / "out" / "_find" / "added").exists()
    for home in (None, "", "../main", "a/b/c/d/e/f", "short", "MAIN", "x" * 65):
        for path in ("/api/find/downloads", "/api/spools", "/api/print-settings/saved"):
            assert same(both, "GET", path, X_Home=home)[0] == 403, home


def test_a_file_that_stops_halfway_is_not_kept(both, tmp_path):
    with socket.create_connection(("127.0.0.1", both[1].port), timeout=5) as s:
        s.sendall(b"POST /api/find/add HTTP/1.1\r\nHost: x\r\nX-Person: a\r\nX-Home: main\r\nX-File-Name: a.stl\r\nX-Engine-Secret: " + SECRET.encode()
                  + b"\r\nContent-Length: 1000\r\n\r\nhalf")
    added = tmp_path / "out" / "_find" / "added"
    end = time.monotonic() + 5
    while time.monotonic() < end and not (added.exists() and not os.listdir(added)):
        time.sleep(0.05)
    assert added.exists() and not os.listdir(added)


def test_filament_answers_without_python():
    f = front.Front(front.program(), 9, SECRET)
    try:
        assert not f.ready(1)
        assert ask(f.port, "GET", "/api/spools")[0] == 200
    finally:
        f.close()


def test_a_plain_answer_when_python_is_not_there():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        nobody = s.getsockname()[1]
    f = front.Front(front.program(), nobody, SECRET)
    try:
        assert not f.ready(1)
        status, _, body = ask(f.port, "GET", "/api/jobs")
        assert status == 503 and "still starting" in json.loads(body)["error"]
    finally:
        f.close()
