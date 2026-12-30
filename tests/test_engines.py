"""Sculta and Blender without a window, and the kept-open connections to Meshy and to the person's own Blender.

The tests that run the real programs need them on disk: STUDIO3D_ENGINES=/some/folder, filled by the app's own set-up."""
import json
import os
import subprocess
import sys

import pytest
import trimesh

from studio3d.maker import asks, engines, extras, keys, tools

HERE = os.path.dirname(os.path.abspath(__file__))
SIZE = [{"key": "size", "label": "Size", "value": 20, "min": 10, "max": 30}]
real = lambda e: pytest.mark.skipif(not os.environ.get("STUDIO3D_ENGINES") or not engines.ready(e), reason=f"{e} isn't in STUDIO3D_ENGINES")


@pytest.fixture
def work(tmp_path):
    return tools.Work(str(tmp_path / "out" / "_maker"), "chat", str(tmp_path / "out"), wait_for_yes=False)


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
        engines.refuse(script)


def test_ordinary_blender_scripts_are_let_through():
    engines.refuse(tools.BLENDER_GUIDE.split("Example:\n")[1])
    engines.refuse("import bmesh\nfrom mathutils import Vector\nbm = bmesh.new()\nbmesh.ops.create_cube(bm, size=2)\nbpy.ops.sculpt.sculptmode_toggle()")


def test_blender_is_set_up_only_after_a_yes_and_then_the_same_call_goes_on(work, monkeypatch):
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
    monkeypatch.setenv("STUDIO3D_ENGINES", str(tmp_path / "e"))
    monkeypatch.setattr(engines, "blender_kind", lambda: ("5.3.1", "3.13", "blender-5.3.txt"))
    monkeypatch.setattr(engines, "uv", lambda: "uv")
    said = subprocess.CompletedProcess([], 1, "", "error: Failed to fetch: dns error")
    monkeypatch.setattr(engines.subprocess, "run", lambda *a, **k: said)
    s = engines.set_up_blender(wait=True)
    assert s["state"] == "failed" and "internet" in s["text"] and not s["ready"]
    monkeypatch.setattr(engines.shutil, "disk_usage", lambda p: type("D", (), {"free": 10}))
    assert "GB free" in engines.set_up_blender(wait=True)["text"]


def test_a_changed_sculta_download_is_thrown_away(tmp_path, monkeypatch):
    import io
    monkeypatch.setenv("STUDIO3D_ENGINES", str(tmp_path / "e"))
    monkeypatch.setattr(engines.urllib.request, "urlopen", lambda *a, **k: io.BytesIO(b"not it"))
    with pytest.raises(RuntimeError, match="not the file"):
        engines.run("sculta", "a = box(1, 1, 1)")
    assert not engines.ready("sculta")


@pytest.mark.parametrize("engine", [pytest.param("sculta", marks=real("sculta")), pytest.param("blender", marks=real("blender"))])
def test_the_real_program_builds_adjusts_and_changes_a_model(work, engine):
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


@real("blender")
def test_a_running_script_still_cannot_touch_files(tmp_path, monkeypatch):
    monkeypatch.setattr(engines, "refuse", lambda s: None)               # as if a script had slipped past the first check
    for script in ("np.save('x', np.zeros(3))", "np.fromfile('/etc/hostname')", "import subprocess\nsubprocess.run(['true'])", "import os\nos.remove('job.json')",
                   "import socket\nsocket.create_connection(('127.0.0.1', 1))"):
        with pytest.raises(RuntimeError, match="aren't available|SystemError"):
            engines.run("blender", script)
    with pytest.raises(RuntimeError, match="still going"):
        engines.run("blender", "while True: pass", timeout=4)


@pytest.fixture
def own_blender(monkeypatch):
    monkeypatch.setenv("STUDIO3D_BLENDER_MCP", json.dumps([sys.executable, os.path.join(HERE, "fakes", "blender_mcp.py")]))
    keys.set_blender(True)
    yield extras._links["blender"]
    extras.close()


def test_the_connection_stays_open_and_comes_back_after_it_broke(own_blender):
    assert [t["name"] for t in extras.list_tools("blender")] == ["execute_blender_code", "get_addon_status"]
    first = own_blender.client
    extras.call("blender", "get_addon_status", {})
    assert first and own_blender.client is first
    extras.close()
    assert own_blender.client is None
    extras.call("blender", "get_addon_status", {})
    assert own_blender.client and own_blender.client is not first


def test_paid_meshy_calls_carry_an_id_so_a_repeat_is_never_charged(monkeypatch):
    seen = []

    class On:
        tools = [type("T", (), {"name": "text_to_3d_preview", "input_schema": {"properties": {"prompt": {}, "request_id": {}}}})]

        class client:
            @staticmethod
            async def call_tool(name, args):
                seen.append(args)
                return type("R", (), {"content": [], "is_error": False})

    def run(service, fn, again):
        import asyncio
        assert again is False
        asyncio.run(fn(On))
        return asyncio.run(fn(On))
    monkeypatch.setattr(extras, "_run", run)
    extras.call("meshy", "text_to_3d_preview", {"prompt": "cat"})
    assert seen[0]["request_id"] == seen[1]["request_id"] and len(seen[0]["request_id"]) == 36


def test_switching_on_the_persons_blender_puts_the_add_on_in(monkeypatch):
    monkeypatch.delenv("STUDIO3D_BLENDER_MCP", raising=False)
    monkeypatch.setattr(extras, "test_blender", lambda: {"ok": False, "text": "closed"})
    monkeypatch.setattr(extras, "blender_app", lambda: "/usr/bin/blender")
    monkeypatch.setattr(engines, "uv", lambda: "uv")
    answer = {"open": True}

    def run(cmd, **k):
        assert cmd[:4] == ["uv", "tool", "run", "--from"] and "setup_addon" in cmd[-1]
        return subprocess.CompletedProcess(cmd, 0, "noise\nRESULT " + json.dumps(answer) + "\n", "")
    monkeypatch.setattr(extras.subprocess, "run", run)
    s = keys.set_blender(True)
    assert not s["blender"]["connected"] and "Quit it" in s["said"]["text"]
    answer = {"open": False, "installed": True, "enabled": True, "lines": []}
    assert keys.set_blender(True)["blender"]["connected"]
    assert not keys.set_blender(False)["blender"]["connected"]
