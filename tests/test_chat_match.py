"""The chat's tools by Rust (rust/chat) and by Python: the same steps must give the same answers, cards and files."""
import hashlib
import io
import json
import os
import re
import sys
import threading
import time
from http.server import ThreadingHTTPServer

import numpy as np
import pytest
import trimesh
from PIL import Image

from studio3d import rust
from studio3d.maker import asks, keys, look, prompt, room, shop, tools
from test_designs_match import ID, Sides
from test_maker import HOOK, MESHY_KEY, SLIDER, Fake, broken_figure
from newer import older

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "scripts"))
pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
RANDOM = re.compile(r"\b([0-9a-f]{40}|[0-9a-f]{16}|[0-9a-f]{12}|\d+\.\d{4,})\b")
# points: where an outline starts. advice: there is no Python version of it
LEFT_OUT = ("data", "at", "made", "points", "advice")
HERE = os.path.dirname(os.path.abspath(__file__))
REAL = os.environ.get("STUDIO3D_ENGINES")


def near(a, b, at="", far=0.03):
    """Measured numbers may differ a little; words may not."""
    if isinstance(a, dict) and isinstance(b, dict):
        assert sorted(a) == sorted(b), (at, set(a) ^ set(b))
        for k in a:
            near(a[k], b[k], f"{at}.{k}", far)
    elif isinstance(a, list) and isinstance(b, list):
        if at.endswith(".settings") and max(len(a), len(b)) == 40:            # a full page, where the newer setting took one place
            a, b = a[:39], b[:39]
        assert len(a) == len(b), (at, a, b)
        for i, (x, y) in enumerate(zip(a, b)):
            near(x, y, f"{at}[{i}]", far)
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool):
        assert abs(a - b) <= max(0.11, far * abs(a)), (at, a, b)
    elif isinstance(a, str) and at.endswith(".text.more"):        # the newer setting is one more that matches
        assert b in (a, f"{int(a.split()[0]) + 1} {a.split(maxsplit=1)[1]}"), (at, a, b)
    else:
        assert a == b, (at, a, b)


@pytest.fixture
def chats(tmp_path, monkeypatch):
    c = Chats(tmp_path, monkeypatch)
    yield c
    assert not c.wrong, "\n\n".join(c.wrong)            # all of it at once


class Chats(Sides):
    """One chat, kept in each language."""

    def __init__(self, *a):
        super().__init__(*a)
        self.events, self.names = [[], []], [{}, {}]
        self.answer, self.before = lambda q: True, lambda: None
        self.wrong = []

    def out(self, on):
        return str(self.tmp / f"side{on}" / "out")

    def work(self, on, **k):
        return tools.Work(os.path.join(self.out(on), "_maker"), "abc-chat", self.out(on), lambda **e: self.events[on].append(e), wait_for_yes=False, **k)

    def tidy(self, x, on):
        """JSON in texts is opened, pictures and random names are left out, and the folder of each side has one name."""
        if isinstance(x, dict):
            return {k: self.tidy(v, on) for k, v in x.items() if k not in LEFT_OUT}
        if isinstance(x, (list, tuple)):
            return [self.tidy(v, on) for v in x]
        if isinstance(x, str):
            if x[:1] in "{[":
                try:
                    return self.tidy(json.loads(x), on)
                except ValueError:
                    pass
            if x.startswith("authored script failed:"):                 # Rust says which line, Python where in its own code
                x = "failed: " + x.splitlines()[-1]
            x = ID.sub("item", x.replace(f"side{on}", "side"))
            return re.sub(r"words \d+", "words", RANDOM.sub(lambda m: "#", x)).replace(": ", ":").replace(", ", ",")
        return x

    def both(self, do, note="", far=0.03):
        """Does it in Python and in Rust, and compares what came of it and what happened on the way."""
        got = []
        for on in (0, 1):
            self.m.setenv("STUDIO3D_CONFIG", str(self.tmp / f"side{on}" / "config"))
            self.m.setenv("STUDIO3D_RUST", str(on))
            self.events[on].clear()
            self.before()
            try:
                r = do(on)
            except (ValueError, RuntimeError, KeyError, OSError) as e:
                r = [type(e).__name__, str(e)]
            got.append(self.tidy({"got": r, "events": list(self.events[on])}, on))
        try:
            near(*older(got), note, far)
        except AssertionError as e:
            self.wrong.append(str(e.args[0])[:1500])
        return got[1]["got"]

    def use(self, name, far=0.03, /, **args):
        def go(on):
            w = self.work(on)
            for _ in range(3):
                try:
                    return w.run(name, json.loads(json.dumps(args)))
                except asks.NeedsYes as e:
                    self.events[on].append({"asked": str(e), "cost": e.ask["cost"], "what": e.ask["what"]})
                    asks.answer(w.root, e.ask["id"], self.answer(e.ask))
        return self.both(go, f"{name} {json.dumps(args)[:200]}", far)

    def add(self, name, data):
        return [self.side(on, lambda on: tools.attach(self.work(on).root, name, data)["attachment"]) for on in (0, 1)]

    def side(self, on, do):
        self.m.setenv("STUDIO3D_CONFIG", str(self.tmp / f"side{on}" / "config"))
        self.m.setenv("STUDIO3D_RUST", str(on))
        return do(on)

    def file(self, on, name):
        with open(os.path.join(self.out(on), "_maker", "abc-chat", name), "rb") as f:
            return f.read()


