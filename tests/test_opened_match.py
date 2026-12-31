"""Opening model files in Rust (rust/ready/src/open.rs) must give the same corners and triangles as the Python version (opened.py)."""
import json
import os
import random
import struct
import zipfile

import numpy as np
import pytest
import trimesh

from studio3d import native, opened, rust

pytestmark = pytest.mark.skipif(not rust.on() or not native.has("open_model"), reason="the Rust part is not built")


@pytest.fixture
def both(monkeypatch, tmp_path):
    def same(name, data, says=None, exact=True):
        p = str(tmp_path / name)
        with open(p, "wb") as f:
            f.write(data.encode() if isinstance(data, str) else data)
        got = []
        for on in "01":
            monkeypatch.setenv("STUDIO3D_RUST", on)
            try:
                got.append(opened.read(p))
            except ValueError as e:
                got.append(str(e))
        a, b = got
        if says is not None:
            assert isinstance(a, str) and isinstance(b, str) and says in b, got
            return None
        assert not isinstance(a, str) and not isinstance(b, str), got
        assert len(a.vertices) == len(b.vertices) and len(a.faces) == len(b.faces)
        assert np.allclose(b.bounds, a.bounds, atol=1e-5)
        if exact:
            assert np.allclose(a.vertices, b.vertices, atol=1e-6) and np.array_equal(a.faces, b.faces)
        else:
            assert b.volume == pytest.approx(a.volume, rel=1e-6) and b.area == pytest.approx(a.area, rel=1e-6)
        return b
    return same


def ball(seed=1):
    m = trimesh.creation.icosphere(2, 13.7)
    m.apply_transform(trimesh.transformations.random_rotation_matrix(np.random.default_rng(seed).random(3)))
    m.apply_translation([3.3, -8, 100])
    return m


def test_every_kind(both):
    m = ball()
    for name, how in (("a.stl", {}), ("b.STL", {"file_type": "stl_ascii"}), ("c.obj", {}), ("d.ply", {}), ("e.ply", {"encoding": "ascii"}), ("f.glb", {})):
        data = m.export(**{"file_type": name.split(".")[1].lower(), **how})
        assert both(name, data).volume == pytest.approx(m.volume, rel=1e-4)
    both("g.3mf", trimesh.exchange.threemf.export_3MF(m))
    both("x.step", "ISO", says="can't read")


