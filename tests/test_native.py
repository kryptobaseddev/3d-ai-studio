"""The Rust part must give the Python answers. Python is the reference; the same inputs go through both."""
import numpy as np
import pytest
import trimesh

from studio3d import native, validate
from studio3d.easy import pipeline, strength
from studio3d.tools import core, export

needs_rust = pytest.mark.skipif(not native.on(), reason="the Rust part is not installed (bin/build-native)")


def lumpy(seed, sub=4):
    """A closed organic shape, different for every seed."""
    rng = np.random.default_rng(seed)
    m = trimesh.creation.icosphere(subdivisions=sub, radius=rng.uniform(5, 60))
    n = m.vertex_normals.copy()
    m.vertices *= (1 + .25 * np.sin(n @ rng.normal(0, 5, 3) + rng.uniform(0, 6)) * np.cos(n @ rng.normal(0, 5, 3)))[:, None]
    m.vertices *= rng.uniform(.4, 2, 3)
    return m


def blocky(seed):
    """Flat faces and exact right angles: ties and thresholds."""
    rng = np.random.default_rng(seed)
    at = trimesh.transformations.translation_matrix
    boxes = [trimesh.creation.box(rng.integers(4, 40, 3), at(rng.integers(-8, 8, 3))) for _ in range(4)]
    return trimesh.boolean.union(boxes)


MODELS = [lambda s=s: lumpy(s) for s in range(6)] + [lambda s=s: blocky(s) for s in range(6)]


def both(monkeypatch, fn):
    monkeypatch.setenv("STUDIO3D_NATIVE", "0")
    python = fn()
    monkeypatch.delenv("STUDIO3D_NATIVE")
    calls = []
    real = native.call

    def seen(name, *a):
        r = real(name, *a)
        calls.append(r is not None)
        return r
    monkeypatch.setattr(native, "call", seen)
    rust = fn()
    assert calls and all(calls), "the Rust version did not answer"
    return python, rust


def same(a, b):
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    return np.allclose(a, b, atol=1e-9) if isinstance(a, np.ndarray) else a == b


@needs_rust
@pytest.mark.parametrize("model", MODELS)
def test_print_direction_is_the_same(monkeypatch, model):
    monkeypatch.setenv("STUDIO3D_RUST", "0")          # only the sums; tests/test_ready_match.py compares all of it
    m = model()
    a, b = both(monkeypatch, lambda: strength.choose(m, bed=(500, 500, 500)))
    assert same(a, b), (a, b)


@needs_rust
@pytest.mark.parametrize("model", MODELS)
@pytest.mark.parametrize("drop", [0, 1, 50])
def test_broken_edges_are_the_same(monkeypatch, model, drop):
    m = model()
    m.update_faces(np.arange(len(m.faces)) >= drop)
    a, b = both(monkeypatch, lambda: validate._non_manifold_edge_count(m))
    assert a == b and (b > 0) == (drop > 0)


@needs_rust
def test_an_edge_shared_by_three_faces_is_broken(monkeypatch):
    m = lumpy(1)
    m = trimesh.Trimesh(m.vertices, np.vstack([m.faces, m.faces[:5]]), process=False)
    a, b = both(monkeypatch, lambda: validate._non_manifold_edge_count(m))
    assert a == b > 0


@needs_rust
@pytest.mark.parametrize("model", MODELS)
def test_colour_file_text_is_the_same(monkeypatch, model):
    m = model()
    m.vertices[:4] = [[.00005, -.00005, .03125], [0.0, -0.0, 1e-9], [-1e-9, 1e7, 2.00015], [1.00005, .12345, -3.5]]
    assert native.call("mesh_xml", native.points(m.vertices), native.faces(m.faces)) == export._mesh_xml(m)


@needs_rust
@pytest.mark.parametrize("tool", ["bolt", "tray", "space_sword", "chain"])
def test_tool_pictures_are_the_same(monkeypatch, tmp_path, tool):
    from PIL import Image
    monkeypatch.setenv("STUDIO3D_RUST", "0")          # only the drawing; tests/test_files_match.py compares the whole file
    folder = tmp_path

    def draw():
        core.make(tool, out=str(folder))
        return np.asarray(Image.open(next(folder.rglob("preview.png")))).astype(int)
    a, b = both(monkeypatch, draw)
    assert a.shape == b.shape
    assert (np.abs(a - b).max(-1) > 0).mean() < 1e-4       # equally near surfaces may swap on a few pixels


@needs_rust
@pytest.mark.parametrize("model", MODELS[::4])
def test_job_picture_looks_the_same(monkeypatch, tmp_path, model):
    """Python scatters dots here and Rust fills triangles, so only edges may differ."""
    from PIL import Image
    m, p = model(), str(tmp_path / "p.png")

    def draw():
        pipeline.draw_preview(m, p)
        return np.asarray(Image.open(p)).astype(int)
    a, b = both(monkeypatch, draw)
    assert a.shape == b.shape
    assert (np.abs(a - b).max(-1) > 40).mean() < .01 and np.abs(a - b).mean() < 1


def test_falls_back_to_python(monkeypatch):
    class Broken:
        VERSION = "0.1.0"

        def __getattr__(self, name):
            def fail(*a):
                raise BaseException("panic")
            return fail
    m = blocky(1)
    monkeypatch.setenv("STUDIO3D_NATIVE", "0")
    want = strength.choose(m)
    monkeypatch.delenv("STUDIO3D_NATIVE")
    for module in (None, Broken()):
        monkeypatch.setattr(native, "_module", module)
        assert same(strength.choose(m), want)
        assert validate._non_manifold_edge_count(m) == 0


@needs_rust
def test_bad_input_is_refused_not_a_crash():
    m = native._module
    v, f, one = np.zeros((3, 3)), np.array([[0, 1, 9]]), np.ones(1)
    for faces in (f, -f):
        with pytest.raises(ValueError):
            m.draw([(v, faces, one, [1, 2, 3])], 10, 10, 0)
        with pytest.raises(ValueError):
            m.score_turns(v, faces, np.zeros((1, 3)), one, [np.eye(3).tolist()], 50.0)
    with pytest.raises(ValueError):
        m.draw([], 0, 10, 0)
    bad = np.array([[np.nan, 0, 0], [np.inf, 1, 0], [1e300, -1e300, 0]])
    m.draw([(bad, np.array([[0, 1, 2]]), one, [1, 2, 3])], 10, 10, 0)
