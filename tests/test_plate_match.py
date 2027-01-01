"""The build plate, by Rust (rust/plate) and by Python: the same steps must leave the same things in the same places with the
same paint. PLATE_SEEDS=10 tries more."""
import json
import os
import random
import re
import zipfile

import numpy as np
import pytest
import trimesh
from lxml import etree

from studio3d import plate, rust, tools

pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
ID = re.compile(r"\b[0-9a-f]{8}\b")
SEEDS = range(int(os.environ.get("PLATE_SEEDS", 2)))
COLORS = ["#111111", "#2A9D8F", "#e63946", 1, 2, "none", "red", 9, [0, 1]]


class Sides:
    """Does the same in both languages, each in its own folder. Ids are random, so objects are named by their place in the list."""
    def __init__(self, tmp, monkeypatch):
        self.tmp, self.m, self.ids = tmp, monkeypatch, [None, None]
        for on in (0, 1):
            os.makedirs(self.out(on) + "/_uploads")
        monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp / "config"))

    def out(self, on):
        return str(self.tmp / f"side{on}" / "out")

    def each(self, do):
        got = []
        for on in (0, 1):
            self.m.setenv("STUDIO3D_RUST", str(on))
            try:
                got.append(do(on, self.out(on)))
            except (ValueError, OSError, KeyError) as e:
                e = ValueError(str(e).replace("gaps, supports, seam, settings, layers, ", "").replace(", send, plate", "")) if on and isinstance(e, ValueError) else e       # what only Rust can do
                got.append(f"{'ValueError' if isinstance(e, ValueError) else type(e).__name__}: {ID.sub("some object", str(e))}")
        return got

    def file(self, name, write):
        for on in (0, 1):
            write(os.path.join(self.out(on), "_uploads", name))

    def start(self, source, printer="h3c", name=None):
        got = self.each(lambda on, out: plate.start(out, source, printer, name))
        if isinstance(got[0], str) or isinstance(got[1], str):
            assert got[0] == got[1], source
            return False
        self.ids = [p["id"] for p in got]
        self.same(source)
        return True

    def go(self, ops, note):
        """`object` is a place in the list here."""
        def do(on, out):
            now = plate._raw(out, self.ids[on])["objects"]
            name = lambda i: now[i]["id"] if isinstance(i, int) and i < len(now) else i
            mine = [{k: name(v) if k == "object" else [name(i) for i in v] if k == "objects" and isinstance(v, list) else v for k, v in op.items()} for op in ops]
            return plate.change(out, self.ids[on], mine)
        got = self.each(do)
        if isinstance(got[0], str) or isinstance(got[1], str):
            assert got[0] == got[1], note
            return got[0]
        self.same(note)

    def same(self, note=""):
        a, b = self.each(lambda on, out: _all(out, self.ids[on]))
        near(a, b, note)
        return a


def _all(out, id):
    """What is on the plate, told in a way that doesn't depend on the order of corners."""
    said, raw = plate.read(out, id), plate._raw(out, id)
    paint = {}
    for m, part in plate._colored(out, raw):
        paint.setdefault(part.color, [0, np.zeros(3)])
        paint[part.color][0] += m.area
        paint[part.color][1] += (m.triangles_center * m.area_faces[:, None]).sum(0)
    shapes = []
    for o in raw["objects"]:
        for q in plate._world(out, o):
            m = trimesh.Trimesh(q["v"], q["f"])
            shapes.append([len(m.faces), m.is_watertight, float(m.volume) / 50, float(m.area) / 50])
    for o in said["objects"]:
        assert o.pop("id")
    keep = {k: v for k, v in said.items() if k not in ("id", "rev")}
    return {**keep, "shapes": shapes, "paint": {c: [a / 20, *(np.array(at) / max(a, 1e-9))] for c, (a, at) in sorted(paint.items())},
            "more": [[o.get("upload"), o.get("locked"), [abs(x) for x in o["size"]]] for o in raw["objects"]]}


