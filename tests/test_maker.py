"""Chat and photo modelling, against stand-ins for Claude, Meshy and Blender that speak the real protocols."""
import base64
import io
import json
import os
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np
import pytest
import trimesh
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "harness"))
from studio3d.app import auth  # noqa: E402
from studio3d.app.server import App  # noqa: E402
from studio3d.app.features import maker  # noqa: E402
from studio3d.maker import asks, extras, keys, shape, tools  # noqa: E402

CLAUDE_KEY, MESHY_KEY = "sk-ant-test-1", "msy_test_1"
HOOK = """
def build():
    w = P['width']
    return (box(w, 4, 60, center=False) + box(w, 30, 5, center=False)).on_bed()
"""
SLIDER = {"key": "width", "label": "Hook width", "value": 20, "min": 10, "max": 40, "unit": "mm"}


def tool(tid, use, /, **inp):
    return {"type": "tool_use", "id": tid, "name": use, "input": inp}


def text(t):
    return {"type": "text", "text": t}


class Fake(BaseHTTPRequestHandler):
    """Claude's streaming API and Meshy's v2 API on one port."""

    def log_message(self, *a):
        pass

    def _body(self):
        return json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"{}")

    def _json(self, o, code=200):
        b = o if isinstance(o, bytes) else json.dumps(o).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def do_GET(self):
        f = self.server
        if self.path == "/openapi/v2/balance":
            return self._json({"balance": 100})
        if self.path == "/openapi/v2/tasks/task-1":
            assert self.headers["Authorization"] == f"Bearer {MESHY_KEY}"
            f.polls += 1
            done = f.polls > 1
            return self._json({"id": "task-1", "status": "SUCCEEDED" if done else "IN_PROGRESS", "progress": 50,
                               "output": {"model_urls": {"glb": f"http://127.0.0.1:{f.server_address[1]}/m.glb"}} if done else None})
        if self.path == "/m.glb":
            assert not self.headers.get("Authorization")
            return self._json(f.glb)
        self._json({}, 404)

    def do_POST(self):
        f, body = self.server, self._body()
        if self.path.startswith("/openapi/"):
            f.meshy.append((self.path, body))
            return self._json({"id": "task-1", "status": "PENDING", "output": None}, 202)
        f.seen.append(body)
        if CLAUDE_KEY not in (self.headers.get("x-api-key"), (self.headers.get("Authorization") or "").removeprefix("Bearer ")):
            return self._json({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}, 401)
        blocks = f.script.pop(0)
        stop = "tool_use" if any(b["type"] == "tool_use" for b in blocks) else "end_turn"
        ev = [("message_start", {"message": {"id": "msg_1", "type": "message", "role": "assistant", "model": body["model"],
                                             "content": [], "stop_reason": None, "stop_sequence": None,
                                             "usage": {"input_tokens": 1000, "output_tokens": 1}}})]
        think = {"type": "thinking", "thinking": "", "signature": ""}
        for i, b in enumerate([think] + blocks):
            start = dict(b)
            if b["type"] == "tool_use":
                start["input"], d = {}, {"type": "input_json_delta", "partial_json": json.dumps(b["input"])}
            elif b["type"] == "text":
                start["text"], d = "", {"type": "text_delta", "text": b["text"]}
            else:
                d = {"type": "signature_delta", "signature": "sig-abc"}
            ev += [("content_block_start", {"index": i, "content_block": start}),
                   ("content_block_delta", {"index": i, "delta": d}), ("content_block_stop", {"index": i})]
        ev += [("message_delta", {"delta": {"stop_reason": stop, "stop_sequence": None}, "usage": {"output_tokens": 500}}),
               ("message_stop", {})]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for n, d in ev:
            self.wfile.write(f"event: {n}\ndata: {json.dumps({'type': n, **d})}\n\n".encode())


