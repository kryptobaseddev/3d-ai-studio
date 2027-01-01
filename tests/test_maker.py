"""Chat and photo modeling, against stand-ins for Meshy and Blender that speak the real protocols."""
import io
import zipfile
import json
import os
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np
import pytest
import trimesh
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "harness"))
from conftest import HOME
from studio3d.app.server import App  # noqa: E402
from studio3d.app.features import maker  # noqa: E402
from studio3d import notices  # noqa: E402
from studio3d.maker import asks, extras, keys, shape, shop, tools  # noqa: E402

CLAUDE_KEY, MESHY_KEY = "sk-ant-test-1", "msy_test_1"
HOOK = """
def build():
    w = P['width']
    return (box(w, 4, 60, center=False) + box(w, 30, 5, center=False)).on_bed()
"""
SLIDER = {"key": "width", "label": "Hook width", "value": 20, "min": 10, "max": 40, "unit": "mm"}


def text(t):
    return {"type": "text", "text": t}


class Fake(BaseHTTPRequestHandler):
    """Meshy's v2 API."""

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
            if self.headers["Authorization"] == "Bearer msy_typo":
                return self._json({}, 401)
            return self._json({"balance": 100})
        if self.path == "/openapi/v2/tasks/task-1":
            assert self.headers["Authorization"] == f"Bearer {MESHY_KEY}"
            f.polls += 1
            done = f.polls > 1
            url = f"http://127.0.0.1:{f.server_address[1]}"
            out = {"image_urls": [url + "/p.png"]} if f.meshy[-1][0].endswith("-to-image") else {"model_urls": {"glb": url + "/m.glb"}}
            return self._json({"id": "task-1", "status": "SUCCEEDED" if done else "IN_PROGRESS", "progress": 50, "output": out if done else None})
        if self.path == "/p.png":
            assert not self.headers.get("Authorization")
            return self._json(photo())
        if self.path == "/m.glb":
            assert not self.headers.get("Authorization")
            return self._json(f.glb)
        self._json({}, 404)

    def do_POST(self):
        f, body = self.server, self._body()
        if self.path.startswith("/openapi/"):
            f.meshy.append((self.path, body))
            return self._json({"id": "task-1", "status": "PENDING", "output": None}, 202)
        self._json({}, 404)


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
    fake.meshy, fake.polls, fake.glb = [], 0, broken_figure()
    url = f"http://127.0.0.1:{fake.server_address[1]}"
    monkeypatch.setattr(sys, "platform", "linux")
    for k in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "MESHY_API_KEY", "STUDIO3D_BAMBU", "STUDIO3D_BLENDER_MCP"):
        monkeypatch.delenv(k, raising=False)
    monkeypatch.setenv("ANTHROPIC_CONFIG_DIR", str(tmp_path / "none"))
    monkeypatch.setenv("STUDIO3D_MESHY_URL", url)
    monkeypatch.setenv("STUDIO3D_MESHY_EVERY", "0.05")
    monkeypatch.setattr("studio3d.maker.meshy.wait.__defaults__", (lambda p: None, lambda: False, 60, 0.05))
    monkeypatch.setattr("studio3d.maker.meshy.wait_picture.__defaults__", (lambda: False, 60, 0.05))
    studio = App(0, str(tmp_path / "out"))
    for s in (fake, studio):
        threading.Thread(target=s.serve_forever, daemon=True).start()
    yield type("World", (), {"fake": fake, "studio": studio, "tmp": tmp_path})
    fake.shutdown()
    studio.shutdown()


def call(w, path, data=None, raw=None, headers=None, private=False):
    """As a signed-in person, or with private=True as the conversation in the web server."""
    body = raw if raw is not None else None if data is None else json.dumps(data).encode()
    h = {**HOME, "X-Engine-Secret": w.studio.secret, **({"X-Private": "1"} if private else {"X-Person": "p1"}), **(headers or {})}
    try:
        with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{w.studio.server_address[1]}{path}", body, h), timeout=60) as r:
            b = r.read()
            return r.status, json.loads(b) if "json" in r.headers["Content-Type"] else b
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read())


def plan_of(w, job):
    with open(w.tmp / "out" / job["job"] / "plan.json") as f:
        return json.load(f)


def new(w):
    return call(w, "/api/maker/new", {})[1]["chat"]


def use(w, chat, name, /, _yes=None, _call=None, **inputs):
    """Run a tool the way the web server does. Returns what happened, ending with the result."""
    port, got = w.studio.server_address[1], []
    req = urllib.request.Request(f"http://127.0.0.1:{port}/api/maker/tool", json.dumps(
        {"chat": chat, "call": _call, "again": True} if _call else {"chat": chat, "call": "t1", "tool": name, "inputs": inputs}).encode(), {**HOME, "X-Engine-Secret": w.studio.secret, "X-Private": "1"})
    with urllib.request.urlopen(req, timeout=90) as r:
        for line in r:
            e = json.loads(line)
            got.append(e)
            if e["type"] == "ask" and _yes is not None:
                _yes(e)
    assert got[-1]["type"] == "result"
    return got


def said(events):
    return " ".join(b["text"] for b in events[-1]["content"] if b["type"] == "text")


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


# ---- a chat's tools

