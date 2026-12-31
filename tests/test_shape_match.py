"""Measuring, comparing, mending and drawing shapes: the Rust version (rust/shape) says and makes what the Python one does.

SHAPE_SEEDS=200 looks at more shapes."""
import os

import numpy as np
import pytest
import trimesh
from shapely.geometry import LineString

from studio3d import native, rust
from studio3d.maker import measure, shape
from studio3d.tools import shapes as S

SEEDS = range(int(os.environ.get("SHAPE_SEEDS", 12)))
pytestmark = pytest.mark.skipif(not (rust.on() and native.has("measure")), reason="the Rust part is not here")


@pytest.fixture
def python(monkeypatch):
    def run(fn, *a):
        with monkeypatch.context() as m:
            m.setenv("STUDIO3D_RUST", "0")
            try:
                return fn(*a)
            except ValueError as e:
                return str(e)
    return run


def said(fn, *a):
    try:
        return fn(*a)
    except ValueError as e:
        return str(e)


def lump(rng):
    s = np.round(rng.uniform(4, 40, 3), rng.integers(0, 3))
    m = [lambda: S.box(*s, min(s[:2]) / 4), lambda: S.box(*s), lambda: S.cyl(s[0], s[1]), lambda: S.box(*s) - S.cyl(min(s[:2]) / 2, 99, z=-9),
         lambda: S.cyl(s[0], s[1]) - S.cyl(s[0] / 2, 99, z=-9)][rng.integers(5)]()
    if rng.random() < .3:
        m = m.rotate(tuple(np.round(rng.uniform(0, 360, 3))))
    return m.translate(tuple(np.round(rng.uniform(-15, 15, 3))))


def made(rng):
    s = lump(rng)
    for _ in range(rng.integers(0, 4)):
        t = s + lump(rng) if rng.random() < .5 else s - lump(rng)
        s = s if t.is_empty() else t
    return shape.on_bed(S.to_trimesh(s))


def close(a, b, off=0.011):
    """The same answer, give or take the last digit of a number."""
    if isinstance(a, dict):
        return isinstance(b, dict) and list(a) == list(b) and all(close(a[k], b[k], 0.11 if k == "area_mm2" else off) for k in a)
    if isinstance(a, (list, tuple)):
        return isinstance(b, (list, tuple)) and len(a) == len(b) and all(close(x, y, off) for x, y in zip(a, b))
    if isinstance(a, (int, float)) and not isinstance(a, bool):
        return isinstance(b, (int, float)) and abs(a - b) <= max(off, 1e-4 * abs(a))
    return a == b


def same_lines(a, b, off):
    """Every line of one runs along a line of the other: where a loop starts is chance in Python."""
    a, b = ([LineString(x["points"]) for x in r if len(x["points"]) > 1] for r in (a, b))
    return all(min((x.hausdorff_distance(y) for y in two), default=9e9) <= off for one, two in ((a, b), (b, a)) for x in one)


@pytest.mark.parametrize("seed", SEEDS)
def test_the_same_sizes(python, seed):
    mesh = made(np.random.default_rng(seed))
    for at in (None, float(mesh.bounds[1][2] * 0.37)):
        a, b = python(measure.sizes, mesh, at), measure.sizes(mesh, at)
        x, y = a.pop("outline"), b.pop("outline")
        for k in ("round", "flat_faces"):           # two as big as each other may change places
            left = b.pop(k)
            for one in a.pop(k):
                left.remove(next((o for o in left if close(one, o)), one))
            assert not left
        assert close(a, b), (a, b)
        assert x["z"] == y["z"]
        if len(x["loops"]) < 12:
            assert same_lines(x["loops"], y["loops"], max(mesh.extents) / 60), (x, y)


def test_an_outline_right_on_the_bed():
    r = measure.sizes(shape.on_bed(S.to_trimesh(S.box(30, 20, 5))), 0)
    assert len(r["outline"]["loops"]) == 1 and len(r["outline"]["loops"][0]["points"]) == 5


@pytest.mark.parametrize("seed", SEEDS)
def test_the_same_comparison(python, seed):
    rng = np.random.default_rng(seed)
    a = made(rng)
    b = made(rng) if seed % 2 else shape.on_bed(S.to_trimesh(S.solid_from(a.vertices, a.faces) - lump(rng)))
    if not len(b.faces):
        return
    assert close(python(measure.compare, a, b), measure.compare(a, b), 0.11)


def test_an_open_shape_can_not_be_compared(python):
    a = trimesh.creation.box((9, 9, 9))
    b = trimesh.Trimesh(a.vertices, a.faces[1:])
    assert "not closed" in python(measure.compare, a, b) and "not closed" in said(measure.compare, a, b)


def hurt(mesh, rng):
    """A few holes, turned faces, or a skin full of holes, as in files from outside."""
    fine = len(mesh.faces) > 5000                    # with a third of a coarse one gone, nobody can say what it was
    kind, m = 2 if fine else rng.integers(2), mesh.copy()
    if kind == 0:
        m.update_faces(np.delete(np.arange(len(m.faces)), rng.choice(len(m.faces), rng.integers(1, 4))))
    elif kind == 1:
        some = rng.random(len(m.faces)) < .3
        m.faces[some] = m.faces[some][:, ::-1]
    elif kind == 2:
        m.update_faces(rng.random(len(m.faces)) > .12)
    return trimesh.Trimesh(m.vertices, m.faces)


@pytest.mark.parametrize("seed", SEEDS)
def test_the_same_mending(python, seed):
    rng = np.random.default_rng(seed)
    mesh = hurt(made(rng) if seed % 3 else shape.on_bed(trimesh.creation.icosphere(subdivisions=4, radius=float(rng.uniform(5, 40)))), rng)
    a, b = python(shape.make_solid, mesh.copy()), said(shape.make_solid, mesh.copy())
    if isinstance(a, str) or isinstance(b, str):
        assert a == b
        return
    assert a[1] == b[1], (a, b)
    assert b[0].is_volume
    rough = "rebuilt" in str(a[1])
    assert np.allclose(a[0].extents, b[0].extents, rtol=.04 if rough else 1e-6)
    assert a[0].volume == pytest.approx(b[0].volume, rel=.06 if rough else 1e-6)


@pytest.mark.parametrize("seed", SEEDS)
def test_the_same_one_piece_and_the_same_joining(python, seed):
    rng = np.random.default_rng(seed)
    parts = [made(rng) for _ in range(rng.integers(1, 4))]
    for p in parts:
        p.apply_translation(rng.uniform(-30, 30, 3))
    crumb = trimesh.creation.box((.5, .5, .5))
    crumb.apply_translation([200, 0, 0])
    heap = trimesh.util.concatenate([*parts, crumb])
    for fn, what in ((shape.one_piece, heap), (shape.join, parts)):
        a, b = python(fn, what), fn(what)
        assert a[1] == b[1]
        assert b[0].is_volume and a[0].volume == pytest.approx(b[0].volume, rel=1e-4) and np.allclose(a[0].extents, b[0].extents, atol=1e-3)


@pytest.mark.parametrize("view", shape.VIEWS)
def test_the_same_picture(python, view):
    mesh = made(np.random.default_rng(5))
    a, b = (np.asarray(p, float) for p in (python(shape.draw, mesh, view, 240), shape.draw(mesh, view, 240)))
    assert a.shape == b.shape and np.abs(a - b).mean() < 3