def test_stl(both):
    two = "solid the first one, by vertex and facet\n" + ball().export(file_type="stl_ascii").split("\n", 1)[1] + "\nSOLID second\n" + ball(2).export(file_type="stl_ascii").split("\n", 1)[1].upper()
    both("two.stl", two.replace("\n", "\r\n"))
    raw = ball().export(file_type="stl")
    both("named.stl", b"solid but not text".ljust(80) + raw[80:])
    for bad in (b"", raw[:-7], raw[:50], b"solid x\nfacet\nvertex 1 2 3\n", b"solid\nendsolid", two[: len(two) // 3], b"\x00" * 84):
        both("bad.stl", bad, says="")


def test_flat_shapes_with_many_corners(both):
    v = [(0, 0, 0), (10, 0, 0), (10, 10, 0), (0, 10, 0), (0, 0, 5), (10, 0, 5), (10, 10, 5), (0, 10, 5)]
    quads = [(3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
    points = "".join(f"v {x} {y} {z} 0.5 0.5 0.5\n" for x, y, z in v)
    box = both("quads.obj", "# made by hand\nmtllib no.mtl\no box\n" + points + "vt 0 0\nvn 0 0 1\nusemtl red\n" + "".join("f " + " ".join(f"{i + 1}/1/1" for i in q) + "\n" for q in quads), exact=False)
    assert box.volume == pytest.approx(500)
    both("back.obj", points + "g one\n" + "".join("f " + " ".join(str(i - 8) for i in q) + "\n" for q in quads[:3]) + "g two\ns off\n" + "".join("f " + " ".join(f"{i - 8}//" for i in q) + "\n" for q in quads[3:]), exact=False)
    six = [(np.cos(a), np.sin(a)) for a in np.arange(6) * np.pi / 3]
    both("six.obj", "".join(f"v {x} {y} 0\n" for x, y in six) + "f 1 2 3 4 5 6\n", exact=False)
    head = "ply\nformat {} 1.0\ncomment end\nelement vertex 8\nproperty float x\nproperty uchar red\nproperty double y\nproperty float z\nelement face 6\nproperty uchar flags\nproperty list uchar int vertex_indices\nelement edge 0\nproperty int a\nend_header\n"
    for kind, c in (("binary_little_endian", "<"), ("binary_big_endian", ">")):
        both(c.strip("<") + "q.ply" if c == "<" else "big.ply", head.format(kind).encode() + b"".join(struct.pack(c + "fBdf", x, 9, y, z) for x, y, z in v) + b"".join(struct.pack(c + "BB4i", 1, 4, *q) for q in quads), exact=False)
    both("asc.ply", head.format("ascii") + "".join(f"{x} 9 {y} {z}\n" for x, y, z in v) + "".join(f"1 4 {' '.join(map(str, q))}\n" for q in quads), exact=False)
    both("short.ply", head.format("ascii") + "1 2 3\n", says="PLY")
    both("far.obj", points + "f 1 2 99\n", says="corner")
    both("empty.obj", points, says="no printable shape")


@pytest.mark.parametrize("seed", range(6))
def test_glb_with_nested_places(both, seed):
    r = np.random.default_rng(seed)
    s = trimesh.Scene()
    parent = s.graph.base_frame
    for i in range(5):
        m = [ball(i), trimesh.creation.box((3, 4, 5)), trimesh.creation.cylinder(2, 9)][i % 3]
        if i == 2:
            m.visual = trimesh.visual.TextureVisuals(uv=r.random((len(m.vertices), 2)))
        t = trimesh.transformations.random_rotation_matrix(r.random(3))
        t[:3, :3] *= r.uniform(.3, 3)
        if i == 3:
            t[0] *= -1
        t[:3, 3] = r.uniform(-50, 50, 3)
        s.add_geometry(m, node_name=f"n{i}", geom_name=f"g{i}", parent_node_name=parent, transform=t)
        parent = r.choice([parent, f"n{i}"])
    both("scene.glb", s.export(file_type="glb"), exact=False)


def glb(j, data):
    j = json.dumps(j).encode()
    j += b" " * (-len(j) % 4)
    data += b"\0" * (-len(data) % 4)
    return struct.pack("<4sII", b"glTF", 2, 28 + len(j) + len(data)) + struct.pack("<I4s", len(j), b"JSON") + j + struct.pack("<I4s", len(data), b"BIN\0") + data


def test_glb_by_hand(both, tmp_path):
    v = np.array([(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0), (2, 3, 1)], np.float32).tobytes()
    base = {"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "buffers": [{"byteLength": len(v) + 10}], "bufferViews": [{"buffer": 0, "byteLength": 60}, {"buffer": 0, "byteOffset": 60, "byteLength": 10}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 5, "type": "VEC3"}, {"bufferView": 1, "componentType": 5123, "count": 5, "type": "SCALAR"}],
            "nodes": [{"mesh": 0, "translation": [1, 2, 3], "rotation": [0, 0, .7071068, .7071068], "scale": [1, 2, 3]}]}
    data = v + struct.pack("<5H", 0, 1, 2, 3, 4)
    mesh = {"meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "mode": 5}]}]}
    both("strip.glb", glb({**base, **mesh}, data), exact=False)
    for bad in ({"nodes": [{"mesh": 7}]}, {"nodes": [{"children": [0]}]}, {"accessors": [{**base["accessors"][0], "count": 1 << 40}, base["accessors"][1]]}, {"scenes": [{"nodes": [3]}]}):
        monkey = {**base, **mesh, **bad}
        with pytest.raises(ValueError):
            native.module().open_model(_keep(tmp_path / "x.glb", glb(monkey, data)))
    many = {**base, **mesh, "nodes": [{"children": [i + 1] * 9} for i in range(20)] + [{"mesh": 0}]}
    with pytest.raises(ValueError, match="damaged|large"):
        native.module().open_model(_keep(tmp_path / "x.glb", glb(many, data)))


CORE = 'xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06"'


def three(files, config=None):
    import io
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        for n, s in files.items():
            z.writestr(n, s)
        if config:
            z.writestr("Metadata/model_settings.config", config)
    return b.getvalue()


def mesh_of(i, m, more=""):
    return f'<object id="{i}" {more}><mesh><vertices>' + "".join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in m.vertices.round(5).tolist()) + "</vertices><triangles>" \
        + "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in m.faces) + "</triangles></mesh></object>"


@pytest.mark.parametrize("unit", ["millimeter", "inch", "micron", "furlong"])
def test_3mf_from_a_slicer(both, unit):
    cube = trimesh.creation.box((10, 10, 10))
    main = f'<?xml version="1.0"?><model unit="{unit}" {CORE}><resources>{mesh_of(1, cube)}<object id="5"><components><component objectid="1" transform="1 0 0 0 2 0 0 0 1 30 0 0"/>' \
        '<component p:path="/3D/Objects/a.model" objectid="1"/><component p:path="/3D/Objects/a.model" objectid="2" transform="-1 0 0 0 1 0 0 0 1 0 50 0"/></components></object></resources>' \
        '<build><item objectid="5" transform="0 1 0 -1 0 0 0 0 1 5 6 7"/><item objectid="1"/><item objectid="1" printable="0" transform="1 0 0 0 1 0 0 0 1 900 0 0"/></build></model>'
    side = f'<model {CORE}><resources>{mesh_of(1, ball())}{mesh_of(2, ball(2))}</resources></model>'
    files = {"[Content_Types].xml": "<Types/>", "3D/3dmodel.model": main, "3D/Objects/a.model": side}
    a = both("a.3mf", three(files))
    blocker = '<config><object id="5"><part id="1" subtype="normal_part"/><part id="2" subtype="support_blocker"/></object></config>'
    b = both("b.3mf", three(files, blocker))
    assert len(a.faces) == 664 and len(b.faces) == 344
    assert a.is_volume


def test_3mf_that_is_broken(both, tmp_path):
    cube = mesh_of(1, trimesh.creation.box((10, 10, 10)))
    model = lambda res, build: three({"3D/3dmodel.model": f'<model {CORE}><resources>{res}</resources><build>{build}</build></model>'})
    for res, build in ((cube, '<item objectid="2"/>'), (cube, '<item objectid="1" transform="1 2 3"/>'), (cube.replace('v1="1"', 'v1="99"', 1), '<item objectid="1"/>'), (cube.replace('x="', 'x="z', 1), '<item objectid="1"/>'),
                       ("<object id='1'><mesh/></object>", '<item objectid="1"/>'), (cube, "")):
        both("bad.3mf", model(res, build), says="")
    loop = '<object id="1"><components><component objectid="1"/></components></object>'
    both("loop.3mf", model(loop, '<item objectid="1"/>'), says="")
    many = "".join(f'<object id="{i}"><components>{f"<component objectid=\'{i + 1}\'/>" * 50}</components></object>' for i in range(8)) + mesh_of(8, trimesh.creation.box((1, 1, 1)))
    empty = many.partition('<object id="8"')[0] + '<object id="8"><components/></object>'      # nothing to see, 50 to the power of 8 times
    for res in (many, empty):
        both("many.3mf", model(res, '<item objectid="0"/>'), says="too large")
    both("not.3mf", b"hello", says="3MF")


def _keep(path, data):
    path.write_bytes(data)
    return os.fspath(path)


def test_damaged_files_never_crash(tmp_path):
    r = random.Random(3)
    m = trimesh.creation.box((5, 6, 7))
    for ext in ("stl", "obj", "ply", "glb", "3mf"):
        good = m.export(file_type=ext)
        good = good.encode() if isinstance(good, str) else good
        for _ in range(150):
            b = bytearray(good)
            for _ in range(r.randint(1, 6)):
                b[r.randrange(len(b))] = r.randrange(256)
            p = tmp_path / f"x.{ext}"
            p.write_bytes(b[:r.randint(0, len(b))] if r.random() < .3 else b)
            try:
                v, f = native.module().open_model(os.fspath(p))
                assert len(f) and f.max() < len(v) and np.isfinite(v).all()
            except ValueError:
                pass
