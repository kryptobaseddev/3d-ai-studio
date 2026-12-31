"""The chat's model scripts: rust/script against the Python they were first run with (sandbox.py and dsl)."""
import glob
import os

import numpy as np
import pytest

from studio3d import rust as R
from studio3d.sandbox import run_script_text

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# every word a script has, in the ways it is used
WORDS = """
box(10, 20, 30) | box(10, 20, 30, center=False) | cube(7) | cube(7, False) | rounded_box(20, 30, 10, radius=3) | rounded_box(20, 30, 3, 9)
cylinder(12, d=8) | cylinder(h=12, r=3, sections=7, center=False) | cylinder(5) | cone(10, d=8) | cone(10, d=8, d_top=3, center=False) | cone(4, r=3, d_top=9)
sphere(9) | sphere(r=4, subdivisions=2) | ellipsoid(10, 20, 6) | capsule(20, d=6) | capsule(5, r=4, sections=16) | torus(30, 6) | torus(20, 5, sections=20)
prism(6, d=20, h=8) | prism(3, r=9) | tube(20, 10, 6) | tube(20, 10, 6, center=False) | slot(30, 8, 4) | slot(8, 8, 4, center=False) | teardrop(8, 20) | wedge(10, 20, 5)
polygon([[0, 0], [10, 0], [4, 8]]).extrude(3) | polygon([[0, 0], [10, 0], [10, 9], [5, 3], [0, 9]]).extrude(3, center=False) | extrude([[0, 0], [0, 9], [9, 0]], 4)
revolve([[5, 0], [9, 0], [9, 4], [5, 4], [5, 0]]) | revolve([[0, 0], [6, 0], [0, 9], [0, 0]], sections=24) 
twist_extrude([[5, 0], [0, 5], [-5, 0], [0, -5]], 20) | twist_extrude([[5, 0], [0, 5], [-5, 0]], 20, turns=-.4, layers=20, center=True)
loft([([[5, 0], [0, 5], [-5, 0], [0, -5]], 0), ([[9, 0], [0, 3], [-9, 0], [0, -3]], 10), ([[4, 0], [0, 4], [-4, 0], [0, -4]], 14)])
text('HI') | text('Lt 17', size=14, height=3) | hull(box(10, 10, 2), sphere(4).translate(0, 0, 12)) | hull(cube(4), cube(4).at(20, 0, 0), cube(2).at(0, 15, 3))
union(cube(10), cube(10).at(5, 5, 5)) | union([cube(10), [cube(4).at(20, 0, 0)]]) | difference(cube(10), cylinder(20, d=4), box(3, 30, 3)) | intersection(cube(10), sphere(12))
cube(10) + sphere(12) | cube(10) - sphere(12) | cube(10) & sphere(12) | cube(10) | sum([cube(4).at(i * 3, 0, 0) for i in range(4)], cube(1))
union(*linear_pattern(cube(4), 4, dx=9, dy=1)) | union(*circular_pattern(cube(4), 6, radius=15)) | union(circular_pattern(cube(4), 5, radius=15, axis='x', start_deg=20))
union(circular_pattern(cube(4), 5, radius=15, axis='y')) | union(arrange_on_bed([cube(4), cylinder(9, d=6), sphere(5)], gap=2)) | box(interference(cube(10), cube(10).at(5, 0, 0)) / 100, 2, 3)
box(9, 4, 2).rotate_x(30) | box(9, 4, 2).at(5, 6, 7).rotate_y(30) | box(9, 4, 2).at(5, 6, 7).rotate_z(30, about=[0, 0, 0]) | box(9, 4, 2).rotate(40, [1, 2, 3], about=(1, 1, 1))
wedge(9, 4, 2).at(3, 2, 1).scale(2) | wedge(9, 4, 2).at(3, 2, 1).scale([1, 2, 3]) | wedge(9, 4, 2).at(3, 2, 1).scale(2, z=3) | wedge(9, 4, 2).at(3, 2, 1).mirror('x') | wedge(9, 4, 2).mirror(axis='z')
wedge(9, 4, 2).move(1, 2, 3).on_bed() | wedge(9, 4, 2).translate(z=8).center_xy() | cone(9, d=4).union(cube(3)) | cube(9).difference(cylinder(20, d=3)) | cube(9).intersection(sphere(10)) | cube(3).hull(cube(1).at(9, 9, 9))
box(*cone(9, d=4).size) | box(*(cube(4).at(3, 2, 1).bounds[1] + 1)) | box(*(wedge(9, 4, 2).centroid + 9)) | box(*(wedge(9, 4, 2).center + 9)) | box(cube(4).volume / 10, 2, 2 if cube(3).is_manifold else 5)
box(cube(4).mesh.area / 10, len(cube(4).mesh.vertices), len(cube(4).mesh.faces)) | cylinder(deg(180) * 3, d=PI) | dsl.cube(3) + dsl.box(1, 1, 9)
"""

