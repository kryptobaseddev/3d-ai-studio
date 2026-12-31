"""Template recipes the exact engine can't build: the Rust version (rust/tools/src/older.rs) must make what the Python one makes."""
import json
import os

import pytest

from studio3d import native, templates as X
from studio3d.templates import recipe as R

pytestmark = pytest.mark.skipif(not native.has("recipe_older"), reason="the Rust part is not installed (bin/build-native)")
BOX = {"op": "box", "size": [20, 12, 6]}
SHAPES = {
    "box": BOX, "box corner": {**BOX, "corner": 3}, "box edge": {**BOX, "corner": 2, "edge": 1}, "big corner": {**BOX, "corner": 99},
    "cylinder": {"op": "cylinder", "width": 20, "height": "w / 4"}, "cone": {"op": "cylinder", "width": 20, "height": 9, "top": 4},
    "point": {"op": "cylinder", "width": 20, "height": 9, "top": 0}, "ball": {"op": "ball", "width": 15},
    "tube": {"op": "tube", "width": 20, "hole": 12, "height": 5}, "prism": {"op": "prism", "sides": 6, "width": 14, "height": 5},
    "plate": {"op": "plate", "width": 40, "height": 3}, "heart": {"op": "plate", "kind": "heart", "width": 40, "height": 3, "edge": .8},
    "deep plate": {"op": "plate", "kind": "circle", "width": 40, "depth": 20, "height": 3},
    "kind of a setting": {"op": "plate", "kind": "{kind}", "width": 30, "depth": 25, "height": 3},
    "text": {"op": "text", "text": "Hi {name}", "size": 9, "height": 2}, "small text": {"op": "text", "text": "Much too long|two", "size": 9, "height": 2,
             "font": "rounded", "max_width": 30, "max_height": 12}, "no text": {"op": "join", "of": [BOX, {"op": "text", "text": " ", "size": 9, "height": 2}]},
    "outline": {"op": "outline", "points": [[0, 0], [30, 0], [30, 9], [12, 9], [12, 25], [0, 25]], "height": 4, "round": 2, "edge": .5},
    "turned": {"op": "turned", "points": [[0, 0], [10, 0], [6, 8], [9, 20], [0, 20]]},
    "thread": {"op": "thread", "width": 20, "pitch": 3, "height": 12},
    "cut": {"op": "cut", "from": BOX, "take": [{"op": "cylinder", "width": 5, "height": 20, "at": ["i * 6 - 6", 0, -5], "repeat": 3}]},
    "overlap": {"op": "overlap", "of": [BOX, {"op": "ball", "width": 15}]},
    "hull": {"op": "hull", "of": [{"op": "ball", "width": 10}, {"op": "ball", "width": 6, "at": [20, 0, 0]}]},
    "moved": {**BOX, "size_by": 1.5, "mirror": "x", "turn": [10, 20, "w"], "at": [5, 6, 7]},
    "counter": {**BOX, "repeat": 3, "as": "row", "at": [0, "row * 15", 0], "turn": [0, 0, "row * 10"]},
    "in a counter": {"op": "join", "repeat": 2, "as": "a", "at": ["a * 50", 0, 0], "of": [{**BOX, "repeat": 2, "as": "b", "at": [0, "b * 20 + a", 0]}]},
    "left out": {"op": "join", "of": [BOX, {**BOX, "at": [0, 0, 9], "if": "w > 100"}, {**BOX, "at": [0, 0, 20], "if": "big"}]},
}
WRONG = [
    None, [], {}, {"parts": []}, {"parts": 5}, {"parts": [{}]}, {"parts": [{"shape": BOX, "run": 1}]}, {"parts": [{"shape": BOX}], "script": "x"},
    {"parts": [{"shape": BOX, "color": "red"}]}, {"parts": [{"shape": BOX, "repeat": 61}]}, {"parts": [{"shape": BOX}], "notes": "x"},
    {"parts": [{"shape": BOX}], "sums": {"Bad": 1}}, {"parts": [{"shape": BOX}], "sums": []}, {"parts": [{"shape": BOX}], "sums": {"a": "w +"}},
    {"parts": [{"shape": BOX}], "checks": [{"if": 1}]}, {"parts": [{"shape": BOX}], "checks": [{"if": "w > 5", "say": "{w} is too wide"}]},
    *({"parts": [{"shape": s}]} for s in (
        None, 5, "box", {}, {"op": "gear"}, {"op": 5}, {"op": ""}, {"op": "box"}, {"op": "tube"}, {**BOX, "run": 1, "also": 2}, {**BOX, "size": [1, 2]}, {**BOX, "size": 5},
        {**BOX, "size": [1, 2, 0]}, {**BOX, "size": [1, 2, "nope"]}, {**BOX, "size": [1, 2, "name"]}, {**BOX, "size": [1, 2, 5000]}, {**BOX, "size": [1, 2, None]},
        {**BOX, "mirror": "q"}, {**BOX, "turn": [1, 2]}, {**BOX, "at": 5}, {**BOX, "repeat": 501}, {**BOX, "repeat": -1}, {**BOX, "repeat": 2, "as": "I1"},
        {**BOX, "size_by": 0}, {"op": "ball", "width": "1 / 0"}, {"op": "ball", "width": "w ** 9 ** 9"}, {"op": "ball", "width": "__import__('os')"},
        {"op": "tube", "width": 5, "hole": 9, "height": 5}, {"op": "prism", "sides": 2, "width": 5, "height": 5}, {"op": "plate", "kind": "cow", "width": 9, "height": 5},
        {"op": "text", "text": "a", "size": 9, "height": 2, "font": "../x"}, {"op": "text", "text": "{nope}", "size": 9, "height": 2},
        {"op": "outline", "points": [[0, 0], [1, 1]], "height": 2}, {"op": "outline", "points": [[0, 0], [1, 1], [2]], "height": 2},
        {"op": "outline", "points": [[0, 0], [9, 0], [9, 1]], "height": 2, "round": 5}, {"op": "turned", "points": [[-1, 0], [5, 0], [5, 5]]},
        {"op": "thread", "width": 5, "pitch": 3, "height": 9}, {"op": "join", "of": []}, {"op": "join", "of": [BOX] * 201}, {"op": "cut", "from": BOX, "take": BOX},
        {"op": "join", "repeat": 400, "of": [BOX] * 9},
    )),
]
SUMS = ("a sum stops too early", "where a number should be", "as a number")
VALUES = {"w": 24, "name": "Ada", "kind": "star", "big": True}