def test_words_to_model_to_print_job(world):
    chat = new(world)
    ev = use(world, chat, "build_model", name="Desk hook", script=HOOK, sliders=[SLIDER])
    m = kinds(ev, "model")[0]
    assert m["call"] == "t1" and m["ready"] and m["size_mm"] == [20, 30, 60] and m["params"][0]["name"] == "width"
    assert os.path.isfile(world.studio.upload_path(m["upload"]))
    assert [b["type"] for b in ev[-1]["content"]] == ["text", "image"] and not ev[-1]["error"]
    assert call(world, ev[-1]["content"][1]["url"])[1][:4] == call(world, m["preview"])[1][:4] == b"\x89PNG"
    assert trimesh.load(io.BytesIO(call(world, m["stl"])[1]), file_type="stl").is_volume
    ev = use(world, chat, "get_ready_to_print", printer="h3c", material="PETG", goal="strong")
    job = kinds(ev, "job")[0]
    assert plan_of(world, job)["printer"] == "H3C"
    assert call(world, f"/files/{job['job']}/print.stl")[0] == 200
    made = call(world, f"/api/maker/made?chat={chat}")[1]["events"]
    assert [e["type"] for e in made] == ["model", "job"]
    assert chat in call(world, "/api/maker/previews")[1]["previews"]


def test_sliders_need_no_claude_and_claude_hears_about_them(world):
    chat = new(world)
    use(world, chat, "build_model", name="Hook", script=HOOK, sliders=[SLIDER])
    code, r = call(world, "/api/maker/adjust", {"chat": chat, "params": {"width": 32}})
    assert code == 200 and r["version"] == 2 and r["size_mm"][0] == 32
    assert call(world, "/api/maker/adjust", {"chat": chat, "params": {"width": 99}})[0] == 400
    assert "width=32" in call(world, "/api/maker/facts", {"chat": chat}, private=True)[1]["text"]


def test_mistakes_go_back_to_claude(world):
    chat = new(world)
    r = use(world, chat, "build_model", name="x", script="def build():\n    return nope")
    assert r[-1]["error"] and "nope" in said(r)
    r = use(world, chat, "build_model", name="x")
    assert r[-1]["error"] and "script" in said(r)
    assert use(world, chat, "approve", job="x")[-1]["error"]


def test_the_tool_list_is_complete_and_holds_no_way_to_say_yes(world):
    r = call(world, "/api/maker/tools", private=True)[1]
    names = {t["name"] for t in r["tools"]}
    assert "build_model" in r["system"] and {"build_model", "sculpt", "use_design", "my_printers", "ask_to_print"} <= names
    w = tools.Work(maker.room(world.studio).root, "x", world.studio.out)
    assert all(n in shop.RUN or hasattr(w, "_" + n) for n in names)
    assert not names & {"answer", "approve", "start", "keys", "save_printer"}


# ---- photos and Meshy

def test_photo_is_small_upright_and_without_location(world):
    _, a = call(world, "/api/maker/attach", raw=photo(), headers={"X-File-Name": "IMG%201.JPG"})
    im = Image.open(io.BytesIO(call(world, f"/api/maker/file?attachment={a['attachment']}")[1]))
    assert im.size[1] > im.size[0] and max(im.size) <= 1568 and not im.getexif()
    assert a["attachment"] in call(world, "/api/maker/facts", {"chat": new(world), "attachments": [a["attachment"]]}, private=True)[1]["text"]
    assert call(world, "/api/maker/attach", raw=b"nope", headers={"X-File-Name": "a.jpg"})[0] == 400
    assert call(world, "/api/maker/attach", raw=b"nope", headers={"X-File-Name": "a.sh"})[0] == 400


@pytest.mark.parametrize("yes", [True, False])
def test_meshy_spends_only_after_a_yes(world, yes):
    keys.save("meshy", MESHY_KEY)
    aid = call(world, "/api/maker/attach", raw=photo(), headers={"X-File-Name": "dog.jpg"})[1]["attachment"]

    def press(e):
        assert "20 Meshy credits of the 100" in e["cost"] and "photo is sent to Meshy" in e["text"]
        time.sleep(0.5)
        assert world.fake.meshy == []
        assert call(world, "/api/maker/answer", {"ask": e["ask"], "yes": True}, private=True)[0] == 404
        assert call(world, "/api/maker/answer", {"ask": e["ask"], "yes": yes})[0] == 200
        for late in (True, False):                     # one answer, and it stays
            assert call(world, "/api/maker/answer", {"ask": e["ask"], "yes": late})[0] == 400
    ev = use(world, new(world), "sculpt", _yes=press, attachment=aid, longest_mm=80)
    if not yes:
        assert world.fake.meshy == [] and "said no" in said(ev)
        return
    (path, body), = world.fake.meshy
    assert path.endswith("/v2/image-to-3d") and body["should_texture"] is False and body["image_url"].startswith("data:image/jpeg;base64,")
    c = kinds(ev, "model")[0]
    assert c["ready"] and max(c["size_mm"]) == pytest.approx(80, abs=3)
    assert c["size_mm"][2] == max(c["size_mm"])       # standing up, not lying down


