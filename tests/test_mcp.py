"""Outside agents, with the official MCP client: the protocol, files, long work, and what each key may do."""
import asyncio
import base64
import json
import os
import pathlib
import re
import sys
import threading
import time
import urllib.error
import urllib.request

import httpx2
import pytest
from mcp import Client, StdioServerParameters, stdio_client
from mcp.client.streamable_http import streamable_http_client

from conftest import HOME
from studio3d.app import agents, auth
from studio3d.app.server import App
from studio3d.app.web import Tool, text
from studio3d.easy import printer
from test_app import ME, cookies, pytestmark as needs_web, site  # noqa: F401
from test_bambu import fake, job  # noqa: F401

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def data(r, error=False):
    assert bool(r.is_error) is error, r.content
    return json.loads(r.content[0].text) if not error else r.content[0].text


def talk(url, key, fn, mode="auto", **headers):
    async def go():
        async with httpx2.AsyncClient(headers={"Authorization": f"Bearer {key}", **headers}, timeout=90) as web:
            async with Client(streamable_http_client(url, http_client=web), mode=mode) as c:
                return await fn(c)
    return asyncio.run(go())


@pytest.fixture
def engine(tmp_path):
    """The engine alone. The web server adds the secret and the address, so the client here does."""
    s = App(0, str(tmp_path / "out"), str(tmp_path / "dl"))
    threading.Thread(target=s.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{s.server_address[1]}"
    mine = auth.new_agent("Test agent")

    def run(fn, key=mine["key"], mode="auto"):
        return talk(base + "/mcp", key, fn, mode, **{**HOME, "X-Engine-Secret": s.secret, "X-App-Url": base})
    run.app, run.id, run.base = s, mine["id"], base
    yield run
    s.shutdown()
    s.server_close()


@needs_web
@pytest.mark.parametrize("mode", ["auto", "legacy"])
def test_a_real_client_makes_and_prepares_a_model_through_the_whole_app(site, mode):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    key = json.loads(site("/api/account/agent", {"name": "Laptop"}, me)[1])["key"]

    async def go(c):
        assert c.protocol_version == ("2026-07-28" if mode == "auto" else "2025-11-25")
        assert c.server_info.title == "Bambuly MCP" and "overview" in c.instructions
        assert {"print_prepare", "printer_control", "spools_save", "build_model"} <= {t.name for t in (await c.list_tools()).tools}
        assert (await c.list_resources()).resources
        made = await c.call_tool("design_make", {"tool": "spacer", "params": {"outside": 30}, "name": "foot"})
        assert made.content[1].type == "image"
        built = data(await c.call_tool("build_model", {"project": "block", "name": "block", "script": "result = box(20, 20, 10)"}))
        assert built["file"].endswith(".stl")
        where = data(await c.call_tool("file_send", {"name": "brought.stl"}))["send_to"]
        got = await asyncio.to_thread(lambda: urllib.request.urlopen(data(made)["links"]["stl"]).read())
        up = await asyncio.to_thread(lambda: json.load(urllib.request.urlopen(urllib.request.Request(where, got, method="PUT"))))
        assert up == {"file": "brought.stl"}
        for what in ({"file": "brought.stl"}, {"project": "block"}):
            plan = data(await c.call_tool("print_prepare", {**what, "printer": "a1", "material": "PLA"}))
            assert plan["slice"]["sliced"] is False or plan["links"]["sliced"]
        jobs = data(await c.call_tool("prints_list", {"search": "brought"}))["jobs"]
        assert [j["job"] for j in jobs] == ["brought"]
        data(await c.call_tool("prints_delete", {"jobs": ["brought"]}))
        assert "no printer" in data(await c.call_tool("print_request", {"job": "block", "printer": "H3C"}), error=True)
    talk(f"http://127.0.0.1:{site.port}/mcp", key, go, mode)
    names = {d["id"] for d in json.loads(site("/api/designs", cookie=me)[1])["designs"]}
    assert {"foot", "block"} <= names                                    # the person sees what agents made
    assert site("/api/designs/picture?id=block", cookie=me)[1][:4] == b"\x89PNG"
    seen = json.loads(site("/api/account", cookie=me)[1])["agents"][0]
    assert seen["name"] == "Laptop" and seen["app"]


def test_every_feature_loaded_and_tools_are_well_formed(engine):
    names = [t["name"] for t in engine.app.agents.listing()]
    assert {f.id for f in engine.app.features} >= {"account", "designs", "files", "find", "knowledge", "maker", "print-settings", "printers", "printing", "spools", "templates", "tools"}
    assert len(names) == len(set(names)) and all(re.fullmatch(r"[a-z_]{3,40}", n) for n in names)


def test_the_daily_list_is_short_and_the_rest_can_be_found_and_used(engine):
    async def go(c):
        names = {t.name for t in (await c.list_tools()).tools}
        assert len(names) == len(agents.DAILY) < 40 and "prints_delete" not in names
        assert "prints_delete" in data(await c.call_tool("find_tools", {}))["tools"]
        found = data(await c.call_tool("find_tools", {"words": "spools_places"}))["tools"]
        assert [t["name"] for t in found] == ["spools_places"] and "new" in found[0]["inputs"]
        data(await c.call_tool("use_tool", {"name": "spools_places", "inputs": {"new": "Shelf"}}))
        data(await c.call_tool("use_tool", {"name": "use_tool", "inputs": {}}), error=True)
        data(await c.call_tool("use_tool", {"name": "nothing"}), error=True)
        data(await c.call_tool("printers_list", {}))                     # its own name works too
    engine(go)
    head = {**HOME, "X-Engine-Secret": engine.app.secret}

    async def all_of(c):
        return {t.name for t in (await c.list_tools()).tools}
    assert talk(engine.base + "/mcp?tools=all", auth.new_agent("All")["key"], all_of, **head) == set(engine.app.agents.tools)


def test_messages_that_break_the_protocol_are_refused(engine):
    def post(msg, **h):
        r = urllib.request.Request(engine.base + "/mcp", json.dumps(msg).encode(), {
            **HOME, "X-Engine-Secret": engine.app.secret, "Authorization": "Bearer " + key, **{k.replace("_", "-"): v for k, v in h.items()}})
        try:
            with urllib.request.urlopen(r) as x:
                return x.status, json.loads(x.read())
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read())
    key = auth.new_agent()["key"]
    new = {"_meta": {agents.META + "protocolVersion": agents.NEW, agents.META + "clientCapabilities": {}}}
    ask = {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": new}
    ok, r = post(ask, MCP_Protocol_Version=agents.NEW, Mcp_Method="tools/list")
    assert ok == 200 and r["result"]["resultType"] == "complete" and r["result"]["ttlMs"]
    code, r = post(ask, MCP_Protocol_Version=agents.NEW, Mcp_Method="tools/call")
    assert code == 400 and r["error"]["code"] == -32020
    code, r = post({**ask, "method": "nope"}, MCP_Protocol_Version=agents.NEW, Mcp_Method="nope")
    assert code == 404 and r["error"]["code"] == -32601
    far = {"_meta": {**new["_meta"], agents.META + "protocolVersion": "2099-01-01"}}
    code, r = post({**ask, "params": far}, MCP_Protocol_Version="2099-01-01", Mcp_Method="tools/list")
    assert code == 400 and r["error"]["code"] == -32022 and agents.NEW in r["error"]["data"]["supported"]
    assert post([ask])[1]["error"]["code"] == -32600


def test_long_work_is_handed_over_and_picked_up_by_the_same_agent_only(engine, monkeypatch):
    monkeypatch.setattr(agents, "HOLD", 0.2)
    engine.app.agents.tools["slow"] = Tool("slow", "", lambda call: time.sleep(1) or {"done": True})

    async def go(c):
        r = data(await c.call_tool("slow", {}))
        wid = r["working"]
        while "working" in r:
            r = data(await c.call_tool("work_wait", {"id": wid}))
        assert r == {"done": True}
        return wid
    wid = engine(go)
    other = auth.new_agent("Other")["key"]

    async def peek(c):
        assert "no such work" in data(await c.call_tool("work_wait", {"id": wid}), error=True)
    engine(peek, key=other)


def test_mistakes_are_explained_to_the_agent(engine):
    engine.app.agents.tools["odd"] = Tool("odd", "", lambda call, n: 1 / 0, {"n": text()}, ("n",))

    async def go(c):
        assert "takes n" in data(await c.call_tool("odd", {"m": 1}), error=True)
        assert "needs n" in data(await c.call_tool("odd", {}), error=True)
        assert "ZeroDivisionError" in data(await c.call_tool("odd", {"n": "x"}), error=True)
        assert "not a path" in data(await c.call_tool("print_prepare", {"file": "/etc/passwd.stl", "printer": "a1", "material": "PLA"}), error=True)
        assert "file_send" in data(await c.call_tool("model_check", {"file": "none.stl"}), error=True)
        assert data(await c.call_tool("spools_save", {"material": "PETG", "color": "#ffffff"}))["added"] == [1]
        assert data(await c.call_tool("spools_get", {"spool": 1}))["material"] == "PETG"
    engine(go)


def test_file_addresses_work_once_and_only_for_their_file(engine):
    async def go(c):
        small = await c.call_tool("file_send", {"name": "../../a b.svg", "content_base64": base64.b64encode(b"<svg/>").decode()})
        assert data(small) == {"file": "a b.svg"}
        assert "one of" in data(await c.call_tool("file_send", {"name": "x.py"}), error=True)
        return data(await c.call_tool("file_send", {"name": "p.stl"}))["send_to"], data(await c.call_tool("file_get", {"file": "a b.svg"}))["link"]
    up, down = engine(go)

    def hit(url, body=None):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, body, {**HOME, "X-Engine-Secret": engine.app.secret}, method="PUT" if body else "GET")) as r:
                return r.status
        except urllib.error.HTTPError as e:
            return e.code
    assert hit(down) == 200 and hit(down, b"x") == 404 and hit(up) == 400
    assert hit(up, b"solid") == 200 and hit(up, b"again") == 404
    assert hit(engine.base + "/mcp/files/guess") == 400
    assert os.listdir(engine.app.uploads).count("p.stl") == 1