def near(a, b, note="", at="", off=.12):
    if isinstance(a, dict) and isinstance(b, dict):
        assert a.keys() == b.keys(), f"{note} {at}"
        for k in a:
            near(a[k], b[k], note, f"{at}.{k}", off)
    elif isinstance(a, (list, tuple)) and isinstance(b, (list, tuple)):
        assert len(a) == len(b), f"{note} {at}: {a} {b}"
        for i, (x, y) in enumerate(zip(a, b)):
            near(x, y, note, f"{at}.{i}", off)
    elif isinstance(a, (int, float)) and not isinstance(a, bool) and isinstance(b, (int, float)):
        assert abs(a - b) < off + 1e-3 * abs(a), f"{note} {at}: {a} {b}"
    else:
        assert a == b, f"{note} {at}: {a} {b}"


@pytest.fixture
def sides(tmp_path, monkeypatch):
    s = Sides(tmp_path, monkeypatch)
    s.file("block.stl", trimesh.creation.box((60, 40, 30)).export)
    s.file("ring-holder_v2.stl", trimesh.creation.annulus(10, 18, 12).export)
    s.file("ball.obj", trimesh.creation.icosphere(2, 14).export)
    two = trimesh.util.concatenate([trimesh.creation.box((20, 20, 20)), trimesh.creation.cylinder(6, 25).apply_translation((30, 0, 0))])
    s.file("two.stl", two.export)
    s.file("open.stl", trimesh.Trimesh(trimesh.creation.box((20, 20, 20)).vertices, trimesh.creation.box((20, 20, 20)).faces[:-3]).export)
    return s


SOURCES = ["file:block.stl", "file:ring-holder_v2.stl", "file:ball.obj", "file:two.stl"]


def _step(r, many):
    who = {"object": r.randrange(many)} if many != 1 or r.random() < .5 else {}
    n = lambda a, b: round(r.uniform(a, b), 2)
    axis, color = r.choice("xyz"), r.choice(COLORS)
    where = r.choice([{"all": True}, {"side": r.choice([*plate.SIDES, "under"])}, {"side": "top", "degrees": n(5, 90)}, {"from_mm": n(0, 10), "to_mm": n(10, 30)},
                      {"to_mm": n(1, 9)}, {"at": [n(100, 200), n(100, 200), n(0, 30)], "radius": n(1, 40)}, {"at": [1, 2]}, {}])
    return r.choice([
        lambda: {"do": "add", "source": r.choice([*SOURCES, "file:gone.stl", "file:../x"]), **({"count": r.randint(0, 3)} if r.random() < .4 else {})},
        lambda: {"do": "move", **who, "x": n(-20, 340), "y": n(-20, 340)},
        lambda: {"do": "turn", **who, "axis": axis, "degrees": r.choice([90, 180, -90, 45, n(-360, 360), 400])},
        lambda: {"do": "turn", **who, "degrees": 30},
        lambda: {"do": "lay", **who, "side": r.choice(["best", *plate.SIDES, "side"])},
        lambda: {"do": "size", **who, "percent": n(40, 160)},
        lambda: {"do": "size", **who, "longest_mm": n(10, 90)},
        lambda: {"do": "size", **who, "mm": r.choice([[None, n(5, 50), None], [n(5, 50), n(5, 50), n(5, 50)], [1, 2], "big"])},
        lambda: {"do": "mirror", **who, "axis": r.choice(["x", "y", "z", "w"])},
        lambda: {"do": "copy", **who, "count": r.choice([1, 2, 3, 500])},
        lambda: {"do": "remove", **who} if many > 1 else {"do": "arrange"},
        lambda: {"do": "rename", **who, "name": r.choice(["A_new-name.stl", "", "Zoë", "Part 1"])},
        lambda: {"do": "arrange", **({"gap": n(0, 20)} if r.random() < .5 else {})},
        lambda: {"do": "color", **who, "color": color, **({"part": r.choice([1, 2, "lid"])} if r.random() < .3 else {})},
        lambda: {"do": "paint", **who, "color": color, "where": where},
        lambda: {"do": "paint", **who, "color": "#2a9d8f", "where": {"from_mm": n(0, 10), "to_mm": n(10, 30)}},
        lambda: {"do": "cut", **who, "axis": axis, "at": n(0, 30), "keep": r.choice(["both", "both", "low", "high", "none"]), "pegs": r.random() < .4},
        lambda: {"do": "split", **who},
        lambda: {"do": "join", "objects": [0, r.randrange(many)] if many > 1 else [0]},
        lambda: {"do": "explode"}, lambda: {"do": "move", "object": "nobody"}, lambda: {"do": "move", **who, "z": 3}, lambda: {"do": "turn", **who},
    ])()