def test_the_data_file_is_current():
    import print_tables
    with open(print_tables.CHAT, encoding="utf-8") as f:
        assert older(json.load(f)) == older(json.loads(print_tables.chat())), "run scripts/print_tables.py"


def test_what_does_not_fit_is_said_the_same():
    tool = {t["name"]: t["input_schema"] for t in tools.TOOLS}
    for name, given in [("build_model", {}), ("build_model", {"name": 5, "script": "x"}), ("build_model", {"name": "a", "script": "x", "pieces": 0}),
                        ("build_model", {"name": "a", "script": "x", "pieces": 1.5}), ("build_model", {"name": "a", "script": "x", "nope": 1, "more": 2}),
                        ("build_model", {"name": "a", "script": "x", "sliders": [{"key": "Bad Key", "label": "x", "value": 1}]}),
                        ("build_model", {"name": "a", "script": "x", "sliders": [{"key": "k", "label": "x", "value": None}]}),
                        ("build_model", {"name": "a", "script": "x", "sliders": [{"key": "k", "label": "x", "value": "a", "type": "choice", "choices": ["a"]}]}),
                        ("get_ready_to_print", {"printer": "x1", "material": "PLA", "goal": "strong"}), ("get_ready_to_print", {"printer": "h3c", "material": "PLA", "goal": "strong", "pull": [1, 2]}),
                        ("get_ready_to_print", {"printer": "h3c", "material": "PLA", "goal": "strong", "changes": {"other": {}}}),
                        ("plate", {"ops": [{}] * 101}), ("save_spool", {"count": 51}), ("set_sliders", {"values": [1]}), ("set_sliders", {"values": {"é": 1}}),
                        ("measure_model", {"slice_at_mm": True}), ("measure_model", {"slice_at_mm": 3}), ("printer", {"name": "a", "action": "melt"})]:
        said = []
        for go in (lambda: tools._fits(given, tool[name]), lambda: rust.ask("chat.fits", {"given": given, "schema": tool[name]})):
            try:
                go()
                said.append("")
            except ValueError as e:
                said.append(str(e))
        assert said[0] == said[1]