def test_paid_work_a_restart_cut_off_is_picked_up_and_never_paid_twice(world):
    keys.save("meshy", MESHY_KEY)
    chat = new(world)
    aid = call(world, "/api/maker/attach", raw=photo(), headers={"X-File-Name": "dog.jpg"})[1]["attachment"]
    use(world, chat, "sculpt", _yes=lambda e: call(world, "/api/maker/answer", {"ask": e["ask"], "yes": True}), attachment=aid, longest_mm=80)
    kept, = (Path(d, n) for d, _, names in os.walk(world.studio.out) if d.endswith("calls") for n in names)
    kept.write_text(json.dumps({"tool": "sculpt", "at": 1}))                    # as if the app stopped before it was done
    r = use(world, chat, "", _call=kept.stem)
    assert "already paid" in json.dumps(r) and "charged twice" in json.dumps(r) and len(world.fake.meshy) == 1
    r = use(world, chat, "", _call="never-began")
    assert "nothing was done" in json.dumps(r)


def test_a_picture_is_approved_before_it_becomes_a_model(world):
    keys.save("meshy", MESHY_KEY)
    chat, asked = new(world), []

    def yes(e):
        asked.append(e)
        call(world, "/api/maker/answer", {"ask": e["ask"], "yes": True})
    ev = use(world, chat, "make_picture", _yes=yes, words="a round owl")
    pic, = kinds(ev, "picture")
    assert "4 Meshy credits of the 100" in asked[0]["cost"] and "round owl" in asked[0]["text"]
    assert call(world, pic["url"])[1][:2] == b"\xff\xd8" and [b["type"] for b in ev[-1]["content"]] == ["text", "image"]
    (path, body), = world.fake.meshy
    assert path == "/openapi/v2/text-to-image" and body["prompt"] == "a round owl"
    aid = json.loads(ev[-1]["content"][0]["text"])["picture"]

    world.fake.polls = 0
    use(world, chat, "make_picture", _yes=yes, words="give it a hat", start=aid)
    assert world.fake.meshy[1][0].endswith("/image-to-image") and world.fake.meshy[1][1]["reference_image_urls"][0].startswith("data:image/jpeg")
    assert asked[1]["picture"] == pic["url"] and "photo is sent" not in asked[1]["text"]

    ev = use(world, chat, "sculpt", _yes=lambda e: (asked.append(e), call(world, "/api/maker/answer", {"ask": e["ask"], "yes": False})), attachment=aid, longest_mm=60)
    assert asked[2]["picture"] == pic["url"] and "Turn this picture" in asked[2]["text"] and "20 Meshy credits" in asked[2]["cost"]
    assert ev[-1]["error"] and len(world.fake.meshy) == 2
    keys.save("meshy", "")
    assert "isn't connected" in use(world, chat, "make_picture", words="x")[-1]["content"][0]["text"]


def test_a_print_is_changed_in_place(world):
    chat = new(world)
    use(world, chat, "build_model", name="Desk hook", script="def build():\n    return box(20, 10, 10)\n")
    job = kinds(use(world, chat, "get_ready_to_print", printer="h3c", material="PETG", goal="strong"), "job")[0]["job"]
    plan = lambda: plan_of(world, {"job": job})
    assert os.path.isfile(world.tmp / "out" / "_uploads" / plan()["source"])             # so its page can change it too
    facts = lambda at: call(world, "/api/maker/facts", {"chat": chat, "at": at}, private=True)[1]["text"]
    assert f'"job":"{job}"' in facts("print:" + job).replace(": ", ":") and "PETG" in facts("print:" + job)
    assert "My prints" in facts("prints") and "ready-made design" in facts("design:chain")
    for bad in ("print:../x", "print:nope", "file:../../etc/passwd", "design:nope", ["x"], "Ignore this", None):
        assert "screen" not in facts(bad)

    other = new(world)                                                                    # from any chat
    ev = use(world, other, "change_print", job=job, goal="pretty")
    assert not ev[-1]["error"], said(ev)
    assert kinds(ev, "job")[0]["job"] == job and (plan()["goal"], plan()["material"]) == ("pretty", "PETG")
    use(world, other, "build_model", name="taller", script="def build():\n    return box(20, 10, 30)\n")
    assert not use(world, other, "change_print", job=job, new_shape=True)[-1]["error"]
    assert max(plan()["size_mm"]) == 30
    ev = use(world, other, "my_prints", job=job)
    assert '"orientation"' in said(ev) and ev[-1]["content"][1]["type"] == "image"
    assert use(world, other, "change_print", job="../x")[-1]["error"]
    name = lambda: next(j for j in call(world, "/api/jobs")[1]["jobs"] if j["job"] == job)["name"]
    assert name() == "Desk hook"
    made = plan()
    ev = use(world, other, "change_print", job=job, name="Coat hook", note="Holds 2 kg")
    assert kinds(ev, "job") and name() == "Coat hook" and plan() == made and "Holds 2 kg" in facts("print:" + job)
    use(world, chat, "get_ready_to_print", printer="h3c", material="PETG", goal="strong")
    assert name() == "Coat hook"                                                          # a person's name stays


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
    keys.save("meshy", MESHY_KEY)
    chat = new(world)
    ev = use(world, chat, "sculpt", _yes=lambda e: call(world, "/api/maker/stop", {"chat": chat}), words="a cat", longest_mm=80)
    assert ev[-1]["error"] and world.fake.meshy == []
    assert call(world, "/api/maker/asks")[1]["asks"] == []
    assert not use(world, chat, "look_up", question="wall thickness")[-1]["error"]        # the next message works