def broken_figure() -> bytes:
    """What AI makers really send: Y-up, about 1 unit tall, overlapping shells, a hole."""
    body = trimesh.creation.capsule(0.5, 0.2)
    head = trimesh.creation.icosphere(3, 0.2)
    head.apply_translation([0, 0, 0.55])
    head.update_faces(np.arange(len(head.faces)) > 5)
    m = trimesh.util.concatenate([body, head])
    m.apply_transform(trimesh.transformations.rotation_matrix(-np.pi / 2, [1, 0, 0]))
    return m.export(file_type="glb")


@pytest.fixture
def world(tmp_path, monkeypatch):
    fake = ThreadingHTTPServer(("127.0.0.1", 0), Fake)
    fake.seen, fake.meshy, fake.script, fake.polls, fake.glb = [], [], [], 0, broken_figure()
    url = f"http://127.0.0.1:{fake.server_address[1]}"
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "cfg"))
    monkeypatch.setattr(sys, "platform", "linux")
    for k in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "MESHY_API_KEY", "STUDIO3D_BAMBU", "STUDIO3D_BLENDER_MCP"):
        monkeypatch.delenv(k, raising=False)
    monkeypatch.setenv("ANTHROPIC_CONFIG_DIR", str(tmp_path / "none"))
    monkeypatch.setenv("ANTHROPIC_BASE_URL", url)
    monkeypatch.setenv("STUDIO3D_MESHY_URL", url)
    monkeypatch.setattr("studio3d.maker.meshy.wait.__defaults__", (lambda p: None, lambda: False, 60, 0.05))
    studio = App(0, str(tmp_path / "out"))
    for s in (fake, studio):
        threading.Thread(target=s.serve_forever, daemon=True).start()
    yield type("World", (), {"fake": fake, "studio": studio, "tmp": tmp_path, "cookie": auth.sign_in(auth.new_code(), "test")})
    fake.shutdown()
    studio.shutdown()


def call(w, path, data=None, token=True, raw=None, headers=None):
    port = w.studio.server_address[1]
    body = raw if raw is not None else None if data is None else json.dumps(data).encode()
    h = {**({"X-App": "1", "Cookie": f"{auth.COOKIE}={w.cookie}"} if token else {"X-App": "1"}), **(headers or {})}
    try:
        with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}{path}", body, h), timeout=60) as r:
            b = r.read()
            return r.status, json.loads(b) if "json" in r.headers["Content-Type"] else b
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read())


def follow(w, chat, until="done", after=0, yes=None):
    """Read events the way the page does, answering questions with `yes`."""
    got, end = [], time.time() + 90
    while time.time() < end:
        _, r = call(w, f"/api/maker/chat?chat={chat}&after={after + len(got)}&wait=5")
        for e in r["events"]:
            got.append(e)
            if e["type"] == "ask" and yes is not None:
                assert call(w, "/api/maker/answer", {"ask": e["ask"], "yes": yes})[0] == 200
            if e["type"] == until:
                return got
            assert e["type"] != "done", got
    raise AssertionError(f"no {until}: {got}")


def kinds(events, t):
    return [e for e in events if e["type"] == t]


def photo(size=(3000, 2000)) -> bytes:
    b = io.BytesIO()
    im = Image.new("RGB", size, "orange")
    ex = im.getexif()
    ex[274] = 6                                     # taken with the phone held upright
    ex.get_ifd(0x8825)[1] = "N"                     # a location
    im.save(b, "JPEG", exif=ex)
    return b.getvalue()


# ---- the chat