def test_a_script_is_built_changed_measured_and_opened_again(chats):
    kinds = [SLIDER, {"key": "word", "label": "Word", "type": "text", "value": "hi"}, {"key": "far", "label": "Far", "value": 3, "min": 1, "max": 4, "advanced": True},
             {"key": "way", "label": "Way", "type": "choice", "value": "up", "choices": ["up", "down"]}, {"key": "on", "label": "On", "type": "bool", "value": True}]
    got = chats.use("build_model", name="desk hook", script=HOOK, sliders=kinds)
    assert [b["type"] for b in got] == ["text", "image"] and got[0]["text"]["check"]["ready"]
    for on in (0, 1):
        im = Image.open(io.BytesIO(chats.file(on, "v1/views.png")))
        assert im.size == (960, 960)
    a, b = (np.asarray(Image.open(io.BytesIO(chats.file(on, "v1/views.png"))).convert("L"), float) for on in (0, 1))
    assert np.abs(a - b).mean() < 6 and (b[2:24, 8:200] < 90).sum() > 100, "the same views, with their labels"
    a, b = (trimesh.load(io.BytesIO(chats.file(on, "v1/model.stl")), file_type="stl") for on in (0, 1))
    assert np.allclose(a.bounds, b.bounds, atol=1e-3) and abs(a.volume - b.volume) < 0.1
    a, b = (trimesh.load(io.BytesIO(chats.file(on, "v1/model.glb")), file_type="glb").bounds for on in (0, 1))
    assert np.allclose(a, b, atol=1e-3)
    chats.use("set_sliders", values={"width": 33})
    chats.use("set_sliders", values={"width": 330})
    chats.use("set_sliders", values={"wide": 3, "also": 4})
    chats.use("set_sliders", values={"width": "wide"})
    chats.use("open_model")
    chats.use("open_model", source="version:1")
    chats.use("open_model", source="version:77")
    chats.use("open_model", source="design:nothing")
    chats.use("open_model", source="template:nothing")
    chats.use("measure_model")
    chats.use("measure_model", slice_at_mm=2)
    chats.use("compare_model", version=2)
    chats.use("compare_model", version=3)
    chats.use("resize_model", longest_mm=90)
    chats.use("resize_model", longest_mm=0.5)
    chats.use("set_sliders", values={"width": 20})
    chats.use("build_model", name="wrong", script="result = box(")
    chats.use("build_model", name="twice", script=HOOK, sliders=[SLIDER, SLIDER])
    chats.use("build_model", name="two bits", script="result = union(box(10,10,10), box(10,10,10).translate(40,0,0)).on_bed()")
    chats.use("get_ready_to_print", printer="a1", material="PLA", goal="everyday")
    chats.use("build_model", name="huge", script="result = box(300,20,20).on_bed()")
    chats.use("get_ready_to_print", printer="a1", material="PLA", goal="everyday")
    chats.use("nothing")
    for steps in ({"width": 21}, {"width": 22}, {"width": 23}):
        chats.use("open_model", source="version:1") if steps["width"] == 21 else None
        chats.both(lambda on, steps=steps: chats.work(on).by_hand(steps))
    chats.both(lambda on: chats.work(on).versions())
    chats.both(lambda on: prompt.facts(chats.work(on), [], "prints"))


def test_soft_shapes_ask_for_blender_and_run_in_sculta(chats, monkeypatch):
    monkeypatch.setenv("STUDIO3D_ENGINES", str(chats.tmp / "none"))
    chats.answer = lambda q: False                                       # so nothing is fetched
    chats.both(lambda on: asked(chats.work(on), "shape_model", {"engine": "blender", "name": "frog", "script": "pass"}))
    chats.both(lambda on: chats.work(on, may=lambda: frozenset({"chat"})).run("shape_model", {"engine": "blender", "name": "frog", "script": "pass"}))
    chats.use("shape_model", engine="sculta", name="frog", script="x", sliders=[{"key": "NO", "label": "x", "value": 1}])
    chats.use("modelling_guide", engine="blender")
    if not REAL:
        pytest.skip("give STUDIO3D_ENGINES to try the real Sculta")
    monkeypatch.setenv("STUDIO3D_ENGINES", REAL)
    chats.use("modelling_guide", engine="sculta")
    chats.use("modelling_guide", engine="sculta", topic="deform")
    chats.use("shape_model", engine="sculta", name="duck", script="_body = sphere(size) | scale(1.35, 1, 0.85)\nduck = _body | smooth_add(sphere(12), at=(18, 0, 24), k=8)",
              sliders=[{"key": "size", "label": "Size", "value": 20, "min": 10, "max": 30}])
    chats.use("set_sliders", values={"size": 25})
    chats.use("shape_model", engine="sculta", name="cut", script="a = load(\"current.stl\") - box(10, 100, 100)", change_current=True)
    chats.use("open_model")
    chats.use("save_template", name="No")
    chats.use("shape_model", engine="sculta", name="none", script="_a = box(1, 1, 1)")
    chats.use("shape_model", engine="sculta", name="wrong", script="a = nothing(1)")