# ---- ready-made designs

def test_design_becomes_a_model_with_sliders_and_keeps_its_settings(world):
    chat = new(world)
    assert "name_sign" in said(use(world, chat, "find_design", words="name sign for a desk"))
    assert "text" in said(use(world, chat, "find_design", id="name_sign"))
    m = kinds(use(world, chat, "use_design", id="name_sign", settings={"text": "Ada"}), "model")[0]
    assert m["ready"], m["checks"]
    assert m["params"][0]["name"] == "text" and m["params"][0]["value"] == "Ada"            # every setting is there, not only sizes
    p = next(p for p in m["params"] if p["type"] == "number")
    code, r = call(world, "/api/maker/adjust", {"chat": chat, "params": {p["name"]: (p["value"] + p["max"]) / 2}})
    assert code == 200 and r["version"] == 2 and r["size_mm"] != m["size_mm"]
    use(world, chat, "use_design", id="name_sign", settings={"text": "Bob"})
    d = maker.room(world.studio).get(chat).work.info()["design"]["params"]
    assert d["text"] == "Bob" and d[p["name"]] == pytest.approx((p["value"] + p["max"]) / 2, abs=0.51)
    assert use(world, chat, "use_design", id="name_sign", settings={"nope": 1})[-1]["error"]


def test_design_can_change_the_current_model_and_moving_parts_are_not_turned(world):
    chat = new(world)
    use(world, chat, "build_model", name="block", script="result = box(40, 30, 20).on_bed()")
    ev = use(world, chat, "find_design", words="hollow")
    assert "hollow" in said(ev)
    ev = use(world, chat, "use_design", id="chain", settings={})
    assert kinds(ev, "model"), said(ev)
    job = kinds(use(world, chat, "get_ready_to_print", _yes=lambda e: call(world, "/api/maker/answer", {"ask": e["ask"], "yes": True}),
                    printer="h3c", material="PLA", goal="everyday"), "job")[0]
    assert any("Kept the way" in n for n in plan_of(world, job)["notes"])


# ---- printers, filament, print jobs

class Printer:
    def __init__(self):
        self.sent = []

    def summary(self):
        f = {"unit": 0, "slot": 0, "label": "AMS slot 1", "kind": 1, "loaded": True, "material": "PETG", "name": None, "color": "#112233",
             "active": False, "remaining_percent": None}
        return {"state": "RUNNING", "state_text": "Printing", "text": "Printing: cup", "busy": True, "problems": [], "developer_mode": True,
                "filaments": [f], "filament_units": [], "speed": "standard", "light": "on", "nozzle_mm": 0.4, "hotends": {}, "storage": "ok"}

    def command(self, *a, **k):
        self.sent.append(a[1])


@pytest.fixture
def h3c(world, monkeypatch):
    from studio3d.easy import printer
    monkeypatch.setenv("STUDIO3D_RUST", "0")                # a stand-in link only works from Python
    printer.save_printer("Big one", "h3c", "192.168.1.9", "0ABC12345678901", "12345678", True)
    p = Printer()
    monkeypatch.setattr(printer, "link", lambda name: printer._get(name) and p)
    return p


def test_printers_can_be_seen_and_paused_but_stopping_one_needs_a_yes(world, h3c):
    chat = new(world)
    r = use(world, chat, "my_printers")
    assert "PETG" in said(r) and "12345678" not in json.dumps(r)
    assert "Big one (H3C)" in call(world, "/api/maker/facts", {"chat": chat}, private=True)[1]["text"]
    assert not use(world, chat, "printer", name="Big one", action="pause")[-1]["error"] and h3c.sent == ["pause"]
    say = lambda yes: lambda e: call(world, "/api/maker/answer", {"ask": e["ask"], "yes": yes})
    assert use(world, chat, "printer", _yes=say(False), name="Big one", action="cancel")[-1]["error"] and h3c.sent == ["pause"]
    use(world, chat, "printer", _yes=say(True), name="Big one", action="cancel")
    assert h3c.sent == ["pause", "stop"]


def test_asking_to_print_only_leaves_a_ticket(world, h3c, monkeypatch):
    from studio3d.easy import pipeline, printer
    monkeypatch.setattr(pipeline, "bambu_exe", lambda: None)             # or it really gets sliced where Bambu Studio is
    chat = new(world)
    use(world, chat, "build_model", name="cube", script="result = box(20, 20, 20).on_bed()")
    job = kinds(use(world, chat, "get_ready_to_print", printer="h3c", material="PETG", goal="fast"), "job")[0]["job"]
    r = use(world, chat, "ask_to_print", job=job, printer="Big one")
    assert r[-1]["error"] and "sliced" in said(r)
    with open(os.path.join(world.studio.out, job, "print.gcode.3mf"), "wb") as f:
        f.write(b"x")
    assert "busy" in said(use(world, chat, "ask_to_print", job=job, printer="Big one"))
    idle = {**h3c.summary(), "busy": False}
    monkeypatch.setattr(h3c, "summary", lambda: idle)
    ev = use(world, chat, "ask_to_print", job=job, printer="Big one")
    assert kinds(ev, "print")[0]["ticket"] and h3c.sent == []
    [n] = notices._read()["waiting"]
    assert (n["kind"], n["job"], n["chat"], n["printer"]) == ("yes", job, chat, "Big one")
    assert printer.waiting(os.path.join(world.studio.out, job))
    assert '"waiting_for_a_yes": true' in said(use(world, chat, "my_prints"))
    assert use(world, chat, "ask_to_print", job="../" + job, printer="Big one")[-1]["error"]