def test_settings_reach_agents(engine, monkeypatch):
    from studio3d.easy import settings
    monkeypatch.setattr(settings, "profiles_dir", lambda: None)

    async def go(c):
        assert "Bambu Studio" in data(await c.call_tool("settings_list", {"printer": "h3c", "material": "PETG"}), error=True)
        assert data(await c.call_tool("settings_saved", {})) == {"saved": []}
        tools = {t.name: t for t in (await c.list_tools()).tools}
        assert set(tools["printer_control"].input_schema["properties"]["action"]["enum"]) == set(printer.CONTROLS)
    engine(go)


# ---- what a person lets an agent do

def test_an_agent_starts_a_print_only_while_a_person_allows_it(engine, fake, tmp_path):
    os.rename(job(tmp_path), os.path.join(engine.app.out, "clip"))
    ask = {"job": "clip", "printer": "Small"}

    async def req(c, **more):
        return await c.call_tool("print_request", {**ask, **more})
    r = data(engine(lambda c: req(c, plate_is_ready=True)))
    assert "Waiting" in r["status"] and not fake.files                    # off at first
    auth.allow(engine.id, "credits", True)
    assert "Waiting" in data(engine(lambda c: req(c, plate_is_ready=True)))["status"]      # one switch is not the other
    auth.allow(engine.id, "prints", True)
    assert "plate_is_ready" in data(engine(req), error=True) and not fake.files
    r = data(engine(lambda c: req(c, plate_is_ready=True)))
    assert r["started"] == "clip" and len(fake.files) == 1
    assert auth.agents()[0]["did"]["what"] == "Started clip on Small"
    auth.allow(engine.id, "prints", False)
    assert "Waiting" in data(engine(lambda c: req(c, plate_is_ready=True)))["status"] and len(fake.files) == 1