def test_a_design_is_made_changed_and_kept(chats):
    chats.use("find_design", words="box with a lid")
    chats.use("find_design", id="lidded_box")
    chats.use("find_design", id="nothing")
    chats.use("use_design", id="name_keychain", settings={"text": "Bo", "base_color": "#ffffff", "ink_color": "#042f56"})
    chats.use("use_design", id="name_keychain", settings={"text": "Jo"})
    chats.use("set_sliders", values={"text": "Al"})
    chats.use("open_model", source="template:lidded_box")
    chats.use("open_model", source="design:lidded_box")
    a, b = chats.add("cat.png", picture(300, 200))
    chats.both(lambda on: chats.work(on).run("use_design", {"id": "lithophane", "settings": {"photo": (a, b)[on]}}))
    chats.both(lambda on: chats.work(on).run("use_design", {"id": "add_to_model", "settings": {"model": "current", "items": [
        {"kind": "picture", "picture": (a, b)[on], "side": "top", "width": 15}]}}))
    chats.use("save_template", name="My sign", blurb="for doors")
    chats.use("save_template", guide=True)
    chats.use("build_model", name="hook", script=HOOK, sliders=[SLIDER])
    chats.use("save_template", name="Hook", ask=["width"])
    chats.use("resize_model", longest_mm=80)
    chats.use("save_template", name="No")
    chats.use("my_library", keep="current", name="Big hook", collection="Hooks")
    chats.use("my_library", words="hook")
    chats.use("my_library", words="sofa")
    chats.use("my_library", id="nothing")