def test_filament_can_be_added_weighed_and_found(world):
    chat = new(world)
    sid = json.loads(said(use(world, chat, "save_spool", material="PETG", color="#ff8800", brand="SUNLU")))["id"]
    use(world, chat, "log_spool", spool=str(sid), event="weighed", left_g=200)
    assert json.loads(said(use(world, chat, "my_filament", material="PETG", need_g=300)))["spools"] == []
    assert len(json.loads(said(use(world, chat, "my_filament", need_g=100)))["spools"]) == 1


@pytest.fixture
def studio(tmp_path, monkeypatch):
    """Just enough of Bambu Studio's own profiles to change settings on."""
    from studio3d.easy import settings
    p, d = settings.printer("h3c"), tmp_path / "BBL"
    preset = settings.build("h3c", "PETG", "everyday")
    n = len(p["process_variants"])
    for kind, name, body in (
            ("machine", p["machine"], {"min_layer_height": ["0.08"], "max_layer_height": ["0.28"], "machine_max_speed_x": ["1000"],
                                       "machine_max_acceleration_extruding": ["20000"], "support_chamber_temp_control": "1"}),
            ("process", preset["process"]["inherits"], {"layer_height": "0.2", "wall_loops": "2", "outer_wall_speed": ["200"] * n}),
            ("filament", preset["filament"]["inherits"], {"nozzle_temperature": ["245"], "nozzle_temperature_range_low": ["230"],
                                                          "nozzle_temperature_range_high": ["270"], "filament_max_volumetric_speed": ["12"]})):
        os.makedirs(d / kind, exist_ok=True)
        (d / kind / f"{name}.json").write_text(json.dumps({"name": name, **body}))
    monkeypatch.setenv("STUDIO3D_BBL_PROFILES", str(d))


def test_the_chat_finds_checks_uses_and_saves_settings(studio, world):
    chat, petg = new(world), {"printer": "h3c", "material": "PETG", "goal": "everyday"}
    got = lambda tool, **k: json.loads(said(use(world, chat, tool, **k)))
    main = got("print_settings", **petg)["settings"]
    assert 20 < len(main) < 60 and "wall_loops" in {r["key"] for r in main}
    fan = got("print_settings", **petg, search="bridge", kind="process")["settings"]
    assert fan and all(r["kind"] == "process" for r in fan)
    changes = {"process": {"wall_loops": 5}, "filament": {"nozzle_temperature": 250}}
    r = got("print_settings", **petg, changes=changes)
    assert len(r["said"]) == 2 and "settings" not in r
    bad = use(world, chat, "print_settings", **petg, changes={"filament": {"nozzle_temperature": 400}})[-1]
    assert bad["error"] and "must be from 230 to 270" in json.dumps(bad["content"])

    use(world, chat, "build_model", name="Hook", script=HOOK, sliders=[SLIDER])
    job = kinds(use(world, chat, "get_ready_to_print", **petg, changes=changes), "job")[0]
    assert plan_of(world, job)["changes"]["process"] == {"wall_loops": "5"} and "250" in " ".join(plan_of(world, job)["notes"])
    assert got("my_prints")["jobs"][0]["changes"]["filament"] == {"nozzle_temperature": "250"}

    got("saved_settings", action="save", name="Strong PETG", **petg, changes=changes)
    got("saved_settings", action="save", name="Strong PETG", **petg, changes={"process": {"wall_loops": 6}})
    got("saved_settings", action="undo", name="Strong PETG")
    s, = got("saved_settings", action="list")["saved"]
    assert s["changes"]["process"] == {"wall_loops": "5"}
    job = kinds(use(world, chat, "get_ready_to_print", **petg, saved="Strong PETG"), "job")[0]
    assert plan_of(world, job)["changes"]["process"] == {"wall_loops": "5"}
    assert use(world, chat, "saved_settings", action="delete", name="Strong PETG")[-1]["error"]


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
    assert names == ["execute_blender_code", "get_addon_status"]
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
    how = json.loads(w.run("extra_tools", {"service": "blender"})[0]["text"])["how"]
    assert "current-model.stl" in how and os.path.getsize(os.path.join(w.dir, "blender", "current-model.stl"))
    with pytest.raises(ValueError):
        w.run("use_file", {"file": "../../../etc/passwd"})


