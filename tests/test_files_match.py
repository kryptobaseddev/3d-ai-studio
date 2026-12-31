"""The files of a design, and where its pieces lie on the plate, are the same from Rust (rust/tools) as from Python."""
import json
import os
import zipfile

import numpy as np
import pytest
import trimesh
from PIL import Image

from studio3d import native, rust
from studio3d.tools import core, export
from studio3d.tools import shapes as S

pytestmark = pytest.mark.skipif(not (rust.on() and native.has("design_files")), reason="the Rust part is not here")


def both(monkeypatch, do):
    out = []
    for on in ("0", "1"):
        monkeypatch.setenv("STUDIO3D_RUST", on)
        out.append(do(on))
    return out


@pytest.mark.parametrize("tool, given", [
    ("tray", {}), ("jigsaw", None), ("pen_case", {}), ("letter_beads", {"text": "A&B"}), ("name_sign", {"text": 'Say "hi" <3'}), ("clicker", {"text": "Go"})])
@pytest.mark.parametrize("look", [False, True])
def test_same_files(tool, given, look, tmp_path, monkeypatch):
    if given is None:
        Image.new("RGB", (60, 40), "#336699").save(tmp_path / "a.png")
        given = {p.name: str(tmp_path / "a.png") for p in core.TOOLS[tool].params if p.type == "image"}
    b = core.build(tool, given)[2]
    meshes = [(S.to_trimesh(x.solid), x) for x in b.parts]
    show = [(S.to_trimesh(x.solid), x) for x in b.show] if b.show else None

    def write(on):
        d = tmp_path / on
        d.mkdir()
        return d, export.write(meshes, str(d), 'my "own" & <best>', look, show)
    (one, files), (two, again) = both(monkeypatch, write)
    assert files == again
    names = lambda d: sorted(os.path.relpath(os.path.join(at, n), d) for at, _, ns in os.walk(d) for n in ns)
    assert names(one) == names(two)
    for n in names(one):
        a, b = one / n, two / n
        if n.endswith(".stl"):
            a, b = a.read_bytes(), b.read_bytes()
            assert len(a) == len(b) and a[80:84] == b[80:84]
            a, b = (np.frombuffer(x[84:], np.dtype([("v", "<f4", 12), ("_", "<u2")]))["v"] for x in (a, b))
            assert np.array_equal(a[:, 3:], b[:, 3:]) and np.abs(a - b).max() < 1e-5
        elif n.endswith(".3mf"):
            with zipfile.ZipFile(a) as x, zipfile.ZipFile(b) as y:
                assert x.namelist() == y.namelist()
                for f in x.namelist():
                    p, q = x.read(f).decode(), y.read(f).decode()
                    assert json.loads(p) == json.loads(q) if f.endswith("bambuly.config") else p == q, f
        elif n.endswith(".png"):
            x, y = (np.asarray(Image.open(f)).astype(int) for f in (a, b))
            assert x.shape == y.shape and np.abs(x - y).mean() < .02
        else:
            x, y = (trimesh.load(f) for f in (a, b))
            assert list(x.geometry) == list(y.geometry)
            assert np.allclose(x.bounds, y.bounds, atol=1e-5)
            for k, m in x.geometry.items():
                assert np.array_equal(m.vertices, y.geometry[k].vertices) and np.array_equal(m.faces, y.geometry[k].faces)
                assert np.allclose(m.visual.material.baseColorFactor, y.geometry[k].visual.material.baseColorFactor)


def test_same_places(monkeypatch):
    rng = np.random.default_rng(5)
    for _ in range(200):
        n = int(rng.integers(1, 25))
        most = float(rng.choice([20, 90, 280]))
        size, at = rng.uniform(2, most, (n, 3)), rng.uniform(-50, 50, (n, 3))
        if rng.random() < .3:
            size[:] = size[0]
        piece = [str(int(v)) for v in rng.integers(0, int(rng.integers(1, 12)), n)]
        together = bool(rng.random() < .2)

        def lay(_on):
            parts = [core.Part("a", S.box(*s).translate(p), "#000000", k) for s, p, k in zip(size, at, piece)]
            core.lay_out(parts, together=together)
            return np.array([[*x.moved, *x.solid.bounding_box()] for x in parts])
        a, b = both(monkeypatch, lay)
        assert np.allclose(a, b, atol=1e-6)
