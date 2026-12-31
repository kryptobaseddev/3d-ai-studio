"""Everything around the fin engine in Rust (rust/shape/src/fins.rs) must answer as the Python version does (easy/fins.py)."""
import shutil

import numpy as np
import pytest
import trimesh

from studio3d import native, opened, rust
from studio3d.easy import fins

pytestmark = pytest.mark.skipif(not rust.on() or not native.has("fins_best") or not shutil.which("node"), reason="the Rust part or Node is missing")


@pytest.fixture
def both(monkeypatch):
    def ask(fn, *a):
        got = []
        for on in "01":
            monkeypatch.setenv("STUDIO3D_RUST", on)
            try:
                got.append(fn(*a))
            except ValueError as e:
                got.append(str(e))
        return got
    return ask


def table(w=50):
    top, leg = trimesh.creation.box((w, 20, 4)), trimesh.creation.box((6, 20, 30))
    top.apply_translation((0, 0, 32))
    leg.apply_translation((0, 0, 15))
    return trimesh.boolean.union([top, leg])


def sunk():
    head, hole = trimesh.creation.cylinder(8, 8, sections=48), trimesh.creation.cylinder(3, 60, sections=32)
    head.apply_translation([0, 0, 2])
    part = trimesh.creation.box((40, 40, 12))
    part.apply_translation([0, 0, 6])
    return part.difference(head).difference(hole)


def on_bed(m):
    m.apply_translation([0, 0, -m.bounds[0][2]])
    return m


def shelf():
    parts = [trimesh.creation.box(s) for s in ((60, 60, 5), (10, 10, 40), (40, 40, 5))]
    for p, z in zip(parts, (2.5, 25, 47.5)):
        p.apply_translation([0, 0, z])
    return trimesh.boolean.union(parts)


SHAPES = {"table": table, "wide": lambda: table(120), "box": lambda: on_bed(trimesh.creation.box((20, 20, 20))), "ball": lambda: on_bed(trimesh.creation.icosphere(4, 20)), "sunk": sunk, "shelf": shelf,
          "floats": lambda: trimesh.creation.box((9, 9, 9)), "heavy": lambda: on_bed(trimesh.creation.icosphere(7, 30)), "tall": lambda: on_bed(trimesh.creation.box((12, 12, 160)))}
CHOICES = [{}, {"fin_mode": "fewer", "fin_coverage": "0%"}, {"fin_mode": "every overhang", "fin_threshold": "30", "fin_gap": "0.3"}, {"fin_braces": "1", "fin_teeth": "0"}, {"fin_screw_holes": "0", "fin_plate_only": "1"}]


@pytest.mark.parametrize("name", SHAPES)
def test_the_same_fins(both, name):
    m = SHAPES[name]()
    for material, choices in zip(("PLA", "PETG", "PLA", "PETG HF", "PLA"), CHOICES if name in ("table", "sunk", "tall") else CHOICES[:1]):
        a, b = both(fins.best_fins, m, .2, material, choices)
        if isinstance(a, str):
            assert a == b
            continue
        # which share of it is held comes from 1500 places, and each version picks its own
        assert b["covered"] == pytest.approx(a["covered"], abs=.05)
        about = lambda r: [w.split(" of the overhang")[-1] if w.startswith("Fins reach") else w for w in r["warnings"]]
        # the light copy of a very detailed ball has other triangles in each version, so the engine draws other fins under it
        same = ("fins", "braces", "screw_holes", "teeth", "engine", "foot") if name != "heavy" else ("braces", "screw_holes", "engine")
        assert [a.get(k) for k in same] + about(a) == [b.get(k) for k in same] + about(b)
        if name == "heavy":
            assert b["covered"] > .95 and b["part"] is m
            continue
        assert b["fin_volume_mm3"] == pytest.approx(a["fin_volume_mm3"], rel=.01, abs=.2)
        assert b["mesh"].volume == pytest.approx(a["mesh"].volume, rel=1e-4) and np.allclose(a["mesh"].bounds, b["mesh"].bounds, atol=1e-3)
        assert (a["walls"] is None) == (b["walls"] is None) and b["part"].volume == pytest.approx(a["part"].volume, rel=1e-5)
        assert (b["part"] is m) == (a["part"] is m)


def test_overhangs_and_joining(both, tmp_path):
    for name, make in SHAPES.items():
        a, b = both(fins.overhang, make())
        assert b == pytest.approx(a, rel=1e-6), name
    at = lambda m, *p: m.apply_translation(p)
    box, letter, far, inner = (trimesh.creation.box(s) for s in ((30, 20, 3), (5, 5, 2), (5, 5, 5), (10, 10, 1)))
    inner.invert()
    pairs = {"touching": [box, at(letter, 0, 0, 2.5)], "apart": [box, at(far, 40, 0, 0)], "hollow": [box, inner], "one": [box]}
    for name, parts in pairs.items():
        m = trimesh.util.concatenate(parts)
        a, b = both(fins.joined, m)
        assert (a is m) == (b is m) and a.body_count == b.body_count and b.volume == pytest.approx(a.volume, rel=1e-6), name
    assert both(fins.joined, trimesh.util.concatenate(pairs["touching"]))[1].body_count == 1
    # what is made into one has no holes after it was saved, where numbers are half as exact
    for i in range(1, 6):
        ball = at(trimesh.creation.icosphere(4, 9), 20, i * .7, i / 3)
        ball.apply_transform(trimesh.transformations.rotation_matrix(i, (1, i, 2)))
        for one in both(fins.joined, trimesh.util.concatenate([trimesh.creation.cylinder(20, 30, sections=300), ball])):
            one.export(p := str(tmp_path / "one.stl"))
            assert one.body_count == 1 and opened.read(p).is_watertight


def test_drawn_by_hand(both, tmp_path):
    p = str(tmp_path / "part.stl")
    table().export(p)
    lines = [[[20, -8, 30], [20, 8, 30]], [[20, -8, 30], [20.4, -8, 30]], [[90, -8, 30], [90, 8, 30]], [[20, 0, 30], [90, 0, 30]], [[10, -8, 34], [10, 8, 34]]]
    for c in ({}, {"fin_grip": "40%", "fin_side_gap": "0.6", "fin_foot_lines": "1"}, {"fin_teeth": "0", "fin_foot_gap": "0.3"}):
        a, b = both(fins.draw, p, fins.lines_of(lines), .2, "PETG", c)
        assert a == b and "triangles" in a[0] and all("reason" in w for w in a[1:4])
    assert both(fins.draw, p, [], .2, "PLA") == [[], []]


def test_mending(both):
    r = np.random.default_rng(1)
    for make in (table, sunk, lambda: trimesh.creation.icosphere(3, 20)):
        whole = make()
        for lost in (n for n in (1, 3, 40) if n * 2 < len(whole.faces)):
            m = whole.copy()
            m.update_faces(~np.isin(np.arange(len(m.faces)), r.choice(len(m.faces), lost, replace=False)))
            a, b = both(opened.mended, m)
            if a.is_watertight:
                assert b.is_watertight and b.volume == pytest.approx(a.volume, rel=.01)
