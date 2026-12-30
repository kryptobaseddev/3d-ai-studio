"""The exact engine (harness/engine) must make what the older triangle engine makes, and more."""
import json
import os

import pytest

from studio3d import native, templates as X
from studio3d.templates import recipe as R
from studio3d.tools import core, shapes as S

pytestmark = pytest.mark.skipif(not native.has("recipe"), reason="the Rust part is not installed (bin/build-native)")


def one(shape, **values):
    return R.build({"parts": [{"shape": shape}]}, values)


def same(recipe, values, within=.005, off=.05):
    old, new = R.by_triangles(recipe, values), R.build(recipe, values)
    assert new.step, "the older engine made it"
    parts = [p for p in old.parts if not p.solid.is_empty()]
    assert [(p.name, p.color, p.piece) for p in parts] == [(p.name, p.color, p.piece) for p in new.parts]
    assert (old.notes, old.warnings) == (new.notes, new.warnings)
    for a, b in zip(parts, new.parts):
        assert b.solid.volume() == pytest.approx(a.solid.volume(), rel=within)
        assert b.solid.bounding_box() == pytest.approx(a.solid.bounding_box(), abs=off)


def shipped(tid):
    with open(os.path.join(X.SHIPPED, tid, "template.json"), encoding="utf-8") as f:
        return json.load(f)


@pytest.mark.parametrize("tid", sorted(os.listdir(X.SHIPPED)))
def test_shipped_templates_come_out_the_same(tid):
    t = X.tool(tid)
    for more in ({}, {p.name: "AB 8" for p in t.params if p.type == "text"}):
        same(shipped(tid)["recipe"], core.read_params(t, more))


@pytest.mark.parametrize("kind", sorted(S.SHAPES))
def test_every_outline(kind):
    for edge in (0, .8):
        same({"parts": [{"shape": {"op": "plate", "kind": kind, "width": 60, "height": 4, "edge": edge}}]}, {}, .013)


@pytest.mark.parametrize("font", sorted(S.FONTS))
def test_every_lettering(font):
    same({"parts": [{"shape": {"op": "text", "text": "Ada & Zoë 8", "size": 10, "height": 1, "font": font}}]}, {}, .005)


def test_new_shapes_need_the_exact_engine(monkeypatch):
    box = {"op": "box", "size": [40, 30, 20]}
    full = 24000
    assert one({"op": "round", "from": box, "by": 3}).parts[0].solid.volume() == pytest.approx(23253, rel=.01)
    assert one({"op": "bevel", "from": box, "by": 2, "edges": "top"}).parts[0].solid.volume() < full
    assert one({"op": "hollow", "from": box, "wall": 2}).parts[0].solid.volume() == pytest.approx(full - 36 * 26 * 18, rel=.001)
    with pytest.raises(R.RecipeError):
        one({"op": "round", "from": box, "by": 40})
    monkeypatch.setenv("STUDIO3D_NATIVE", "0")
    with pytest.raises(R.RecipeError, match="build-native"):
        one({"op": "hollow", "from": box, "wall": 2})


def test_what_it_cannot_make_goes_to_the_older_engine():
    balls = {"op": "hull", "of": [{"op": "ball", "width": 10}, {"op": "ball", "width": 6, "at": [20, 0, 0]}]}
    b = one(balls)
    assert b.step is None and b.parts[0].solid.volume() > 500


def test_a_remembered_shape_is_never_the_wrong_one():
    lid = {"op": "plate", "kind": "heart", "width": "w", "height": 4, "edge": .8}
    wide = [S.size(one(lid, w=w).parts[0].solid)[0] for w in (30, 50, 30, 40)]
    assert wide == pytest.approx([30, 50, 30, 40], abs=.05)


def test_too_much_work_stops_in_time(monkeypatch):
    monkeypatch.setattr(R, "MAX_SECONDS", 1)
    grid = {"op": "cut", "from": {"op": "box", "size": [400, 400, 4]}, "take": [
        {"op": "thread", "width": "4+i/100", "pitch": 1, "height": 60, "repeat": 400, "at": ["(i%20)*19-180", "floor(i/20)*19-180", -5]}]}
    import time
    start = time.monotonic()
    problem, _ = native.call("recipe", json.dumps({"parts": [{"shape": grid}]}), "{}", os.path.dirname(S.font_file("bold")), .01, 1.0, 400_000)
    assert "too much work" in problem and time.monotonic() - start < 5


def test_step_file_is_written_and_goes_away(tmp_path):
    r = core.make("wall-hook", {}, out=str(tmp_path))
    path = core.file_path(str(tmp_path), r["name"], r["files"]["step"])
    with open(path) as f:
        text = f.read()
    assert text.startswith("ISO-10303-21") and "ADVANCED_FACE" in text and "MANIFOLD_SOLID_BREP" in text
    r = core.make("wall-hook", {}, out=str(tmp_path), look=True)
    assert r["files"]["step"] == "model.step"
