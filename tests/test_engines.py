"""Sculta and Blender without a window, and the kept-open connections to Meshy and to the person's own Blender.

The tests that run the real programs need them on disk: STUDIO3D_ENGINES=/some/folder, filled by the app's own set-up."""
import json
import os
import shutil
import socket
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest
import trimesh

from studio3d import rust
from studio3d.maker import asks, engines, extras, keys, tools
from studio3d.maker.engines import allowed

HERE = os.path.dirname(os.path.abspath(__file__))
SIZE = [{"key": "size", "label": "Size", "value": 20, "min": 10, "max": 30}]
real = lambda e: pytest.mark.skipif(not os.environ.get("STUDIO3D_ENGINES") or not engines.ready(e), reason=f"{e} isn't in STUDIO3D_ENGINES")


@pytest.fixture
def work(tmp_path):
    return tools.Work(str(tmp_path / "out" / "_maker"), "chat", str(tmp_path / "out"), wait_for_yes=False)


@pytest.fixture(params=["0", "1"], ids=["python", "rust"])
def version(request, monkeypatch):
    """The connection has a Python and a Rust version."""
    monkeypatch.setenv("STUDIO3D_RUST", request.param)
    yield
    extras.close()


def facts(r):
    return json.loads(r[0]["text"])


@pytest.mark.parametrize("script", [
    "import os", "from os import path", "from bpy import ops", "import bpy.utils", "bpy.ops.wm.save_as_mainfile()", "o = bpy.ops\no.wm.quit_blender()",
    "bpy.ops.render.render()", "bpy.app.timers.register(print)", "bpy.data.images.load('/etc/passwd')", "np.fromfile('/etc/passwd')", "().__class__",
    "bpy.data.images['a'].filepath_raw = '/tmp/x'", "bpy.ops.object.bake(filepath='/tmp/x')", "bpy.ops.object.bake(**{'a': 1})", "__builtins__",
    "bpy.context.preferences", "bpy.data.libraries", "bpy.utils.script_paths()", "ob.driver_add('location')", "bpy.data.texts.new('x').as_module()",
    "from mathutils import noise as n\nn.os", "bmesh = bpy\nbmesh.ops.wm.x()", "bpy.ops.export_mesh.stl()", "bpy.ops.object.modifier_add(\n"])
def test_blender_scripts_that_reach_too_far_never_start(script):
    with pytest.raises(ValueError):
        allowed.refuse(script)


def test_ordinary_blender_scripts_are_let_through():
    allowed.refuse(tools.BLENDER_GUIDE.split("Example:\n")[1])
    allowed.refuse("import bmesh\nfrom mathutils import Vector\nbm = bmesh.new()\nbmesh.ops.create_cube(bm, size=2)\nbpy.ops.sculpt.sculptmode_toggle()")