def test_words_to_model_to_print_job(world):
    keys.save("claude", CLAUDE_KEY)
    world.fake.script = [
        [text("I'll make a hook."), tool("t1", "build_model", name="Desk hook", script=HOOK, sliders=[SLIDER])],
        [tool("t2", "get_ready_to_print", printer="h3c", material="PETG", goal="strong")],
        [text("Your hook is ready.")]]
    _, r = call(world, "/api/maker/chat", {"text": "a hook for my desk", "printer": "H3C"})
    ev = follow(world, r["chat"])
    assert not kinds(ev, "error"), ev
    m = kinds(ev, "model")[0]
    assert m["ready"] and m["size_mm"] == [20, 30, 60] and m["params"][0]["name"] == "width"
    assert os.path.isfile(world.studio.upload_path(m["upload"]))
    job = kinds(ev, "job")[0]
    assert job["plan"]["printer"] == "H3C" and call(world, f"/files/{job['job']}/print.stl")[0] == 200
    assert kinds(ev, "done")[0]["claude_usd"] > 0
    assert call(world, m["preview"])[1][:4] == b"\x89PNG"
    assert trimesh.load(io.BytesIO(call(world, m["stl"])[1]), file_type="stl").is_volume

    first, second = world.fake.seen[0], world.fake.seen[1]
    assert first["model"] == "claude-opus-5-6" and first["fallbacks"] == "default" and "tool_choice" not in first
    assert second["messages"][:1] == first["messages"]                       # nothing already sent was edited
    assert second["messages"][1]["content"][0] == {"type": "thinking", "thinking": "", "signature": "sig-abc"}
    result = second["messages"][2]["content"][0]
    assert result["tool_use_id"] == "t1" and [b["type"] for b in result["content"]] == ["text", "image"]


def test_sliders_need_no_claude_and_claude_hears_about_them(world):
    keys.save("claude", CLAUDE_KEY)
    world.fake.script = [[tool("t1", "build_model", name="Hook", script=HOOK, sliders=[SLIDER])], [text("Done.")], [text("Hi.")]]
    chat = call(world, "/api/maker/chat", {"text": "hook"})[1]["chat"]
    n = len(follow(world, chat))
    calls = len(world.fake.seen)
    code, r = call(world, "/api/maker/adjust", {"chat": chat, "params": {"width": 32}})
    assert code == 200 and r["version"] == 2 and r["size_mm"][0] == 32 and len(world.fake.seen) == calls
    assert call(world, "/api/maker/adjust", {"chat": chat, "params": {"width": 99}})[0] == 400
    call(world, "/api/maker/chat", {"chat": chat, "text": "thanks"})
    follow(world, chat, after=n + 1)
    assert "width=32" in world.fake.seen[-1]["messages"][-1]["content"][-1]["text"]


def test_bad_script_goes_back_to_claude_and_a_restart_keeps_the_chat(world):
    keys.save("claude", CLAUDE_KEY)
    world.fake.script = [[tool("t1", "build_model", name="x", script="def build():\n    return nope")],
                         [tool("t2", "build_model", name="x")], [text("Sorry.")]]
    chat = call(world, "/api/maker/chat", {"text": "x"})[1]["chat"]
    follow(world, chat)
    a, b = (m["content"][0] for m in world.fake.seen[-1]["messages"][2::2])
    assert a["is_error"] and "nope" in a["content"] and b["is_error"] and "script" in b["content"]
    again = App(0, world.studio.out)
    assert maker.room(again).get(chat).history == maker.room(world.studio).get(chat).history
    assert maker.room(again).list()[0]["title"] == "x"
    again.server_close()


def test_without_a_key_it_says_what_to_do(world):
    chat = call(world, "/api/maker/chat", {"text": "hi"})[1]["chat"]
    assert "settings" in kinds(follow(world, chat), "error")[0]["text"]
    keys.save("claude", "sk-ant-wrong")
    chat = call(world, "/api/maker/chat", {"text": "hi"})[1]["chat"]
    assert "didn't accept the key" in kinds(follow(world, chat), "error")[0]["text"]


# ---- photos and Meshy