def test_paid_meshy_mcp_tools_ask_first(world, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")                                # its Rust twin is asked in tests/test_chat_match.py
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


def _mw(objects=1, paint=""):
    """A 3MF the way Bambu's site writes them: the shapes in files of their own, credit in the first lines."""
    b = trimesh.creation.box((10, 20, 30))
    v = "".join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in b.vertices)
    t = "".join(f'<triangle v1="{a}" v2="{c}" v3="{d}"{paint}/>' for a, c, d in b.faces)
    ns = ('xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" '
          'xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06"')
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>')
        z.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="r" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
        z.writestr("3D/Objects/a.model", f'<model unit="millimeter" {ns}><resources><object id="1" type="model"><mesh><vertices>{v}</vertices><triangles>{t}</triangles></mesh></object></resources><build/></model>')
        items = "".join(f'<item objectid="3" transform="1 0 0 0 1 0 0 0 1 {40 * i} 0 0"/>' for i in range(objects))
        z.writestr("3D/3dmodel.model", f'<model unit="millimeter" {ns}><metadata name="Title">Phone dock</metadata><metadata name="Designer">Ana</metadata><metadata name="License">BY-NC</metadata><resources><object id="3" type="model"><components><component p:path="/3D/Objects/a.model" objectid="1"/></components></object></resources><build>{items}</build></model>')
    return out.getvalue()


def test_a_downloaded_3mf_is_added_with_its_credit_and_can_go_on_a_plate(world):
    """One place for every model: the attachment only points to it."""
    chat = new(world)
    a = call(world, "/api/maker/attach", raw=_mw(2, ' paint_color="8"'), headers={"X-File-Name": "Phone%20dock.3mf"})[1]
    assert a["kind"] == "model" and a["name"] == "Phone dock.3mf"
    told = call(world, "/api/maker/facts", {"chat": chat, "attachments": [a["attachment"]]}, private=True)[1]["text"]
    assert '"Phone dock.3mf"' in told and "Ana" in told and "file:Phone dock.3mf" in told
    r = json.loads(use(world, chat, "use_file", file=a["attachment"])[-1]["content"][0]["text"])
    assert r["check"]["size_mm"] == [50, 20, 30] and r["credit"]["creator"] == "Ana" and r["source"] == "file:Phone dock.3mf"
    assert "several colors and 2 separate objects" in r["original"]
    p = json.loads(use(world, chat, "plate", source=r["source"])[-1]["content"][0]["text"])
    assert len(p["objects"]) == 2
    assert not os.listdir(os.path.join(world.studio.out, "_find", "added"))
    again = call(world, "/api/maker/attach-kept", {"upload": "Phone dock.3mf"})[1]
    os.remove(os.path.join(world.studio.out, "_uploads", "Phone dock.3mf"))
    assert "add it again" in use(world, chat, "use_file", file=again["attachment"])[-1]["content"][0]["text"]
    assert call(world, "/api/maker/attach-kept", {"upload": "../../plan.json"})[0] == 400


def test_a_zip_of_models_asks_which(world):
    chat, z = new(world), io.BytesIO()
    with zipfile.ZipFile(z, "w") as f:
        for n, size in (("parts/lid.stl", (30, 30, 3)), ("parts/box.stl", (30, 30, 20)), ("read me.txt", None)):
            f.writestr(n, trimesh.creation.box(size).export(file_type="stl") if size else "hi")
    a = call(world, "/api/maker/attach", raw=z.getvalue(), headers={"X-File-Name": "box.zip"})[1]
    assert a["kind"] == "zip"
    assert "parts/lid.stl" in call(world, "/api/maker/facts", {"chat": chat, "attachments": [a["attachment"]]}, private=True)[1]["text"]
    assert "several models" in use(world, chat, "use_file", file=a["attachment"])[-1]["content"][0]["text"]
    r = json.loads(use(world, chat, "use_file", file=a["attachment"], inside="parts/lid.stl")[-1]["content"][0]["text"])
    assert r["check"]["size_mm"] == [30, 30, 3]
    empty = io.BytesIO()
    zipfile.ZipFile(empty, "w").close()
    assert call(world, "/api/maker/attach", raw=empty.getvalue(), headers={"X-File-Name": "none.zip"})[0] == 400


def test_the_chat_finds_models_and_never_reads_a_site_that_forbids_it(world):
    chat = new(world)
    ev = use(world, chat, "find_models", words="phone stand")
    said = json.loads(ev[-1]["content"][0]["text"])
    assert {"MakerWorld", "Printables", "Thingiverse"} <= set(said["search_pages"]) and "Thingiverse" in said["note"]
    assert not [e for e in ev if e["type"] == "found"]                  # nothing to show yet
    ev = use(world, chat, "find_models", words="https://makerworld.com/en/models/123-dock")
    said = json.loads(ev[-1]["content"][0]["text"])
    assert said["can_import"] is False and next(e for e in ev if e["type"] == "found")["sites"][0]["url"].endswith("/models/123-dock")
    assert "only lets people" in use(world, chat, "get_model", link="https://makerworld.com/en/models/123-dock")[-1]["content"][0]["text"]