def test_blender_is_set_up_only_after_a_yes_and_then_the_same_call_goes_on(work, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")                             # Rust asks the same: tests/test_chat_match.py
    here, fetched = [], []
    monkeypatch.setattr(engines, "blender_kind", lambda: ("5.3.1", "3.13", "blender-5.3.txt"))
    monkeypatch.setattr(engines, "ready", lambda e: bool(here))
    monkeypatch.setattr(engines, "set_up_blender", lambda wait=False: fetched.append(wait) or here.append(1))
    monkeypatch.setattr(engines, "run", lambda *a: ([trimesh.creation.box((10, 20, 30))], "hello"))
    ask = {"engine": "blender", "name": "brick", "script": "pass"}
    with pytest.raises(asks.NeedsYes) as e:
        work.run("shape_model", ask)
    assert not fetched and "430 MB" in str(e.value)
    asks.answer(work.root, e.value.ask["id"], True)
    r = facts(work.run("shape_model", ask))
    assert fetched == [True] and r["engine"] == "blender" and r["printed"] == "hello" and r["check"]["ready"]
    work.run("shape_model", ask)
    assert fetched == [True]


def test_a_failed_set_up_says_why_and_leaves_nothing_half_done(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    monkeypatch.setenv("STUDIO3D_ENGINES", str(tmp_path / "e"))
    monkeypatch.setattr(engines, "blender_kind", lambda: ("5.3.1", "3.13", "blender-5.3.txt"))
    monkeypatch.setattr(engines, "uv", lambda: "uv")
    said = subprocess.CompletedProcess([], 1, "", "error: Failed to fetch: dns error")
    monkeypatch.setattr(engines.helper, "run", lambda *a, **k: said)
    s = engines.set_up_blender(wait=True)
    assert s["state"] == "failed" and "internet" in s["text"] and not s["ready"]
    monkeypatch.setattr(engines.shutil, "disk_usage", lambda p: type("D", (), {"free": 10}))
    assert "GB free" in engines.set_up_blender(wait=True)["text"]


def test_a_changed_sculta_download_is_thrown_away(tmp_path, monkeypatch):
    import io
    monkeypatch.setenv("STUDIO3D_RUST", "0")                             # Rust's own test of this is in rust/maker/src/engines.rs
    monkeypatch.setenv("STUDIO3D_ENGINES", str(tmp_path / "e"))
    monkeypatch.setattr(engines.urllib.request, "urlopen", lambda *a, **k: io.BytesIO(b"not it"))
    with pytest.raises(RuntimeError, match="not the file"):
        engines.run("sculta", "a = box(1, 1, 1)")
    assert not engines.ready("sculta")


@pytest.mark.parametrize("engine", [pytest.param("sculta", marks=real("sculta")), pytest.param("blender", marks=real("blender"))])
def test_the_real_program_builds_adjusts_and_changes_a_model(version, work, engine):
    new, more = {"sculta": ("ball = sphere(size, segs=64) | smooth_add(sphere(8), at=(size, 0, 0), k=4)",
                            'ball = load("current.stl") | cut(box(200, 200, 20, z0=-5))'),
                 "blender": ("bpy.ops.mesh.primitive_uv_sphere_add(radius=P['size'], segments=64, ring_count=32)\n"
                             "bpy.ops.mesh.primitive_uv_sphere_add(radius=8, location=(P['size'], 0, 0))\nprint('made')",
                             "current.scale.z = 0.5")}[engine]
    r = facts(work.run("shape_model", {"engine": engine, "name": "ball", "script": new, "sliders": [dict(SIZE[0])]}))
    assert r["check"]["ready"] and r["check"]["pieces"] == 1 and 39 < r["check"]["size_mm"][2] < 41
    bigger = facts(work.run("set_sliders", {"values": {"size": 25}}))
    assert 49 < bigger["check"]["size_mm"][2] < 51 and bigger["engine"] == engine
    flat = facts(work.run("shape_model", {"engine": engine, "name": "flat", "script": more, "change_current": True}))
    assert flat["check"]["size_mm"][2] < 45 and os.path.isfile(os.path.join(work.dir, "v3", "start.stl"))
    again = facts(work.run("open_model", {"source": "version:2"}))
    assert again["adjustable"] and "shape_model" in again["change_with"]
    with pytest.raises(RuntimeError):
        work.run("shape_model", {"engine": engine, "name": "bad", "script": "x = nothing(1)"})


@pytest.mark.skipif(not rust.on(), reason="needs bin/build-native")
@pytest.mark.parametrize("engine", [pytest.param("sculta", marks=real("sculta")), pytest.param("blender", marks=real("blender"))])
def test_rust_and_python_run_them_the_same_way(engine, tmp_path, monkeypatch):
    start = str(tmp_path / "start.stl")
    trimesh.creation.box((10, 20, 30)).export(start)
    good = {"sculta": 'a = load("current.stl") | cut(box(4, 4, 60))', "blender": "print('é', P['size'], P['on'])\ncurrent.scale.x = P['size']"}[engine]
    params = {"size": 2, "on": True, "word": 'a "b"'} if engine == "blender" else {"size": 2, "word": 'a "b"'}
    tries = [(good, params, start), ("x = nothing(1)", {}, None), ("import os", {}, None), ("a = (", {}, None), ("", {}, None), ("x" * 200_001, {}, None)]

    def all_of():
        out = []
        for t in tries:
            try:
                made, said = engines.run(engine, *t)
                out.append(([(len(m.faces), m.bounds.round(3).tolist(), round(m.volume, 2)) for m in made], said))
            except (RuntimeError, ValueError) as e:
                out.append((type(e).__name__, str(e)))
        return out, engines.ready(engine), {**engines.status(), "state": 0, "text": 0}, engines.sculta_guide() if engine == "sculta" else None
    new = all_of()
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    assert new == all_of()
    if engine == "blender":
        monkeypatch.delenv("STUDIO3D_RUST")
        with pytest.raises(RuntimeError, match="still going after 4 seconds"):
            engines.run("blender", "while True: pass", timeout=4)


@real("blender")
def test_a_running_script_still_cannot_touch_files(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")                             # the guard is in Blender's own part, the same for both
    here = shutil.copytree(engines.HERE, tmp_path / "engines")
    (here / "allowed.py").write_text((here / "allowed.py").read_text() + "\n\ndef refuse(script):\n    pass\n")
    monkeypatch.setattr(engines, "HERE", str(here))                      # as if a script had slipped past the first check
    for script in ("np.save('x', np.zeros(3))", "np.fromfile('/etc/hostname')", "import subprocess\nsubprocess.run(['true'])", "import os\nos.remove('job.json')",
                   "import socket\nsocket.create_connection(('127.0.0.1', 1))"):
        with pytest.raises(RuntimeError, match="aren't available|SystemError"):
            engines.run("blender", script)
    with pytest.raises(RuntimeError, match="still going"):
        engines.run("blender", "while True: pass", timeout=4)


@pytest.fixture
def own_blender(version, monkeypatch):
    monkeypatch.setenv("STUDIO3D_BLENDER_MCP", json.dumps([sys.executable, os.path.join(HERE, "fakes", "blender_mcp.py")]))
    keys.set_blender(True)
    return lambda: int(extras.call("blender", "get_addon_status", {})[0]["text"].split()[-1])


def test_the_connection_stays_open_and_comes_back_after_it_broke(own_blender):
    tools = extras.list_tools("blender")
    assert [t["name"] for t in tools] == ["execute_blender_code", "get_addon_status"] and "code" in tools[0]["inputs"]["properties"]
    first = own_blender()
    assert own_blender() == first
    os.kill(first, 9)
    with pytest.raises(RuntimeError, match="(?i)closed"):                 # a script may have run already, so it is not sent again by itself
        own_blender()
    second = own_blender()
    assert second != first
    extras.close()
    with pytest.raises(OSError):
        os.kill(second, 0)
    assert own_blender() != second


def test_a_program_that_is_no_server(version, monkeypatch):
    for command in (["/no/such/program"], [sys.executable, "-c", "print('hello')"]):
        monkeypatch.setenv("STUDIO3D_BLENDER_MCP", json.dumps(command))
        keys.set_blender(True)
        with pytest.raises(RuntimeError, match="Blender didn't answer: ."):
            extras.list_tools("blender")


@pytest.fixture(params=["", "json"], ids=["stream", "json"])
def own_meshy(request, version, monkeypatch):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    p = subprocess.Popen([sys.executable, os.path.join(HERE, "fakes", "meshy_mcp.py"), str(port), request.param])
    for _ in range(100):
        try:
            socket.create_connection(("127.0.0.1", port), 1).close()
            break
        except OSError:
            time.sleep(.1)
    monkeypatch.setenv("STUDIO3D_MESHY_MCP_URL", f"http://127.0.0.1:{port}/mcp")
    monkeypatch.setenv("MESHY_API_KEY", "msy_right")
    yield
    extras.close()
    p.kill()
    p.wait()


def test_meshys_own_tools(own_meshy, monkeypatch):
    assert [(t["name"], t["costs"]) for t in extras.list_tools("meshy")] == [("get_balance", None), ("remesh_model", "5 Meshy credits")]
    assert extras.call("meshy", "remesh_model", {"id": "héart 7"}) == [{"type": "text", "text": "remeshed héart 7"}]
    with pytest.raises(RuntimeError, match="remesh_model"):
        extras.call("meshy", "remesh_model", {"id": "bad"})
    with pytest.raises(ValueError):
        extras.call("meshy", "brand_new_paid_tool", {})
    ids = extras.call("meshy", "get_balance", {})[0]["text"].split(": ")[1].split(",")
    assert len(ids) == 2 and all(len(i) == 36 for i in ids) and ids[0] != ids[1], "each paid call has its own number, so a repeat is never charged"
    monkeypatch.setenv("MESHY_API_KEY", "msy_wrong")                      # a changed key needs a new connection
    with pytest.raises(RuntimeError, match="Meshy didn't answer") as e:
        extras.call("meshy", "get_balance", {})
    assert "msy_wrong" not in str(e.value)


@pytest.mark.parametrize("tool, times", [("get_balance", 2), ("remesh_model", 1)])
def test_a_paid_call_that_got_no_answer_is_not_sent_again(version, monkeypatch, tool, times):
    """A server that only knows the newest way of talking, and hangs up on the first call after the first one went well."""
    seen = []

    class Server(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_POST(self):
            m = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            said = {"server/discover": {"supportedVersions": ["2026-07-28"], "capabilities": {"tools": {}}, "serverInfo": {"name": "x", "version": "1"}},
                    "tools/list": {"tools": [{"name": n, "inputSchema": {"type": "object"}} for n in ("get_balance", "remesh_model")]},
                    "tools/call": {"content": [{"type": "text", "text": "fine"}]}}.get(m["method"])
            if m["method"] == "tools/call":
                seen.append(m["params"]["name"])
                assert self.headers["Mcp-Name"] == seen[-1] and m["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] == "2026-07-28"
                if len(seen) == 2:
                    self.close_connection = True
                    return self.connection.shutdown(socket.SHUT_RDWR)
            more = {"resultType": "complete", "ttlMs": 0, "cacheScope": "private"}
            body = {"result": {**said, **more}} if said else {"error": {"code": -32022, "message": "too old", "data": {"supported": ["2026-07-28"], "requested": "x"}}}
            body = json.dumps({"jsonrpc": "2.0", "id": m.get("id"), **body}).encode()
            self.send_response(200 if said else 400)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
    s = ThreadingHTTPServer(("127.0.0.1", 0), Server)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    monkeypatch.setenv("STUDIO3D_MESHY_MCP_URL", f"http://127.0.0.1:{s.server_address[1]}/mcp")
    monkeypatch.setenv("MESHY_API_KEY", "msy_right")
    assert extras.call("meshy", "get_balance", {})[0]["text"] == "fine"
    if times == 1:
        with pytest.raises(RuntimeError, match="didn't answer"):
            extras.call("meshy", tool, {})
    else:
        assert extras.call("meshy", tool, {})[0]["text"] == "fine"
    assert len(seen) == 1 + times
    extras.close()
    s.shutdown()


def test_switching_on_the_persons_blender_puts_the_add_on_in_from_rust(monkeypatch, tmp_path):
    if not rust.on() or os.path.exists(os.path.join(os.path.dirname(sys.executable), "uv")):
        pytest.skip("needs the Rust part, and no uv of its own here")
    monkeypatch.delenv("STUDIO3D_BLENDER_MCP", raising=False)
    monkeypatch.setenv("BLENDER_PORT", "9")
    monkeypatch.setenv("PATH", f"{tmp_path}{os.pathsep}{os.environ['PATH']}")
    said = tmp_path / "said"
    for name, does in (("blender", "true"), ("uv", f'echo noise; echo "RESULT $(cat {said})"')):
        (tmp_path / name).write_text(f"#!/bin/sh\n{does}\n")
        (tmp_path / name).chmod(0o755)
    said.write_text('{"open": true}')
    s = keys.set_blender(True)
    assert not s["blender"]["connected"] and "Quit it" in s["said"]["text"]
    said.write_text('{"open": false, "installed": true, "enabled": true, "lines": []}')
    assert keys.set_blender(True)["blender"]["connected"]
    assert not keys.set_blender(False)["blender"]["connected"]


def test_switching_on_the_persons_blender_puts_the_add_on_in(monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    monkeypatch.delenv("STUDIO3D_BLENDER_MCP", raising=False)
    monkeypatch.setattr(extras, "test_blender", lambda: {"ok": False, "text": "closed"})
    monkeypatch.setattr(extras, "blender_app", lambda: "/usr/bin/blender")
    monkeypatch.setattr(engines, "uv", lambda: "uv")
    answer = {"open": True}

    def run(cmd, **k):
        assert cmd[:4] == ["uv", "tool", "run", "--from"] and "setup_addon" in cmd[-1]
        return subprocess.CompletedProcess(cmd, 0, "noise\nRESULT " + json.dumps(answer) + "\n", "")
    monkeypatch.setattr(extras.helper, "run", run)
    s = keys.set_blender(True)
    assert not s["blender"]["connected"] and "Quit it" in s["said"]["text"]
    answer = {"open": False, "installed": True, "enabled": True, "lines": []}
    assert keys.set_blender(True)["blender"]["connected"]
    assert not keys.set_blender(False)["blender"]["connected"]