def test_photo_reaches_claude_small_upright_and_without_location(world):
    keys.save("claude", CLAUDE_KEY)
    _, a = call(world, "/api/maker/attach", raw=photo(), headers={"X-File-Name": "IMG%201.JPG"})
    world.fake.script = [[text("An orange square.")]]
    follow(world, call(world, "/api/maker/chat", {"attachments": [a["attachment"]]})[1]["chat"])
    img = next(b for b in world.fake.seen[0]["messages"][0]["content"] if b["type"] == "image")
    im = Image.open(io.BytesIO(base64.b64decode(img["source"]["data"])))
    assert im.size[1] > im.size[0] and max(im.size) <= 1568 and not im.getexif()
    assert call(world, "/api/maker/attach", raw=b"nope", headers={"X-File-Name": "a.jpg"})[0] == 400
    assert call(world, "/api/maker/attach", raw=b"nope", headers={"X-File-Name": "a.sh"})[0] == 400


@pytest.mark.parametrize("yes", [True, False])
def test_meshy_spends_only_after_a_yes(world, yes):
    keys.save("claude", CLAUDE_KEY)
    keys.save("meshy", MESHY_KEY)
    aid = call(world, "/api/maker/attach", raw=photo(), headers={"X-File-Name": "dog.jpg"})[1]["attachment"]
    world.fake.script = [[tool("t1", "sculpt", attachment=aid, longest_mm=80)], [text("ok")]]
    chat = call(world, "/api/maker/chat", {"text": "my dog", "attachments": [aid]})[1]["chat"]
    ev = follow(world, chat, until="ask")
    assert "20 Meshy credits of the 100" in ev[-1]["cost"] and "photo is sent to Meshy" in ev[-1]["text"]
    time.sleep(0.5)
    assert world.fake.meshy == []
    assert call(world, "/api/maker/answer", {"ask": ev[-1]["ask"], "yes": True}, token=False)[0] == 401
    call(world, "/api/maker/answer", {"ask": ev[-1]["ask"], "yes": yes})
    ev = follow(world, chat)
    if not yes:
        assert world.fake.meshy == [] and "said no" in world.fake.seen[-1]["messages"][-1]["content"][0]["content"]
        return
    (path, body), = world.fake.meshy
    assert path.endswith("/v2/image-to-3d") and body["should_texture"] is False and body["image_url"].startswith("data:image/jpeg;base64,")
    c = kinds(ev, "model")[0]
    assert c["ready"] and max(c["size_mm"]) == pytest.approx(80, abs=3)
    assert c["size_mm"][2] == max(c["size_mm"])       # standing up, not lying down


def test_a_yes_covers_one_attempt_at_exactly_that(tmp_path):
    root = str(tmp_path)
    with pytest.raises(asks.NeedsYes) as e:
        asks.raise_or_use(root, "c", "Spend?", "a")
    asks.answer(root, e.value.ask["id"], True)
    with pytest.raises(asks.NeedsYes):
        asks.raise_or_use(root, "c", "Spend?", "b")
    asks.raise_or_use(root, "c", "Spend?", "a")
    with pytest.raises(asks.NeedsYes):
        asks.raise_or_use(root, "c", "Spend?", "a")
    with pytest.raises(ValueError):
        asks.answer(root, e.value.ask["id"], True)


def test_stop_withdraws_the_question(world):
    keys.save("claude", CLAUDE_KEY)
    keys.save("meshy", MESHY_KEY)
    world.fake.script = [[tool("t1", "sculpt", words="a cat", longest_mm=80)]]
    chat = call(world, "/api/maker/chat", {"text": "cat"})[1]["chat"]
    follow(world, chat, until="ask")
    call(world, "/api/maker/stop", {"chat": chat})
    assert kinds(follow(world, chat), "done")[0]["stopped"] and world.fake.meshy == []
    assert call(world, "/api/maker/asks")[1]["asks"] == []
    assert maker.room(world.studio).get(chat).history[-1]["content"][0]["tool_use_id"] == "t1"


# ---- extras

def test_works_with_nothing_connected(world):
    w = tools.Work(maker.room(world.studio).root, "solo", world.studio.out, wait_for_yes=False)
    assert w.run("build_model", {"name": "box", "script": "result = box(20, 20, 20).on_bed()"})[1]["type"] == "image"
    for name, args in (("sculpt", {"words": "cat", "longest_mm": 50}), ("extra_tools", {"service": "blender"}),
                       ("extra_tools", {"service": "meshy"})):
        with pytest.raises(RuntimeError, match="isn't connected"):
            w.run(name, args)