@pytest.mark.parametrize("seed", SEEDS)
def test_the_same_steps_leave_the_same_plate(sides, seed):
    r = random.Random(seed)
    said = set()
    for _ in range(3):
        assert sides.start(r.choice(SOURCES), r.choice(["h3c", "a1", "H3C"]), r.choice([None, "My plate_2"]))
        for k in range(14):
            now = plate._raw(sides.out(1), sides.ids[1])["objects"]
            ops = [_step(r, len(now)) for _ in range(r.choice([1, 1, 2]))] if now else [{"do": "add", "source": SOURCES[0]}]
            for op in ops:                              # a round shape lies equally well on many sides
                if op.get("side") == "best" and any(os.path.getsize(plate.file_of(sides.out(1), q["shape"], "mesh")) > 600 for o in now for q in o["parts"]):
                    op["side"] = "top"
            if len(now) > 14:
                ops = [{"do": "remove", "object": 0}] * 8
            if why := sides.go(ops, f"seed {seed} step {k}: {ops}"):
                said.add(why)
    assert said


def test_filling_and_an_open_shape(sides):
    sides.start("file:block.stl", "a1")
    sides.go([{"do": "turn", "axis": "z", "degrees": 20}, {"do": "fill"}], "fill")
    assert len(sides.same()["objects"]) > 9
    sides.start("file:open.stl")
    sides.go([{"do": "cut", "at": 5}], "open")
    for x in ("file:none.stl", "print:gone", "design:x", "../x", "file:"):
        sides.start(x)
    assert not sides.start("file:block.stl", "nonsense")


def test_a_design_in_its_colors_and_words_that_come_back(sides):
    for on, out in enumerate(map(sides.out, (0, 1))):
        tools.make("name_sign", {"text": "Mia"}, name="sign", out=os.path.join(out, "_designs"))
        tools.make("lidded_box", {}, name="box", out=os.path.join(out, "_designs"))
    for d in ("design:sign", "design:box"):
        assert sides.start(d)
        assert len(sides.same()["colors"]) >= 1
    sides.start("file:block.stl")
    sides.go([{"do": "paint", "color": "#2a9d8f", "where": {"from_mm": 5, "to_mm": 9}}, {"do": "turn", "axis": "x", "degrees": 90}, {"do": "mirror", "axis": "y"}, {"do": "move", "x": 90, "y": 80}], "paint")
    names = sides.each(lambda on, out: plate.as_upload(out, sides.ids[on], "block"))
    assert names[0] == names[1] and os.path.isfile(os.path.join(sides.out(1), "_uploads", names[1]))
    a, b = (trimesh.load(os.path.join(sides.out(on), "_uploads", names[on])) for on in (0, 1))
    near([a.volume / 50, *a.bounds.ravel()], [b.volume / 50, *b.bounds.ravel()])
    on_top = trimesh.creation.box((10, 10, 2)).apply_translation((0, 0, 16))
    sides.file("words.stl", trimesh.boolean.union([trimesh.creation.box((60, 40, 30)), on_top]).export)
    sides.go([{"do": "swap", "upload": "words.stl"}], "swap")
    sides.go([{"do": "swap", "upload": "../words.stl", "made": "gone"}], "swap")
    assert sides.each(lambda on, out: plate.as_upload(out, sides.ids[on], "block")) == ["words.stl"] * 2