def both(monkeypatch, recipe, values):
    out = []
    for on in ("0", "1"):
        monkeypatch.setenv("STUDIO3D_RUST", on)
        try:
            out.append(R.by_triangles(recipe, dict(values)))
        except ValueError as e:
            out.append(str(e))
    return out


def same(old, new):
    assert not isinstance(old, str) and not isinstance(new, str), (old, new)
    assert (old.notes, old.warnings) == (new.notes, new.warnings)
    assert [(p.name, p.color, p.piece) for p in old.parts] == [(p.name, p.color, p.piece) for p in new.parts]
    for a, b in zip(old.parts, new.parts):
        assert a.solid.is_empty() == b.solid.is_empty()
        if not a.solid.is_empty():
            assert b.solid.volume() == pytest.approx(a.solid.volume(), rel=1e-3)
            assert b.solid.bounding_box() == pytest.approx(a.solid.bounding_box(), abs=.01)
            assert (a.solid - b.solid).volume() < a.solid.volume() * 2e-3


@pytest.mark.parametrize("name", SHAPES)
def test_every_shape(monkeypatch, name):
    same(*both(monkeypatch, {"parts": [{"shape": SHAPES[name]}]}, VALUES))


@pytest.mark.parametrize("tid", sorted(os.listdir(X.SHIPPED)))
def test_shipped_templates(monkeypatch, tid):
    with open(os.path.join(X.SHIPPED, tid, "template.json"), encoding="utf-8") as f:
        t = json.load(f)
    same(*both(monkeypatch, t["recipe"], {s["name"]: s["default"] for s in t["params"]}))


def test_names_words_and_counts(monkeypatch):
    recipe = {"sums": {"half": "w / 2", "third": "half / 3"}, "notes": ["{w} wide, half is {half}, third {third}"], "warnings": ["Mind {name}"],
              "checks": [{"if": "w > 500", "say": "no"}],
              "parts": [{"name": "Peg {part}", "piece": "p", "color": "#AABBCC", "repeat": 3, "shape": {"op": "ball", "width": "half + part"}},
                        {"shape": BOX}, {"name": "gone", "shape": {**BOX, "if": 0}}, {"repeat": 0, "shape": BOX}]}
    same(*both(monkeypatch, recipe, VALUES))


@pytest.mark.parametrize("n", range(len(WRONG)))
def test_what_is_wrong_is_said_the_same(monkeypatch, n):
    old, new = both(monkeypatch, WRONG[n], VALUES)
    assert isinstance(old, str) and isinstance(new, str)
    if not any(w in new for w in SUMS):  # sums have been read by the exact engine for longer, and it says some things its own way
        assert new.replace('"', "'") == old.replace('"', "'")


def test_too_deep(monkeypatch):
    deep = BOX
    for _ in range(30):
        deep = {"op": "join", "of": [deep]}
    old, new = both(monkeypatch, {"parts": [{"shape": deep}]}, VALUES)
    assert old == new == "this template nests shapes too deeply"