def test_blender_asks_once_exports_and_hides_paid_tools(world, monkeypatch):
    monkeypatch.setenv("STUDIO3D_BLENDER_MCP", json.dumps([sys.executable, os.path.join(HERE, "fakes", "blender_mcp.py")]))
    monkeypatch.setenv("MESHY_API_KEY", MESHY_KEY)
    keys.set_blender(True)
    w = tools.Work(maker.room(world.studio).root, "blend", world.studio.out, wait_for_yes=False)
    names = [t["name"] for t in json.loads(w.run("extra_tools", {"service": "blender"})[0]["text"])["tools"]]
    assert names == ["execute_blender_code"]
    with pytest.raises(ValueError):
        w.run("use_extra", {"service": "blender", "tool": "generate_3d", "inputs": {"prompt": "x"}})
    run = {"service": "blender", "tool": "execute_blender_code",
           "inputs": {"code": f"export {os.path.join(w.dir, 'blender', 'part.stl')}"}}
    with pytest.raises(asks.NeedsYes) as e:
        w.run("use_extra", run)
    asks.answer(w.root, e.value.ask["id"], True)
    w.run("use_extra", run)
    w.run("use_extra", run)
    r = json.loads(w.run("use_file", {"file": "part.stl"})[0]["text"])
    assert sorted(r["check"]["size_mm"]) == [5, 10, 20]
    with pytest.raises(ValueError):
        w.run("use_file", {"file": "../../../etc/passwd"})


def test_paid_meshy_mcp_tools_ask_first(world, monkeypatch):
    keys.save("meshy", MESHY_KEY)
    done = []
    monkeypatch.setattr(extras, "call", lambda *a: done.append(a) or [text("ok")])
    w = tools.Work(maker.room(world.studio).root, "mm", world.studio.out, wait_for_yes=False)
    w.run("use_extra", {"service": "meshy", "tool": "get_balance", "inputs": {}})
    with pytest.raises(asks.NeedsYes) as e:
        w.run("use_extra", {"service": "meshy", "tool": "remesh_model", "inputs": {"id": "1"}})
    assert e.value.ask["cost"] == "5 Meshy credits" and len(done) == 1
    with pytest.raises(ValueError):
        w.run("use_extra", {"service": "meshy", "tool": "brand_new_paid_tool", "inputs": {}})


# ---- the print check comes before slicing

def test_model_that_fails_the_check_is_not_prepared_without_a_yes(world):
    w = tools.Work(maker.room(world.studio).root, "bad", world.studio.out, wait_for_yes=False)
    w.run("build_model", {"name": "two bits", "script": "result = union(box(10,10,10), box(10,10,10).translate(40,0,0)).on_bed()"})
    ready = {"printer": "a1", "material": "PLA", "goal": "everyday"}
    assert w.card(w.info())["upload"] is None
    with pytest.raises(asks.NeedsYes, match="disconnected"):
        w.run("get_ready_to_print", ready)
    w.run("build_model", {"name": "huge", "script": "result = box(300,20,20).on_bed()"})
    with pytest.raises(ValueError, match="fit"):
        w.run("get_ready_to_print", ready)
    assert w.run("get_ready_to_print", {**ready, "printer": "h3c"})


def test_attached_model_keeps_its_way_up_and_size(world):
    m = trimesh.creation.box((10, 20, 30))
    root = maker.room(world.studio).root
    aid = tools.attach(root, "from 3d builds.stl", m.export(file_type="stl"))["attachment"]
    w = tools.Work(root, "own", world.studio.out, wait_for_yes=False)
    r = json.loads(w.run("use_file", {"file": aid})[0]["text"])
    assert r["check"]["size_mm"] == [10, 20, 30] and r["check"]["ready"] and not r["notes"]
    r = json.loads(w.run("build_model", {"name": "holed", "script":
                         f"result = load_mesh({r['file']!r}) - cylinder(h=99, d=4)"})[0]["text"])
    assert r["check"]["ready"]