NUMPY = """
import numpy as np
from numpy import sin, cos
from numpy.linalg import norm
from studio3d import dsl
from studio3d.dsl import box as b2
a = np.linspace(0, 2 * np.pi, 24, endpoint=False)
r = 10 + 2 * np.sin(5 * a)
ring = np.column_stack([r * cos(a), r * sin(a)])
v = np.array([[1, 2, 3], [4, 5, 6]], dtype=float)
top = np.vstack([ring, ring[0]])[:-1]
top[:, 0] *= .8
top[top[:, 1] > 9, 1] = 9.0
extra = float(v.sum(axis=0)[1] + v.max() + v[1, 2] + v[:, 0].mean() + norm([3, 4]) + np.clip(9, 0, 2) + np.interp(1.5, [0, 1, 2], [0, 10, 20]))
extra += float((v @ np.eye(3)).sum() + np.dot([1, 2], [3, 4]) + np.cross([1, 0, 0], [0, 1, 0])[2] + np.arange(0, 1, .25).size + np.where(a > 3, 1, 0).sum())
extra += np.hypot(3, 4) + np.cumsum([1, 2, 3])[-1] + np.diff([1, 4])[0] + v.reshape(3, 2)[2][1] + v.T.shape[0] + len(np.concatenate([a, a])) + np.degrees(np.arctan2(1, 1))
def build():
    return loft([(ring, 0), (top, 12)]) + b2(extra / 10, 3, 3) + dsl.cube(4)
"""

PLAIN = """
import math, random, itertools, functools, statistics
def peg(d, height=4, *more, **named):
    return cylinder(height, d=d * 2, center=False)
def build(n=3):
    w = P.get("w", 30)
    out = box(w, w, 3)
    places = {(x, y) for x, y in itertools.product((-1, 1), repeat=2) if (x, y) != (1, 1)}
    for i, (x, y) in enumerate(sorted(places, key=lambda p: (p[1], p[0]))):
        try:
            out += peg(i + 2).translate(x * w / 4, y * w / 4, 0)
        except ValueError as e:
            raise RuntimeError(f"peg {i:02d}: {e}") from e
    count = functools.reduce(lambda a, b: a + b, range(n))
    return out - cylinder(10, d=statistics.mean([count, 5])) if math.isclose(count, 3) else out
"""

EVERY = [w.strip() for line in WORDS.strip().splitlines() for w in line.split(" | ")]
EXAMPLES = sorted(glob.glob(os.path.join(ROOT, "examples", "*.py")))


@pytest.fixture(autouse=True, scope="module")
def plain_lettering(tmp_path_factory):
    """Python takes the lettering this computer prefers; the app brings its own."""
    p = tmp_path_factory.mktemp("font") / "matplotlibrc"
    p.write_text("font.family: DejaVu Sans\n")
    was = os.environ.get("MATPLOTLIBRC")
    os.environ["MATPLOTLIBRC"] = str(p)
    yield
    os.environ.pop("MATPLOTLIBRC") if was is None else os.environ.update(MATPLOTLIBRC=was)


def alike(code, params=None, volume=1e-3):
    want = run_script_text(code, params=params or {}, timeout=90, cpu_seconds=80)
    got = R.ask("script.run", {"script": code, "params": params or {}})
    assert np.allclose(got["size"], want.bounds, atol=2e-3), (got["size"], want.bounds)
    assert got["volume"] == pytest.approx(want.volume, rel=volume)
    assert got["closed"] and want.is_watertight
    assert got["parts"] == [[c, n] for _, c, n in want.metadata.get("studio3d_parts", [])]


def wrong(code, **more):
    with pytest.raises(RuntimeError) as e:
        R.ask("script.run", {"script": code, "params": {}, **more})
    return str(e.value)


@pytest.mark.parametrize("some", range(8))
def test_every_word(some):
    for word in EVERY[some::8]:
        try:
            alike(f"result = {word}", volume=3e-3 if "text" in word else 1e-3)
        except (AssertionError, RuntimeError) as e:
            raise AssertionError(f"{word}: {e}") from e