def _written(path):
    """The 3MF, with its triangles as numbers and everything else as it is."""
    with zipfile.ZipFile(path) as z:
        root = etree.fromstring(z.read("3D/3dmodel.model"))
        read = lambda n: z.read(n).decode()
        rest = [read("Metadata/model_settings.config"), json.loads(read("Metadata/project_settings.config")), sorted(z.namelist())]
    places = [[float(x) for x in i.get("transform").split()] for i in root.iter("{*}item")]
    paint = [sum(1 for t in o.iter("{*}triangle") if t.get("paint_color")) for o in root.iter("{*}object")]
    return [rest, places, paint, [[len(list(o.iter(k))) for k in ("{*}vertex", "{*}triangle", "{*}component")] for o in root.iter("{*}object")]]


def test_the_file_that_is_sliced_and_reading_it_again(sides):
    sides.start("file:block.stl")
    sides.go([{"do": "copy"}], "copy")
    assert not sides.go([{"do": "paint", "object": 0, "color": "#2a9d8f", "where": {"from_mm": 10, "to_mm": 14}}, {"do": "rename", "object": 1, "name": 'A "b" & <c>'},
              {"do": "color", "object": 1, "color": "#e63946"}, {"do": "mirror", "object": 0, "axis": "x"}, {"do": "turn", "object": 1, "degrees": 33},
              {"do": "color", "object": 0, "color": "#111111"}, {"do": "paint", "object": 0, "color": "#e63946", "where": {"at": [150, 160, 30], "radius": 9}}, {"do": "arrange"}], "build")
    got = sides.each(lambda on, out: plate._to_slice(out, sides.ids[on], None))
    assert got[0]["filaments"] == got[1]["filaments"] and len(got[0]["filaments"]) == 2, got[0]["filaments"]
    near(_written(got[0]["path"]), _written(got[1]["path"]), off=1e-3)
    os.replace(got[0]["path"], os.path.join(sides.out(0), "_uploads", "again.3mf"))
    os.replace(got[1]["path"], os.path.join(sides.out(1), "_uploads", "again.3mf"))
    assert sides.start("file:again.3mf")
    assert sides.each(lambda on, out: [p["name"] for p in plate.every(out)])[0] == ["again", "block"]
    shot = sides.each(lambda on, out: plate.picture(out, sides.ids[on], close=True))
    from PIL import Image
    a, b = (np.asarray(Image.open(p).convert("RGB")).astype(int) for p in shot)
    assert a.shape == b.shape and np.abs(a - b).mean() < 1.5


def _other_3mf(path, unit="millimeter", *, item='objectid="9"', colors=True, extra=""):
    v = "".join('<vertex x="%g" y="%g" z="%g"/>' % tuple(p) for p in trimesh.creation.box((2, 2, 2)).vertices)
    fs = trimesh.creation.box((2, 2, 2)).faces
    t = "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"' + (f' pid="5" p1="{i % 3}"' if colors else ' paint_color="%s"' % ["", "4", "8", "0c"][i % 4]) + "/>" for i, (a, b, c) in enumerate(fs))
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("3D/3dmodel.model", f'''<?xml version="1.0"?><model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
            xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02"><resources><m:colorgroup id="5"><m:color color="#FF0000FF"/><m:color color="#00ff00"/><m:color color="#0000FF"/></m:colorgroup>
            <object id="1" {'pid="5" pindex="1"' if colors else ''}><mesh><vertices>{v}</vertices><triangles>{t}</triangles></mesh></object>
            <object id="9" name="Both"><components><component objectid="1"/><component objectid="1" transform="-1 0 0 0 1 0 0 0 1 5 0 0"/></components></object></resources>
            <build><item {item}/><item objectid="1" transform="2 0 0 0 2 0 0 0 2 20 0 0"/><item objectid="1" printable="0"/></build></model>''')
        if not colors:
            z.writestr("Metadata/project_settings.config", '{"filament_colour": ["#112233FF", "#445566", "oops"]}')
            z.writestr("Metadata/model_settings.config", '<config><object id="1"><metadata key="name" value="Small &amp; red"/><metadata key="extruder" value="2"/></object></config>')
        if extra:
            z.writestr("Metadata/model_settings.config", extra)