def test_the_printers_own_switch_still_counts(engine, fake, tmp_path):
    os.rename(job(tmp_path), os.path.join(engine.app.out, "clip"))
    auth.allow(engine.id, "prints", True)
    cfg = printer.load_config()
    cfg["printers"]["Small"]["allow_start"] = False
    printer._write(cfg)
    r = engine(lambda c: c.call_tool("print_request", {"job": "clip", "printer": "Small", "plate_is_ready": True}))
    assert "off for this printer" in data(r, error=True) and not fake.files


def test_an_agent_spends_credits_only_while_a_person_allows_it(engine, monkeypatch):
    from http.server import ThreadingHTTPServer
    from studio3d.maker import keys
    from test_maker import MESHY_KEY, Fake, broken_figure
    meshy = ThreadingHTTPServer(("127.0.0.1", 0), Fake)
    meshy.meshy, meshy.polls, meshy.glb = [], 1, broken_figure()
    threading.Thread(target=meshy.serve_forever, daemon=True).start()
    monkeypatch.setenv("STUDIO3D_MESHY_URL", f"http://127.0.0.1:{meshy.server_address[1]}")
    getattr(engine.app, "again", bool)()                    # the Rust server reads the address when it starts
    keys.save("meshy", MESHY_KEY)
    cat = lambda c: c.call_tool("sculpt", {"project": "cat", "words": "a cat", "longest_mm": 40})
    auth.allow(engine.id, "prints", True)
    assert "say yes" in data(engine(cat), error=True) and not meshy.meshy
    auth.allow(engine.id, "credits", True)
    r = data(engine(cat))
    assert [body["prompt"] for _, body in meshy.meshy] == ["a cat"] and "credits" in r["spent"][0]
    assert auth.agents()[0]["did"]["what"].startswith("Spent")
    meshy.shutdown()