@pytest.mark.parametrize("path", EXAMPLES, ids=os.path.basename)
def test_examples(path):
    with open(path, encoding="utf-8") as f:
        alike(f.read())


def test_scripts_with_everything_in_them():
    alike(NUMPY)
    alike(PLAIN)
    alike(PLAIN, {"w": 44})
    alike("def build():\n    return multicolor_union(paint(box(20, 20, 2), '#112233').translate(0, 0, 1), cylinder(d=5, h=6), default='#fff')")


def test_what_python_could_not_do():
    """Letters keep their holes, and a script may have classes of its own."""
    def volume(code):
        return R.ask("script.run", {"script": code, "params": {}})["volume"]
    assert volume("result = text('O')") < .6 * volume("result = hull(text('O'))")
    assert volume("""
class Peg:
    height = 4
    def __init__(self, d):
        self.d = d
    @property
    def wide(self):
        return self.d * 2
class Square(Peg):
    def solid(self):
        return box(self.wide, self.wide, self.height)
result = Square(3).solid()""") == pytest.approx(144)


def test_a_shape_turned_part_of_the_way_is_whole():
    """Python left the wrong ends on these, so they are held against the sum: the area times the way its middle goes."""
    for turn, steps in ((90, 64), (200, 30), (-90, 64), (359, 90)):
        r = R.ask("script.run", {"script": f"result = Polygon2D([[5, 0], [9, 0], [9, 4]]).revolve({turn}, {steps})", "params": {}})
        assert r["closed"] and r["volume"] == pytest.approx(8 * (23 / 3) * np.radians(abs(turn)), rel=5e-3)


def test_a_model_is_changed_by_a_script(tmp_path):
    p = str(tmp_path / "a.stl")
    run_script_text("result = box(30, 20, 10) - cylinder(20, d=6)").export(p)
    alike(f"result = load_mesh({p!r}) + cube(4).at(0, 0, 6)")
    assert "ValueError" in wrong(f"result = load_mesh({p + 'x'!r})")


def test_mistakes_say_where():
    assert "line 3: return y\nNameError: name 'y' is not defined" in wrong("result = 1\ndef build():\n    return y\nresult = build()")
    assert "line 1: def f(:\nSyntaxError" in wrong("def f(:")
    assert "define `build()`" in wrong("x = 1")
    assert "must be a Solid, got int" in wrong("result = 5")
    assert "ValueError: x must be more than 0" in wrong("result = box(0, 1, 1)")
    assert "is empty" in wrong("result = cube(1) - cube(2)")
    assert "RecursionError" in wrong("def f(n):\n    return f(n + 1)\nf(0)")


@pytest.mark.parametrize("bad", ["import os", "import sys", "import socket", "import subprocess", "from os import path", "import numpy.lib", "open('/etc/passwd')", "eval('1')",
                                 "exec('1')", "__import__('os')", "from studio3d import sandbox"])
def test_nothing_else_is_reached(bad):
    assert "not available" in wrong(f"{bad}\nresult = box(1, 1, 1)") or "NameError" in wrong(f"{bad}\nresult = box(1, 1, 1)")


def test_there_is_no_computer_even_behind_the_words():
    """The words are kept from a script, but the runner itself has no files or programs either."""
    found = "k = [c for c in box.__globals__['_sys'].modules]\nb = box.__globals__['__builtins__']\nb = b if isinstance(b, dict) else b.__dict__\n"
    assert "NO COMPUTER" in wrong(found + """
bad = []
for name in ("posix", "_posixsubprocess", "_socket", "socket", "subprocess", "_ctypes", "ctypes", "_io", "io", "_sqlite3", "mmap", "pathlib", "shutil"):
    try:
        m = b["__import__"](name)
    except Exception:
        continue
    for f in ("open", "FileIO", "open_code"):
        if hasattr(m, f):
            try:
                getattr(m, f)("/etc/passwd")
            except Exception:
                continue
            bad.append(name)
try:
    bad.append(b["open"]("/etc/passwd"))
except Exception:
    pass
raise ValueError(f"REACHED {bad}" if bad else "NO COMPUTER")
""")


def test_a_script_is_stopped():
    assert "1s wall-clock" in wrong("while True: pass", seconds=1)
    assert "MemoryError" in wrong("a = [1]\nwhile True: a += a") or "memory" in wrong("a = [1]\nwhile True: a += a")