@pytest.mark.parametrize("how", [{}, {"unit": "inch"}, {"colors": False}, {"item": 'objectid="7"'}, {"item": 'objectid="9" transform="1 2"'}, {"item": ""},
                                 {"extra": '<config><object id="9"><part id="1" subtype="negative_part"/></object></config>'}, {"extra": "<config"}])
def test_files_of_other_programs(sides, how):
    sides.file("other.3mf", lambda p: _other_3mf(p, **how))
    got = sides.each(lambda on, out: plate.start(out, "file:other.3mf", "h3c"))
    if isinstance(got[0], str):
        assert isinstance(got[1], str) and got[0].partition(" (")[0] == got[1], how      # Python names the kind of damage
        return
    sides.ids = [p["id"] for p in got]
    sides.same(how)


def test_names(sides):
    for n in ("a_b-c.STL", "my-part.3mf", "My part-2.stl", "x" * 80, "../q.obj", "  a  ", "é_ß.stl"):
        got = sides.each(lambda on, out: plate.start(out, "file:block.stl", name=n)["name"])
        assert got[0] == got[1], n


def test_only_what_makes_sense_is_saved(sides):
    sides.start("file:block.stl")
    was = plate._raw(sides.out(1), sides.ids[1])
    bad = [lambda p: p.pop("colors"), lambda p: p["objects"][0].update(turn=[0, 0, 0, 2]), lambda p: p["objects"][0].update(size=[0, 1, 1]), lambda p: p["objects"][0].update(id="A"),
           lambda p: p["objects"][0]["parts"][0].update(color=7), lambda p: p["objects"][0]["parts"][0].update(shape="../../x"), lambda p: p["objects"][0]["parts"][0].update(paint="abcdef0"),
           lambda p: p["objects"].append(p["objects"][0]), lambda p: p["objects"][0].update(parts=[]), lambda p: p.update(colors=[]), lambda p: p["colors"][0].update(color="blue"),
           lambda p: p["objects"][0].update(at=[1, 1e9]), lambda p: p["objects"][0].update(at=[1])]
    good = [lambda p: p["objects"][0].update(at=[50, 60], locked=True, upload="../up.stl", name="x" * 90), lambda p: p.update(name="New_name.stl"), lambda p: p["colors"].append({"color": "#ABCDEF99", "slot": [0, 1], "label": "A1"})]
    for n, do in enumerate(bad + good):
        def put(on, out):
            now = plate._raw(out, sides.ids[on])
            new = json.loads(json.dumps(now))
            do(new)
            got = plate.put(out, sides.ids[on], now["rev"], new)
            return {k: v for k, v in got.items() if k not in ("id", "changed", "objects")} | {"objects": [{k: v for k, v in o.items() if k != "id"} for o in got["objects"]]}
        got = sides.each(put)
        if isinstance(got[0], str):
            assert got[0] == got[1], n
        else:
            near(*got, n)
        assert isinstance(got[1], str) == (n < len(bad)), n
    assert was["rev"] + len(good) == plate._raw(sides.out(1), sides.ids[1])["rev"]
    assert "somewhere else" in sides.each(lambda on, out: plate.put(out, sides.ids[on], 1, {}))[1]