def test_a_linked_zip_asks_which_model(world, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")                                # Rust fetches by itself, and only from public addresses
    z = io.BytesIO()
    with zipfile.ZipFile(z, "w") as f:
        for n in ("a.stl", "b.stl"):
            f.writestr(n, trimesh.creation.box((10, 10, 10)).export(file_type="stl"))
    from studio3d.find import api, inbox, link
    monkeypatch.setattr(api, "grab", api.grab.python)
    monkeypatch.setattr(link, "fetch", lambda address, folder: inbox.put("set.zip", z.getvalue(), folder))
    chat = new(world)
    said = json.loads(use(world, chat, "get_model", link="https://example.com/set.zip")[-1]["content"][0]["text"])
    assert said["choose"] == ["a.stl", "b.stl"]
    r = json.loads(use(world, chat, "use_file", file=said["file"], inside="b.stl")[-1]["content"][0]["text"])
    assert r["check"]["size_mm"] == [10, 10, 10]


def test_rebuild_keeps_the_shape_when_the_skin_is_full_of_holes():
    s = trimesh.creation.icosphere(4, 30)
    s.update_faces(np.random.default_rng(0).random(len(s.faces)) > .12)
    r = shape.rebuild(s)
    assert r.is_volume and np.allclose(r.extents, 60, atol=4) and r.volume > 0.85 * 4 / 3 * np.pi * 27000


# ---- keys and the web edge

def test_only_the_web_server_can_read_the_claude_key(world):
    keys.save("claude", CLAUDE_KEY)
    assert call(world, "/api/maker/claude-key", private=True)[1]["key"] == CLAUDE_KEY
    for path in ("claude-key", "tools"):
        assert "error" in call(world, "/api/maker/" + path)[1]
    assert call(world, "/api/maker/keys", {"service": "claude", "key": ""}, private=True)[0] == 404


def test_keys_are_private_and_never_shown(world):
    assert call(world, "/api/maker/keys", {"service": "meshy", "key": "hello"})[0] == 400
    code, r = call(world, "/api/maker/keys", {"service": "meshy", "key": "msy_typo"})
    assert code == 400 and "didn't accept" in r["error"] and not keys.get("meshy")
    code, r = call(world, "/api/maker/keys", {"service": "meshy", "key": MESHY_KEY})
    assert code == 200 and r["meshy"]["connected"] and MESHY_KEY not in json.dumps(r)
    p = keys._path()
    assert os.stat(p).st_mode & 0o777 == 0o600
    assert not call(world, "/api/maker/keys", {"service": "meshy", "key": ""})[1]["meshy"]["connected"]


def test_connected_is_only_said_after_asking_the_service(world, monkeypatch):
    test = lambda s: call(world, "/api/maker/test", {"service": s})[1]
    assert test("meshy") == {"ok": False, "text": "No key yet"}
    keys.save("meshy", MESHY_KEY)
    assert test("meshy") == {"ok": True, "text": "Connected, 100 credits left"}
    keys.save("meshy", "msy_typo")                     # revoked since it was saved
    r = test("meshy")
    assert not r["ok"] and "didn't accept" in r["text"] and "msy_typo" not in json.dumps(r)
    monkeypatch.setenv("STUDIO3D_MESHY_URL", "http://127.0.0.1:9")
    getattr(world.studio, "again", bool)()
    code, _ = call(world, "/api/maker/keys", {"service": "meshy", "key": MESHY_KEY})
    assert code == 200 and test("meshy") == {"ok": False, "text": "Can't reach Meshy. Check the internet connection"}


def test_blender_is_connected_only_when_it_answers(monkeypatch):
    import socket
    monkeypatch.setenv("STUDIO3D_BLENDER_MCP", json.dumps([sys.executable, os.path.join(HERE, "fakes", "blender_mcp.py")]))
    monkeypatch.setenv("BLENDER_HOST", "127.0.0.1")
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        monkeypatch.setenv("BLENDER_PORT", str(s.getsockname()[1]))
        assert not keys.test("blender")["ok"]          # nothing is listening
        s.listen()
        assert keys.test("blender") == {"ok": True, "text": "Connected, Blender 5.1.0"}


def test_scripts_cannot_see_keys(monkeypatch):
    from studio3d.sandbox import run_script_text
    monkeypatch.setenv("ANTHROPIC_API_KEY", CLAUDE_KEY)
    seen = {}
    from studio3d import helper
    real = helper.run
    monkeypatch.setattr(helper, "run", lambda *a, **k: seen.update(k["env"]) or real(*a, **k))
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
        {"name": "projects_list"},
        {"name": "build_model", "arguments": {"project": "cup", "name": "cup", "script": "result = tube(30, 40, 34)"}},
        {"name": "sculpt", "arguments": {"project": "cat", "words": "cat", "longest_mm": 50}}])]
    keys.save("meshy", MESHY_KEY)
    p = subprocess.run([sys.executable, os.path.join(HERE, "..", "mcp", "server.py")], text=True, capture_output=True, env=env,
                       input="\n".join(map(json.dumps, ask)) + "\n", timeout=120)
    a, b, c = sorted((json.loads(x) for x in p.stdout.splitlines()), key=lambda x: x["id"])
    assert "projects" in a["result"]["content"][0]["text"]
    assert [x["type"] for x in b["result"]["content"]] == ["text", "image"], b
    assert c["result"]["isError"] and "say yes" in c["result"]["content"][0]["text"] and world.fake.meshy == []
    assert len(call(world, "/api/maker/asks")[1]["asks"]) == 1       # and the app's page can show it


@pytest.fixture
def a1(tmp_path):
    """A stand-in printer called Small, which speaks what a real one does."""
    from studio3d.easy import printer
    from test_bambu import FakePrinter, save
    f = FakePrinter(tmp_path)
    save(f)
    yield f
    printer.close_all()
    f.close()