def test_the_one_old_key_still_works_and_gains_nothing(tmp_path):
    os.makedirs(os.path.dirname(auth._path()), exist_ok=True)
    with open(auth._path(), "w") as f:
        json.dump({"agent": {"hash": auth._hash("agent_old"), "made": 1}}, f)
    with pytest.raises(ValueError):
        auth.allow("wrong", "prints", True)
    a = auth.agent("Bearer agent_old")
    assert a and not auth.agents()[0]["prints"] and auth.agent("Bearer agent_ol") is None and auth.agent(None) is None


def test_stdio_serves_the_same_tools_to_a_real_client(tmp_path):
    env = {**os.environ, "PATH": os.path.dirname(sys.executable) + ":" + os.environ["PATH"], "STUDIO3D_APP_OUT": str(tmp_path / "out")}

    async def go():
        async with Client(stdio_client(StdioServerParameters(command=sys.executable, args=[os.path.join(ROOT, "mcp", "server.py")], env=env))) as c:
            assert "print_prepare" in {t.name for t in (await c.list_tools()).tools}
            here = data(await c.call_tool("build_model", {"project": "b", "name": "b", "script": "result = box(9, 9, 9)"}))["links"]["model.stl"]
            assert os.path.isfile(here)
            assert data(await c.call_tool("model_check", {"file": here}))
    asyncio.run(go())


def test_an_opened_model_comes_back_with_the_apps_name_for_it(engine):
    async def go(c):
        await c.call_tool("build_model", {"project": "peg", "name": "peg", "script": "result = box(9, 9, P['h'])",
                                          "sliders": [{"key": "h", "label": "Height", "value": 9, "min": 5, "max": 20}]})
        r = data(await c.call_tool("open_model", {"project": "peg"}))
        assert r["file"].startswith("peg") and "/" not in r["file"] and r["adjustable"] and "box(9" in r["script"]
    engine(go)


def test_calls_are_counted_and_old_days_forgotten(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path))
    aid = auth.new_agent("Desk")["id"]
    kept = pathlib.Path(auth._path())
    for _ in range(5):
        auth.saw(aid, "Codex", version="1.0", tool="overview")
    auth.saw(aid)
    stored = json.loads(kept.read_text())["agents"][0]
    assert sum(stored["days"].values()) == 1                      # written at once, then once a minute at most
    [a] = auth.agents()
    assert (a["today"], a["month"], a["last"]) == (5, 5, {"tool": "overview", "ok": True})
    auth._write_all()
    stored = json.loads(kept.read_text())
    assert sum(stored["agents"][0]["days"].values()) == 5 and auth.agents()[0]["month"] == 5
    stored["agents"][0]["days"] = {"2020-01-01": 9, auth._day(29): 2, auth._day(30): 4}
    kept.write_text(json.dumps(stored))
    assert auth.agents()[0]["month"] == 2
    auth.saw(aid, tool="overview")
    auth.remove_agent(aid)
    auth._write_all()                                             # one that is gone doesn't come back
    assert auth.agents() == []