def picture(w, h, turn=None):
    im = Image.new("RGB", (w, h), "white")
    im.paste("#f4a62a", (w // 5, h // 5, w // 2, h // 2))
    b, more = io.BytesIO(), {}
    if turn:
        exif = Image.Exif()
        exif[0x0112] = turn
        more["exif"] = exif
    im.save(b, "JPEG" if turn else "PNG", **more)
    return b.getvalue()


@pytest.mark.parametrize("how", ["plain", "big", "turned", "mirrored", "clear", "gray", "gif", "webp"])
def test_a_photo_is_kept_upright_and_small(chats, how):
    if how in ("clear", "gray", "gif", "webp"):
        b = io.BytesIO()
        im = Image.open(io.BytesIO(picture(200, 100)))
        {"clear": im.convert("RGBA").point(lambda v: v // 2), "gray": im.convert("L"), "gif": im, "webp": im}[how].save(b, {"clear": "PNG", "gray": "PNG"}.get(how, how.upper()))
        data = b.getvalue()
    else:
        data = picture(*((3000, 1000) if how == "big" else (400, 200)), {"turned": 6, "mirrored": 5}.get(how))
    name = "cat.jpg" if how in ("turned", "mirrored") else f"Ca:t é.{how if how in ('gif', 'webp') else 'png'}"
    ids = chats.add(name, data)
    both = [np.asarray(Image.open(tools.attachment(chats.work(on).root, ids[on])), float) for on in (0, 1)]
    assert both[0].shape == both[1].shape and np.abs(both[0] - both[1]).mean() < 1.5
    chats.both(lambda on: tools.attach(chats.work(on).root, name, data))
    chats.both(lambda on: prompt.facts(chats.work(on), [ids[on]]))
    chats.both(lambda on: tools.attach(chats.work(on).root, name, b"no picture"))
    chats.both(lambda on: tools.attach(chats.work(on).root, "notes.txt", b"words"))


@pytest.mark.parametrize("size, turn, kind", [((400, 200), 1, "RGB"), ((401, 203), 6, "RGB"), ((3000, 1000), 8, "RGB"), ((120, 90), 3, "RGBA"), ((90, 64), 1, "L")])
def test_an_iphone_photo_is_kept_upright_and_small(chats, size, turn, kind):
    import pillow_heif
    pillow_heif.register_heif_opener()
    b, how = io.BytesIO(), Image.Exif()
    how[274] = turn
    Image.open(io.BytesIO(picture(*size))).convert(kind).save(b, "HEIF", quality=90, exif=how)
    ids = chats.add("IMG_1.HEIC", b.getvalue())
    both = [np.asarray(Image.open(tools.attachment(chats.work(on).root, ids[on])), float) for on in (0, 1)]
    assert both[0].shape == both[1].shape and np.abs(both[0] - both[1]).mean() < 2.5
    chats.both(lambda on: tools.attach(chats.work(on).root, "a.heic", b.getvalue()[:300]))
def test_a_small_file_that_claims_a_huge_picture_is_refused(chats):
    b = io.BytesIO()
    Image.new("1", (20_000, 10_000)).save(b, "PNG")
    said = chats.both(lambda on: tools.attach(chats.work(on).root, "huge.png", b.getvalue()))
    assert "too large" in str(said)


def test_a_file_is_opened_with_whose_it_is(chats):
    one = trimesh.creation.box((10, 20, 30))
    a, b = chats.add("from others.stl", one.export(file_type="stl"))
    chats.both(lambda on: chats.work(on).run("use_file", {"file": (a, b)[on]}))
    chats.both(lambda on: chats.work(on).run("use_file", {"file": (a, b)[on], "longest_mm": 60}))
    chats.use("use_file", file="../../etc/passwd")
    chats.use("use_file", file="0123456789ab")
    tiny = trimesh.creation.box((.01, .02, .03)).export(file_type="stl")
    a, b = chats.add("tiny.stl", tiny)
    chats.both(lambda on: chats.work(on).run("use_file", {"file": (a, b)[on]}))
    chats.both(lambda on: prompt.facts(chats.work(on), [(a, b)[on]], "file:from others.stl"))


@pytest.fixture
def meshy(monkeypatch):
    s = ThreadingHTTPServer(("127.0.0.1", 0), Fake)
    s.meshy, s.polls, s.glb = [], 0, broken_figure()
    threading.Thread(target=s.serve_forever, daemon=True).start()
    monkeypatch.setenv("STUDIO3D_MESHY_URL", f"http://127.0.0.1:{s.server_address[1]}")
    monkeypatch.setenv("STUDIO3D_MESHY_EVERY", "0.05")
    monkeypatch.setattr("studio3d.maker.meshy.wait.__defaults__", (lambda p: None, lambda: False, 60, 0.05))
    monkeypatch.setattr("studio3d.maker.meshy.wait_picture.__defaults__", (lambda: False, 60, 0.05))
    yield s
    s.shutdown()


def test_what_meshy_makes_is_asked_for_first(chats, meshy):
    chats.before = lambda: setattr(meshy, "polls", 0)
    chats.use("sculpt", words="an owl", longest_mm=60)
    chats.use("make_picture", words="an owl")
    for on in (0, 1):
        chats.side(on, lambda on: keys.save("meshy", MESHY_KEY))
    # the hole is closed in another way here than there, so sizes and weights are near, not equal
    chats.use("sculpt", 0.1, words="an owl", longest_mm=60)
    first, second = meshy.meshy
    assert first == second
    chats.use("sculpt", words="an owl", longest_mm=0.2)
    chats.use("sculpt", longest_mm=20)
    chats.use("make_picture", words="  ")
    chats.use("make_picture", words="an owl")
    assert meshy.meshy[2] == meshy.meshy[3]
    pics = [chats.file(on, "pictures.txt").decode().strip() for on in (0, 1)]
    chats.both(lambda on: [asked(chats.work(on), "make_picture", {"words": "a wider owl", "start": pics[on]}), asked(chats.work(on), "sculpt", {"attachment": pics[on], "longest_mm": 40})])
    a, b = chats.add("mine.png", picture(90, 90))
    chats.both(lambda on: [asked(chats.work(on), "make_picture", {"words": "a wider owl", "start": (a, b)[on]}), asked(chats.work(on), "sculpt", {"attachment": (a, b)[on], "longest_mm": 40})])
    chats.answer = lambda q: False
    chats.use("sculpt", words="a cat", longest_mm=60)
    assert len(meshy.meshy) == 4


def asked(w, name, args):
    with pytest.raises(asks.NeedsYes) as e:
        w.run(name, args)
    return {k: v for k, v in e.value.ask.items() if k != "what"}         # it names the picture, which has a number of its own here


@pytest.mark.parametrize("name, args", [("sculpt", {"words": "an owl", "longest_mm": 60}), ("make_picture", {"words": "an owl"})])
def test_an_update_waits_until_a_paid_order_is_written_down(tmp_path, monkeypatch, meshy, name, args):
    from studio3d.app.features import updates
    from studio3d.app.server import Workspace
    main, seen = Workspace(str(tmp_path / "out")), []
    keys.save("meshy", MESHY_KEY)
    post = Fake.do_POST
    monkeypatch.setattr(Fake, "do_POST", lambda self: (seen.append(updates.waiting_for(main)), post(self)))
    w = tools.Work(str(tmp_path / "chats"), "c", main.out, wait_for_yes=False, may_spend=lambda: True)
    w.run(name, args)
    assert seen == ["Meshy to take an order"]
    updates._hold(True)
    try:
        with pytest.raises(RuntimeError, match="nothing was sent"):
            w.run(name, args)
        assert len(meshy.meshy) == 1
    finally:
        updates._hold(False)
    for _ in range(80):
        if updates.waiting_for(main) is None:
            break
        time.sleep(.1)
    assert updates.waiting_for(main) is None


def test_meshys_other_tools_and_blender(chats, monkeypatch):
    from studio3d.maker import extras
    import socket
    import subprocess
    with socket.create_server(("127.0.0.1", 0)) as s:
        port = s.getsockname()[1]
    p = subprocess.Popen([sys.executable, os.path.join(HERE, "fakes", "meshy_mcp.py"), str(port), "json"])
    for _ in range(100):
        try:
            socket.create_connection(("127.0.0.1", port), 1).close()
            break
        except OSError:
            time.sleep(.1)
    chats.use("extra_tools", service="meshy")
    chats.use("use_extra", service="meshy", tool="remesh_model", inputs={"id": "7"})
    monkeypatch.setenv("STUDIO3D_MESHY_MCP_URL", f"http://127.0.0.1:{port}/mcp")
    monkeypatch.setenv("MESHY_API_KEY", "msy_right")
    try:
        chats.use("extra_tools", service="meshy")
        chats.use("use_extra", service="meshy", tool="remesh_model", inputs={"id": "héart 7", "more": [1, {"b": 2, "a": None}]})
        chats.use("use_extra", service="meshy", tool="brand_new_paid_tool", inputs={})
        monkeypatch.setenv("STUDIO3D_BLENDER_MCP", json.dumps([sys.executable, os.path.join(HERE, "fakes", "blender_mcp.py")]))
        chats.both(lambda on: bool(keys.set_blender(True)))
        chats.use("extra_tools", service="blender")
        chats.use("use_extra", service="blender", tool="get_addon_status", inputs={})
        chats.both(lambda on: chats.work(on, may=lambda: frozenset()).run("use_extra", {"service": "blender", "tool": "get_addon_status", "inputs": {}}))
    finally:
        for on in (0, 1):
            chats.side(on, lambda on: extras.close())
        p.kill()
        p.wait()


def test_printing_plates_settings_and_filament(chats):
    chats.use("build_model", name="cup", script="result = box(20, 20, 10).on_bed()")
    got = chats.use("get_ready_to_print", printer="h3c", material="PETG", goal="strong", pull=[0, 0, 1])
    job = got[0]["text"]["job"]
    chats.use("my_prints")
    chats.use("my_prints", job=job)
    chats.use("my_prints", job="nothing")
    chats.use("change_print", job=job, name="Blue cup", note="for tea")
    chats.use("change_print", job=job, name=" ")
    chats.use("change_print", job=job, goal="fine", changes={"process": {"wall_loops": 5}})
    chats.use("change_print", job=job, material="PLA", brand="SUNLU")
    chats.use("change_print", job=job, new_shape=True, reset=True)
    chats.use("change_print", job=job, changes={"process": {"nothing": 5}})
    for at in ("prints", f"print:{job}", "print:nothing", "design:lidded_box", "design:x", "file:none.stl", "spool:7", "spool:[x]", "other", 5):
        chats.both(lambda on, at=at: prompt.facts(chats.work(on), [], at))
    chats.use("ask_to_print", job=job, printer="Nobody")
    chats.use("ask_to_print", job="../x", printer="Nobody")
    chats.use("ask_to_print", job=job, printer="Nobody", unit=1)
    chats.use("my_printers")
    chats.use("printer", name="Nobody", action="status")
    chats.use("print_settings", printer="h3c", material="PLA", goal="everyday")
    chats.use("print_settings", printer="h3c", material="PLA", goal="everyday", search="fan", kind="filament")
    chats.use("print_settings", printer="h3c", material="PLA", goal="everyday", changes={"process": {"wall_loops": 40}})
    chats.use("print_settings", printer="h3c", material="PLA", goal="everyday", changes={"process": {"wall_loops": 4}})
    chats.use("saved_settings", action="save", name="Mine", printer="h3c", material="PLA", changes={"process": {"wall_loops": 4}})
    chats.use("saved_settings", action="save", name="Mine")
    chats.use("saved_settings", action="list")
    chats.use("saved_settings", action="undo", name="Mine")
    chats.use("save_spool", material="PLA", color="#ff0000", brand="SUNLU", name="Red", left_g=400)
    chats.use("save_spool", spool="1", notes="nice")
    chats.use("save_spool", spool="99", notes="nice")
    chats.use("log_spool", spool="1", event="used", grams=20)
    chats.use("log_spool", spool="1", event="used")
    chats.use("log_spool", spool="1", event="weighed", left_g=300)
    chats.use("my_filament", need_g=100)
    chats.use("filament_advice")
    chats.use("filament_advice", mix=["PLA"])
    chats.use("look_up", question="how much clearance for a lid?")
    chats.use("find_models", words="https://makerworld.com/en/models/123-dock")
    chats.use("find_models", words="hook")
    chats.use("get_model", link="https://makerworld.com/en/models/123-dock")
    chats.use("get_model")
    chats.both(lambda on: chats.work(on, may=lambda: frozenset({"chat"})).run("printer", {"name": "a", "action": "pause"}))
    chats.both(lambda on: chats.work(on, may=lambda: frozenset({"chat"})).run("save_spool", {"material": "PLA"}))


def test_a_plate_is_filled_painted_and_made_ready(chats):
    chats.use("build_model", name="cup", script="result = box(20, 20, 10).on_bed()")
    ids = []

    def fill(on):
        r = chats.work(on).run("plate", {"source": "current", "ops": [{"do": "paint", "color": "#042f56", "where": {"side": "top"}}, {"do": "copy", "count": 2}]})
        ids.append(json.loads(r[0]["text"])["id"])
        return len(r)

    def said(on):
        r = json.loads(chats.work(on).run("plate", {"id": ids[on]})[0]["text"])
        return {k: v for k, v in r.items() if k in ("name", "printer", "problems", "colors")} | {"objects": len(r["objects"])}
    chats.m.setattr(chats, "tidy", lambda x, on, was=chats.tidy: was(x, on) if not isinstance(x, dict) or "plate" not in x else {k: was(v, on) for k, v in x.items() if k != "plate"})
    for on in (0, 1):
        chats.side(on, fill)
    chats.both(said)
    chats.both(lambda on: json.loads(chats.work(on).run("plate_ready", {"id": ids[on]})[0]["text"]))
    chats.use("plate", id="nothing")
    chats.use("plate", id="a", source="current")


def test_each_part_of_a_call_is_kept_for_a_restart(tmp_path):
    r = room.Room(str(tmp_path / "out"))
    chat = r.new()
    ev = list(chat.run("t1", "build_model", {"name": "peg", "script": "result = box(9, 9, 9)"}))
    assert ev[-1]["type"] == "result" and not ev[-1]["error"] and ev[-1]["content"][1]["url"].startswith("/api/maker/file?chat=")
    assert all(e["call"] == "t1" for e in ev[:-1]) and [e["type"] for e in chat.events()] == ["model"]
    assert list(chat.again("t1"))[-1]["content"] == ev[-1]["content"]
    assert "before this began" in list(chat.again("t2"))[-1]["content"][0]["text"]
    slow, then = chat.run("t3", "build_model", {"name": "slow", "script": "for i in range(10**8):\n    x = i\nresult = box(9, 9, 9)"}), []
    assert next(slow)["type"] == "working"
    with pytest.raises(ValueError, match="still working"):
        chat.adjust({"x": 1})
    waits = threading.Thread(target=lambda: then.extend(chat.run("t4", "resize_model", {"longest_mm": 20})))
    waits.start()
    time.sleep(.3)
    chat.stop()
    waits.join()
    list(slow)
    assert "pressed stop" in then[-1]["content"][0]["text"]
    assert not list(chat.run("t5", "resize_model", {"longest_mm": 20}))[-1]["error"], "a stop is only for what was asked before it"
    with pytest.raises(ValueError):
        list(chat.run("../x", "resize_model", {}))


def test_rust_and_python_take_turns(tmp_path):
    from studio3d.app.server import Workspace
    main, other = Workspace(str(tmp_path / "out")), rust.Turn(rust.WORK)
    w = tools.Work(str(tmp_path / "chats"), "c", main.out, wait_for_yes=False)
    done = []
    with main.lock:
        assert main.lock.locked() and other.locked() and not other.acquire(blocking=False) and not other.acquire(timeout=.1)
        t = threading.Thread(target=lambda: done.append(w.run("use_design", {"id": "lidded_box", "settings": {}})))
        t.start()
        t.join(1)
        assert not done
    t.join(60)
    assert done and not main.lock.locked() and other.acquire(blocking=False)
    other.release()


def test_what_claude_sees_in_the_camera(monkeypatch):
    for said in ('{"plate": "on", "empty": "yes", "why": "clean"}', 'Well: {"plate": "missing", "empty": "no", "why": " bare \\n bed "} ok', '{"plate": 3}', "", "{", "} {", "[1]", '{"plate": "on", "empty": "no", "why": null}', '{"plate":"on","empty":"yes","why":"' + "é" * 300 + '"}'):
        assert look.read(said) == rust.ask("chat.look_read", {"said": said}), said
    with pytest.raises(ValueError, match="Claude key"):
        look.plate(b"x")


def test_a_question_is_named_the_same(chats):
    assert asks.digest("a", None, {"b": [1, 2.5], "a": "é"}) == hashlib.sha256(json.dumps(("a", None, {"b": [1, 2.5], "a": "é"}), sort_keys=True).encode()).hexdigest()
    assert shop.needs("printer", {"action": "camera"}) == "prints"