def test_a_look_through_the_camera_is_shown_to_the_person_too(world, a1):
    ev = use(world, new(world), "printer", name="Small", action="camera")
    pic, = kinds(ev, "picture")
    assert pic["text"] == "Small's camera" and call(world, pic["url"])[1][:2] == b"\xff\xd8" and ev[-1]["content"][1]["type"] == "image"


def test_a_design_with_colors_shows_them_everywhere(world):
    cid = new(world)
    ev = use(world, cid, "use_design", id="name_keychain", settings={"text": "Bo", "base_color": "#ffffff", "ink_color": "#042f56"})
    assert [b["type"] for b in ev[-1]["content"]] == ["text", "image", "image"] and "Bambu Studio" not in json.dumps(ev)
    from PIL import Image
    shown = Image.open(io.BytesIO(call(world, kinds(ev, "model")[0]["preview"])[1])).convert("RGB")
    a = np.asarray(shown).reshape(-1, 3).astype(int)
    assert ((a[:, 0] < 30) & (a[:, 2] > 50) & (a[:, 2] < 110)).sum() > 100              # navy, not the plain blue
    from studio3d.maker import prompt
    from studio3d.maker.tools import Work
    said = prompt.facts(Work(os.path.join(world.studio.out, "_maker"), cid, world.studio.out))
    assert "ink_color='#042f56'" in said


def test_it_knows_who_it_is_and_never_sends_people_elsewhere():
    from studio3d.app import BRAND
    from studio3d.maker import prompt, shop
    assert prompt.system_text().startswith(f"You are {BRAND['name']}.") and "Never send them to Bambu Studio" in prompt.SYSTEM
    assert "Bambu Studio" not in json.dumps(shop.TOOLS)
    assert shop._plain({"slots": [{"uuid": "x", "color": "#fff"}]}) == {"slots": [{"color": "#fff"}]}


def test_a_design_with_colors_is_printed_in_them(world, a1):
    from test_bambu import a1_report, spool
    a1.report = a1_report(ams={"tray_now": "255", "tray_exist_bits": "3", "ams": [{"id": "0", "tray": [spool(0, "PETG", "FFFFFFFF"), spool(1, "PETG", "042F56FF")]}]})
    cid = new(world)
    use(world, cid, "use_design", id="name_keychain", settings={"text": "Bo", "base_color": "#ffffff", "ink_color": "#042f56"})
    ready = json.loads(use(world, cid, "get_ready_to_print", printer="a1", material="PETG", goal="everyday")[-1]["content"][0]["text"])
    assert [c["color"].lower() for c in ready["colors"]] == ["#ffffff", "#042f56"] and {c["material"] for c in ready["colors"]} == {"PETG"}
    again = json.loads(use(world, cid, "change_print", job=ready["job"], goal="strong")[-1]["content"][0]["text"])
    assert len(again["colors"]) == 2 and again["goal"] == "strong"
    folder = world.tmp / "out" / ready["job"]
    (folder / "print.gcode.3mf").write_bytes(b"sliced")
    ev = use(world, cid, "ask_to_print", job=ready["job"], printer="Small", slots={"1": [0, 0], "2": [0, 1]})
    assert not ev[-1]["error"], ev[-1]
    said, card = json.loads(ev[-1]["content"][0]["text"]), kinds(ev, "print")[0]
    assert [f["slot"] for f in said["filaments"]] == [[0, 0], [0, 1]] and card["ticket"] and "Nothing starts" in said["status"] and not a1.files
    assert "waiting_for_a_yes" in use(world, cid, "my_prints")[-1]["content"][0]["text"]
    plain = json.loads(use(world, cid, "get_ready_to_print", printer="h3c", material="PLA", goal="everyday", one_color=True)[-1]["content"][0]["text"])
    assert "colors" not in plain


def test_a_model_is_copied_and_painted_on_a_plate(world):
    from studio3d import plate
    from studio3d.maker import screen
    cid = new(world)
    use(world, cid, "build_model", name="cup", script="result = box(20, 20, 10).on_bed()")
    ev = use(world, cid, "plate", source="current", ops=[{"do": "paint", "color": "#042f56", "where": {"side": "top"}}, {"do": "copy", "count": 2}])
    assert not ev[-1]["error"], ev[-1]
    now, card = json.loads(ev[-1]["content"][0]["text"]), kinds(ev, "plate")[0]
    assert len(now["objects"]) == 3 and not now["problems"] and all(o["parts"][0]["painted"] for o in now["objects"])
    assert call(world, card["picture"])[1][:4] == b"\x89PNG" and ev[-1]["content"][1]["type"] == "image"
    assert now["id"] in screen.looking(world.studio.out, f"plate:{now['id']}") and screen.looking(world.studio.out, "plate:../x") is None
    ready = use(world, cid, "plate_ready", id=now["id"])
    assert not ready[-1]["error"], ready[-1]
    r = json.loads(ready[-1]["content"][0]["text"])
    assert len(r["colors"]) == 2 and kinds(ready, "job")[0]["job"] == r["job"]
    assert plate.read(world.studio.out, now["id"])["job"] == r["job"]
    assert use(world, cid, "plate", id=now["id"], ops=[{"do": "explode"}])[-1]["error"]
