"""Words and pictures on a finished model: where they land, what they are joined to, and the same answer from Rust and Python."""
import json
import os

import numpy as np
import pytest
import trimesh
from PIL import Image, ImageDraw

from studio3d import native, origin
from studio3d.tools import core, onto, shapes as S
from test_native import lumpy, blocky

needs_rust = pytest.mark.skipif(not native.on(), reason="the Rust part is not installed (bin/build-native)")


@pytest.fixture
def files(tmp_path):
    S.to_trimesh(S.box(80, 30, 40)).export(tmp_path / "box.stl")
    S.to_trimesh(S.cyl(70, 90)).export(tmp_path / "post.stl")
    S.to_trimesh(S.cyl(80, 90) - S.cyl(74, 90, z=3)).export(tmp_path / "mug.stl")
    im = Image.new("RGB", (400, 300), "white")
    d = ImageDraw.Draw(im)
    d.ellipse((60, 40, 340, 260), fill="black")
    d.ellipse((140, 90, 260, 210), fill="white")
    im.save(tmp_path / "ring.png")
    (tmp_path / "logo.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg"><rect width="40" height="20"/></svg>')
    return lambda n: str(tmp_path / n)


def made(files, model, *items, **more):
    return core.build("add_to_model", {"model": files(model), "items": list(items), **more})[2]


def on_model(b):
    """The first item's corners, measured from the middle of the model."""
    box = np.array(b.parts[0].solid.bounding_box())
    return S.to_trimesh(b.parts[1].solid).vertices - [(box[0] + box[3]) / 2, (box[1] + box[4]) / 2, box[2]]


def volume(b):
    return sum(p.solid.volume() for p in b.parts)


def test_raised_cut_and_level_on_a_flat_side(files):
    bare = volume(made(files, "box.stl"))
    ink = S.text("Hi", 10, "bold").area()
    x = {"text": "Hi", "side": "front", "depth": 1.5}
    up, cut, level = (made(files, "box.stl", {**x, "style": s}) for s in onto.STYLES)
    assert volume(up) - bare == pytest.approx(ink * 1.5, rel=.01)
    assert volume(cut) - bare == pytest.approx(-ink * 1.5, rel=.01) and len(cut.parts) == 1
    assert volume(level) == pytest.approx(bare, rel=1e-4) and len(level.parts) == 2
    body, ink = (p.solid.bounding_box() for p in up.parts)
    assert body[1] - ink[1] == pytest.approx(1.5, abs=.01)          # stands off the front
    assert not (up.warnings or cut.warnings or level.warnings)


def test_the_same_color_becomes_one_solid(files):
    b = made(files, "box.stl", {"text": "HI", "color": "#112233"}, base_color="#112233")
    assert len(b.parts) == 1 and len(b.parts[0].solid.decompose()) == 1


def test_words_go_round_a_post(files):
    b = made(files, "post.stl", {"text": "all the way round it", "size": 12})
    v = on_model(b)
    r = np.hypot(v[:, 0], v[:, 1])
    assert r.max() == pytest.approx(36, abs=.1) and r.min() > 34.9
    assert v[:, 1].max() > 20                                       # some of it is round the back
    flat = onto._words("all the way round it", "bold").scale((1.2, 1.2)).area()
    assert b.parts[1].solid.volume() == pytest.approx(flat * (36 ** 2 - 35 ** 2) / 2 / 35, rel=.03)      # not stretched


def test_the_inside_of_a_mug_is_a_surface_too(files):
    b = made(files, "mug.stl", {"text": "in", "at": [0, 37, 50], "out": [0, -1, 0]})
    v = on_model(b)
    assert np.hypot(v[:, 0], v[:, 1]).max() < 37.1 and v[:, 1].min() > 30


def test_top_reads_away_from_you_and_walls_read_upright():
    assert np.allclose(onto.frame([0, 0, 1], 0), np.eye(3))
    assert np.allclose(onto.frame([0, -1, 0], 0), np.column_stack([[1, 0, 0], [0, 0, 1], [0, -1, 0]]))
    assert np.allclose(onto.frame([0, 0, 1], 90)[:, 0], [0, 1, 0])
    for o in np.random.default_rng(1).normal(size=(50, 3)):
        assert np.linalg.det(onto.frame(o, 33)) == pytest.approx(1)


def test_pictures(files):
    ring = {"picture": files("ring.png"), "side": "top", "size": 28}
    a = made(files, "box.stl", ring).parts[1].solid
    assert S.size(a)[0] == pytest.approx(28, abs=.1) and a.genus() == 1
    shape = made(files, "box.stl", {**ring, "look": "shape"}).parts[1].solid
    assert shape.volume() > a.volume() * 1.1
    b = made(files, "box.stl", {**ring, "look": "relief", "depth": 2}).parts[1].solid
    assert S.size(b)[2] == pytest.approx(2, abs=.05)
    c = made(files, "box.stl", {**ring, "look": "relief", "style": "cut", "depth": 2})
    bare = volume(made(files, "box.stl"))
    assert bare * .97 < volume(c) < bare * .999
    assert S.size(made(files, "box.stl", {"picture": files("logo.svg"), "side": "top", "size": 20}).parts[1].solid)[1] == pytest.approx(10, abs=.1)


@pytest.mark.parametrize("item, says", [
    ({"text": ""}, "type some words"), ({"text": "a", "size": 9999}, "size"), ({"text": "a", "look": "relief"}, "look"),
    ({"text": "a", "at": [0, 0]}, "three numbers"), ({"text": "a", "at": [0, 0, 1], "out": [0, 0, 0]}, "direction"),
    ({"text": "a", "side": "front", "across": 500}, "no model at that place"), ({"text": "a", "font": "../x"}, "font"), ("a", "not an item")])
def test_mistakes_are_said_plainly(files, item, says):
    with pytest.raises(ValueError, match=says):
        made(files, "box.stl", item)


def test_warnings(files):
    said = lambda *a, **k: " ".join(made(files, *a, **k).warnings)
    assert "hangs past" in said("box.stl", {"text": "Hello", "across": 35})
    assert "all the way through" in said("mug.stl", {"text": "Hi", "style": "cut", "depth": 4})
    assert "Very little is left" in said("mug.stl", {"text": "Hi", "style": "cut", "depth": 2.8})
    assert "too thin" in said("box.stl", {"text": "Hello", "size": 2, "font": "elegant"})


def test_the_editor_sees_every_item_even_when_one_is_wrong(files):
    r = onto.look(files("box.stl"), [{"text": "a"}, {"text": ""}, {"text": "b", "style": "cut", "side": "top"}])
    assert "error" in r["items"][1] and set(r["shapes"]) == {"item-0", "item-2", "model"}
    assert np.allclose(r["items"][0]["at"], [0, -15, 20]) and len(r["items"][0]["outline"]) == 65
    r = onto.look(files("box.stl"), [{"text": "b", "style": "cut", "side": "top"}], moving=True)
    assert set(r["shapes"]) == {"item-0"}


@needs_rust
@pytest.mark.parametrize("seed", range(8))
def test_rust_and_python_lay_alike(tmp_path, monkeypatch, seed):
    m = lumpy(seed) if seed % 2 else blocky(seed)
    m.export(tmp_path / "m.stl")
    rng = np.random.default_rng(seed)
    model = onto.Model(str(tmp_path / "m.stl"))
    size = float(min(model.size)) / 2
    p = rng.uniform(-size / 2, size / 2, (400, 3)) * (1, .4, .02)
    for i in rng.integers(0, len(model.f), 6):
        at, n = model.mid[i], model.n[i]
        R = onto.frame(model.facing(at, n, size / 4), rng.uniform(-90, 90))
        a = onto.lay(model, at, R[:, 2], R[:, 1], p)
        monkeypatch.setenv("STUDIO3D_NATIVE", "0")
        b = onto.lay(model, at, R[:, 2], R[:, 1], p)
        monkeypatch.delenv("STUDIO3D_NATIVE")
        # a line that grazes an edge may go either way
        assert (a[1] != b[1]).mean() < .02
        both = a[1] & b[1]
        assert (np.linalg.norm(a[0] - b[0], axis=1)[both] > .01).mean() < .03


@pytest.mark.parametrize("seed", range(6))
def test_any_place_on_a_rough_model_gives_a_sound_solid(tmp_path, seed):
    m = lumpy(seed) if seed % 2 else blocky(seed)
    m.export(tmp_path / "m.stl")
    model = onto.opened(str(tmp_path / "m.stl"))
    rng = np.random.default_rng(seed)
    for i in rng.integers(0, len(model.f), 4):
        x = {"text": "Ab", "at": model.mid[i].tolist(), "out": model.n[i].tolist(), "size": float(min(model.size)) / 5, "turn": float(rng.uniform(-180, 180)),
             "style": onto.STYLES[i % 3], "depth": .8}
        b = core.build("add_to_model", {"model": str(tmp_path / "m.stl"), "items": [x]})[2]
        assert all(S.to_trimesh(p.solid).is_watertight for p in b.parts)
        change = volume(b) - model.solid.volume()
        assert {"raised": change > 0, "cut": change < 0, "level": abs(change) < 1e-3 * model.solid.volume()}[x["style"]], (x, change)


# ---- in the app and for agents

@pytest.fixture
def app(tmp_path, files, monkeypatch):
    """The app with a mug in it, ready to print. Slicing is left out."""
    from studio3d.app.server import Workspace
    from studio3d.easy import pipeline
    monkeypatch.setattr(pipeline, "slice_job", lambda *a: {"sliced": False, "reason": "no slicer in tests"})
    ws = Workspace(str(tmp_path / "out"), str(tmp_path))
    for n in ("mug.stl", "ring.png"):
        os.link(files(n), os.path.join(ws.uploads, n))
    pipeline.prepare(os.path.join(ws.uploads, "mug.stl"), "a1", "PETG", "strong", out=ws.out, fins=False, brand="SUNLU")
    return ws


def ask(ws, path, body=None, **query):
    from studio3d.app.web import Request
    way = "POST" if body is not None else "GET"
    r = Request(method=way, path=path, query=query, headers={}, body=json.dumps(body or {}).encode(), person="me", app=ws)
    return next(h for f in ws.features if (h := f.find(way, path)))(r)


def opened_pack(raw):
    n = int.from_bytes(raw[:4], "little")
    head = json.loads(raw[4:4 + n])
    shapes = {k: (np.frombuffer(raw, "<f4", v * 3, 4 + n + a).reshape(-1, 3), np.frombuffer(raw, "<u4", f * 3, 4 + n + b).reshape(-1, 3))
              for k, (a, v, b, f) in head["shapes"].items()}
    return head, shapes


def test_add_to_a_print_and_take_it_off_again(app):
    now = ask(app, "/api/add/open", {"from": "print:mug"})
    assert now["items"] == [] and now["size_mm"] == [80, 80, 90] and now["name"] == "mug"
    _, shapes = opened_pack(ask(app, "/api/add/model", base=now["base"]).body)
    assert trimesh.Trimesh(*shapes["model"], process=False).is_watertight
    items = [{"text": "Mia", "size": 14, "depth": 2}, {"picture": "ring.png", "side": "back", "size": 20, "style": "cut"}]
    head, shapes = opened_pack(ask(app, "/api/add/look", {"base": now["base"], "items": items}).body)
    assert set(shapes) == {"model", "item-0", "item-1"} and len(head["items"]) == 2
    r = ask(app, "/api/add/done", {"from": "print:mug", "base": now["base"], "items": items, "color": "#8ecae6"})
    assert r["job"] == "mug"
    plan = json.load(open(os.path.join(app.out, "mug", "plan.json")))
    assert (plan["name"], plan["printer"], plan["material"], plan["goal"], plan["asked"]["brand"]) == ("mug", "A1", "PETG", "strong", "SUNLU")
    assert not plan["issues"] and trimesh.load(os.path.join(app.out, "mug", "print.stl")).body_count == 1

    made = origin.of_print(os.path.join(app.out, "mug"))
    assert made["design"]["tool"] == "add_to_model" and not origin.adjustable(made) and origin.base(made) is None
    again = ask(app, "/api/add/open", {"from": "print:mug"})
    assert again["base"] == now["base"] and [x.get("text") or x["picture"] for x in again["items"]] == ["Mia", "ring.png"]
    ask(app, "/api/add/done", {"from": "print:mug", "base": now["base"], "items": []})
    assert trimesh.load(os.path.join(app.out, "mug", "print.stl")).volume == pytest.approx(trimesh.load(os.path.join(app.uploads, "mug.stl")).volume, rel=1e-4)
    assert origin.of_print(os.path.join(app.out, "mug")) is None


def test_a_file_becomes_a_new_file_and_the_first_one_stays(app):
    was = open(os.path.join(app.uploads, "mug.stl"), "rb").read()
    base = ask(app, "/api/add/open", {"from": "file:mug.stl"})["base"]
    d = {"from": "file:mug.stl", "base": base, "items": [{"text": "A"}], "color": "#8ecae6"}
    assert [ask(app, "/api/add/done", d)["upload"] for _ in "ab"] == ["mug-2.stl", "mug-3.stl"]
    assert open(os.path.join(app.uploads, "mug.stl"), "rb").read() == was
    os.remove(os.path.join(app.uploads, "mug.stl"))                    # what was added to it doesn't need it any more
    assert ask(app, "/api/add/open", {"from": "file:mug-2.stl"})["items"][0]["text"] == "A"


def test_the_plate_gets_a_new_file_with_every_color_and_the_print_stays(app):
    base = ask(app, "/api/add/open", {"from": "print:mug"})["base"]
    was = os.stat(os.path.join(app.out, "mug", "print.stl")).st_mtime_ns
    r = ask(app, "/api/add/done", {"from": "print:mug", "base": base, "items": [{"text": "A", "color": "#023047"}], "color": "#8ecae6", "new_file": True})
    assert "job" not in r and os.stat(os.path.join(app.out, "mug", "print.stl")).st_mtime_ns == was
    parts = json.load(open(os.path.join(app.out, "_tools", r["made"], "design.json")))["parts"]
    assert [p["color"] for p in parts] == ["#8ecae6", "#023047"]


def test_settings_of_the_model_underneath_are_not_lost(app):
    r = core.make("spacer", {}, out=os.path.join(app.out, "_tools"))
    up = core.hand_over(r["dir"], app.uploads)
    base = ask(app, "/api/add/open", {"from": f"file:{up}"})["base"]
    new = ask(app, "/api/add/done", {"from": f"file:{up}", "base": base, "items": [{"text": "A", "size": 3, "side": "front"}], "color": "#8ecae6"})["upload"]
    made = origin.of(os.path.join(app.uploads, new))
    assert origin.base(made)["design"]["tool"] == "spacer" and origin.adjustable(made)


@pytest.mark.parametrize("base", ["../mug.stl", "/etc/passwd", "0" * 24 + ".stl", None])
def test_only_kept_models_can_be_named(app, base):
    with pytest.raises(FileNotFoundError):
        ask(app, "/api/add/look", {"base": base, "items": []})


def test_a_picture_is_only_ever_read_from_the_app(app, files):
    base = ask(app, "/api/add/open", {"from": "file:mug.stl"})["base"]
    with pytest.raises(FileNotFoundError):
        ask(app, "/api/add/look", {"base": base, "items": [{"picture": files("logo.svg")}]})
    with pytest.raises(FileNotFoundError):
        ask(app, "/api/tools/make", {"tool": "add_to_model", "params": {"model": "mug.stl", "items": [{"picture": files("logo.svg")}]}})


def test_agents(app):
    from studio3d.app.agents import Call
    use = lambda **d: app.agents.call("model_add", d, Call(app, "test"))
    text = lambda r: json.loads(r[0]["text"])
    r = use(model="file:mug.stl", items=[{"text": "Hi"}])
    assert text(r)["file"] == "mug-2.stl" and r[1]["mimeType"] == "image/png"
    r = use(model="print:mug", items=[{"text": "Hi"}])
    assert text(r)["job"] == "mug" and len(r) == 3
    use(model="print:mug", items=[{"picture": "ring.png", "side": "back"}])
    assert len(text(use(model="print:mug"))["items"]) == 2
    use(model="print:mug", items=[], replace=True)
    assert text(use(model="print:mug"))["items"] == []
    with pytest.raises(ValueError, match="not a path"):
        use(model="print:mug", items=[{"picture": "/etc/x.png"}])


def test_the_chat_can_add_move_and_keep_the_model_apart(app, tmp_path):
    from studio3d.maker import tools
    w = tools.Work(os.path.join(app.out, "_maker"), "abc", app.out)
    w.open("file:mug.stl")
    w.run("use_design", {"id": "add_to_model", "settings": {"model": "current", "items": [{"text": "Mia"}]}})
    once = w.info()["design"]["params"]
    w.run("use_design", {"id": "add_to_model", "settings": {"items": [{"text": "Mia", "up": 10}, {"text": "2", "side": "back"}]}})
    twice = w.info()["design"]["params"]
    assert twice["model"] == once["model"] and [x["up"] for x in twice["items"]] == [10, 0]