def test_rebuild_keeps_the_shape_when_the_skin_is_full_of_holes():
    s = trimesh.creation.icosphere(4, 30)
    s.update_faces(np.random.default_rng(0).random(len(s.faces)) > .12)
    r = shape.rebuild(s)
    assert r.is_volume and np.allclose(r.extents, 60, atol=4) and r.volume > 0.85 * 4 / 3 * np.pi * 27000


# ---- keys and the web edge

def test_keys_are_private_and_never_shown(world):
    assert call(world, "/api/maker/keys", {"service": "meshy", "key": "hello"})[0] == 400
    code, r = call(world, "/api/maker/keys", {"service": "meshy", "key": MESHY_KEY})
    assert code == 200 and r["meshy"]["connected"] and MESHY_KEY not in json.dumps(r)
    p = os.path.join(world.tmp, "cfg", "studio3d", "maker.json")
    assert os.stat(p).st_mode & 0o777 == 0o600
    assert not call(world, "/api/maker/keys", {"service": "meshy", "key": ""})[1]["meshy"]["connected"]


def test_scripts_cannot_see_keys(monkeypatch):
    from studio3d.sandbox import run_script_text
    monkeypatch.setenv("ANTHROPIC_API_KEY", CLAUDE_KEY)
    seen = {}
    import subprocess
    real = subprocess.run
    monkeypatch.setattr(subprocess, "run", lambda *a, **k: seen.update(k["env"]) or real(*a, **k))
    run_script_text("result = box(5,5,5)")
    assert "ANTHROPIC_API_KEY" not in seen and "PATH" in seen


@pytest.mark.parametrize("bad", ["numpy.arange(3).tofile('/tmp/x')", "getattr(numpy, 'to' + 'file')", "dsl.os.getcwd()",
                                 "().__class__", "numpy.lib", "box(1,1,1).mesh.export('/tmp/x')"])
def test_scripts_cannot_write_files_to_approve_their_own_spending(bad):
    from studio3d.sandbox import execute_in_process
    with pytest.raises(Exception, match="blocked"):
        execute_in_process(f"import numpy\n{bad}\nresult = box(1,1,1)")


@pytest.mark.parametrize("q", ["chat=../x&name=v1/model.stl", "chat=none&name=v1/model.stl", "attachment=../../x"])
def test_file_paths_are_confined(world, q):
    assert call(world, f"/api/maker/file?{q}")[0] == 400


def test_mcp_server_runs_maker_tools_and_returns_pictures(world):
    import subprocess
    env = {**os.environ, "PATH": os.path.dirname(sys.executable) + ":" + os.environ["PATH"], "STUDIO3D_APP_OUT": world.studio.out}
    ask = [{"jsonrpc": "2.0", "id": i, "method": "tools/call", "params": p} for i, p in enumerate([
        {"name": "maker_tools", "arguments": {}},
        {"name": "maker_use", "arguments": {"project": "cup", "tool": "build_model", "inputs": {"name": "cup", "script": "result = tube(30, 40, 34)"}}},
        {"name": "maker_use", "arguments": {"project": "cup", "tool": "sculpt", "inputs": {"words": "cat", "longest_mm": 50}}}])]
    keys.save("meshy", MESHY_KEY)
    p = subprocess.run([sys.executable, os.path.join(HERE, "..", "mcp", "server.py")], text=True, capture_output=True, env=env,
                       input="\n".join(map(json.dumps, ask)) + "\n", timeout=120)
    a, b, c = (json.loads(x) for x in p.stdout.splitlines())
    assert "build_model" in a["result"]["content"][0]["text"]
    assert [x["type"] for x in b["result"]["content"]] == ["text", "image"], b
    assert "say yes" in c["error"]["message"] and world.fake.meshy == []
    assert len(call(world, "/api/maker/asks")[1]["asks"]) == 1       # and the app's page can show it
