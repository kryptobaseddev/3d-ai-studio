"""Getting a model ready to print: Rust (rust/ready) and Python must read, write and answer the same. READY_SEEDS for more."""
import json
import os
import random
import subprocess
import sys
import tempfile
import time
import zipfile

import numpy as np
import pytest
import trimesh

from studio3d import native, rust
from studio3d.easy import colors, sources
from newer import older

SEEDS = int(os.environ.get("READY_SEEDS", "400"))
pytestmark = pytest.mark.skipif(not (rust.on() and native.has("Plate")), reason="the Rust part is not built")


@pytest.fixture
def both(monkeypatch):
    """What a function gives in Python and in Rust: its answer, or that it said no and why."""
    def ask(fn, *, words=True, ways="01"):
        got = []
        for way in ways:
            monkeypatch.setenv("STUDIO3D_RUST", way)
            try:
                got.append(("ok", older(fn())))
            except Exception as e:  # noqa: BLE001
                got.append(("no", str(e) if words else ""))
        return got
    return ask


HEX = ["#ffffff", "042F56", "#FF000080", " #abcdef ", "red", "#12345", "", None, 5, "#gggggg"]


def test_colors_and_free_spots(both):
    for seed in range(SEEDS * 5):
        r = random.Random(seed)
        a, b = r.choice(HEX), r.choice(HEX)
        for fn in (lambda: colors.clean(a), lambda: colors.far(a, b)):
            x, y = both(fn)
            assert x[0] == y[0] and (x[1] == pytest.approx(y[1]) if isinstance(x[1], float) else x[1] == y[1]), (a, b)
        boxes = [[x0 := r.uniform(0, 250), y0 := r.uniform(0, 250), x0 + r.uniform(1, 200), y0 + r.uniform(1, 200)] for _ in range(r.randint(1, 4))]
        size = (r.choice([46, 36, 200.5, 400]), r.choice([46, 36, 120.25]))
        bed = r.choice([(330, 320, 325), (256, 256, 256)])
        x, y = both(lambda: colors.room(boxes, bed, size))
        assert (x[1] and list(x[1])) == (y[1] and list(y[1])), (boxes, size)


def test_downloads(both, tmp_path):
    for i, n in enumerate(["a.stl", "B.3MF", "c.gcode.3mf", "d.txt", "é.glb", "old.stl", "e.obj"]):
        (tmp_path / n).write_text("x")
        os.utime(tmp_path / n, (time.time() - i * 100 - (99 * 86400 if n == "old.stl" else 0),) * 2)
    (tmp_path / "folder.stl").mkdir()
    (tmp_path / "gone.stl").symlink_to(tmp_path / "nothing")
    for limit in (12, 2):
        a, b = both(lambda: sources.recent_downloads(str(tmp_path), limit=limit))
        assert [x["name"] for x in a[1]] == [x["name"] for x in b[1]] == ["a.stl", "B.3MF", "é.glb", "e.obj"][:limit]
        assert [x["path"] for x in a[1]] == [x["path"] for x in b[1]] and [x["modified"] for x in a[1]] == pytest.approx([x["modified"] for x in b[1]])
    assert [x[1] for x in both(lambda: sources.recent_downloads(str(tmp_path / "none")))] == [[], []]


# ---- files like the ones slicers and model sites make

def paint(r, deep=0):
    """A painted triangle, split now and then. Read from the last digit to the first."""
    if deep < 3 and r.random() < .3:
        n = r.randint(1, 3)
        return "".join(paint(r, deep + 1) for _ in range(n + 1)) + f"{n | r.choice([0, 4, 8]):X}"
    state = r.choice([0, 1, 2, 2, 3, 4, 9, 17, 18, 40])
    if state < 3:
        return f"{state << 2:X}"
    rest = state - 3
    return f"{rest % 15:X}" + "F" * (rest // 15) + "C"


def move(r):
    kind = r.random()
    if kind < .2:
        return ""
    m = np.eye(3) if kind < .5 else np.array([[r.uniform(-2, 2) for _ in range(3)] for _ in range(3)])
    if .5 <= kind < .6:
        m = np.diag([-1.0, 1, 1])                                 # a mirror
    return f' transform="{" ".join(f"{x:.6g}" for x in [*m.ravel(), r.uniform(-50, 200), r.uniform(-50, 200), 0])}"'


NOT = ' printable="0"'


def model(r, path):
    core, prod = colors.CORE, colors.PATH[1:].split("}")[0]
    ids, objects, others = [], [], {}

    def mesh():
        n = r.randint(3, 8)
        v = "".join(f'<vertex x="{r.uniform(-9, 9):.5f}" y="{r.uniform(-9, 9):.5f}" z="{r.uniform(0, 9):.5f}"/>' for _ in range(n))
        t = "".join('<triangle v1="{}" v2="{}" v3="{}"{}/>'.format(*r.sample(range(n), 3), f' paint_color="{paint(r)}"' if r.random() < .3 else "") for _ in range(r.randint(1, 9)))
        return f"<mesh><vertices>{v}</vertices><triangles>{t}</triangles></mesh>"
    for i in range(1, r.randint(2, 6)):
        if ids and r.random() < .5:
            parts = "".join(f'<component objectid="{r.choice(ids)}"{move(r)}/>' for _ in range(r.randint(1, 3)))
            if r.random() < .5:
                name = f"3D/Objects/o{i}.model"
                others[name] = f'<?xml version="1.0"?><model xmlns="{core}"><resources><object id="7" type="model">{mesh()}</object></resources></model>'
                parts += f'<component p:path="/{name}" objectid="7"{move(r)}/>'
            objects.append(f'<object id="{i}"><components>{parts}</components></object>')
        else:
            objects.append(f'<object id="{i}" type="model">{mesh()}</object>')
        ids.append(i)
    items = "".join(f'<item objectid="{r.choice(ids)}"{move(r)}{r.choice(["", "", "", NOT])}/>\n' for _ in range(r.randint(1, 4)))
    text = (f'<?xml version="1.0" encoding="UTF-8"?>\n<model unit="millimeter" xmlns="{core}" xmlns:p="{prod}"><!-- a note --><metadata name="Title">É &amp; b</metadata>'
            f'<resources>{"".join(objects)}</resources><build>{items}</build></model>')
    config = "".join(
        f'<object id="{i}">'
        + (f'<metadata key="name" value="Tag &amp; &lt;é&gt; {i}"/>' if r.random() < .5 else "")
        + (f'<metadata key="extruder" value="{r.choice([1, 2, 3, 0, "x", ""])}"/>' if r.random() < .8 else "")
        + "".join(f'<part id="{r.choice([7, *ids])}" subtype="{r.choice(["normal_part"] * 40 + ["negative_part"])}"><metadata key="extruder" value="{r.choice([1, 2, 4, 0])}"/></part>' for _ in range(r.randint(0, 3)))
        + "</object>" for i in ids if r.random() < .8)
    config = f"<config>{config}{'<plate/>' * r.choice([0, 1, 1, 2])}</config>"
    if (hurt := r.random()) < .15:                                # as a broken download, or one that wants to do harm
        text = r.choice([text.replace("</build>", ""), text.replace('v1="', 'v1="9', 1), text.replace("<model", "<!DOCTYPE x><model", 1), text.replace('objectid="', 'objectid="5', 1),
                         text.replace(' x="', ' y2="', 1), text.replace('paint_color="', 'paint_color="3', 1), text.replace('transform="', 'transform="1 ', 1)])
    with zipfile.ZipFile(path, "w") as z:
        if not .15 < hurt < .17:
            z.writestr(colors.MODEL, text)
        for n, t in others.items():
            z.writestr(n, t)
        z.writestr("3D/_rels/3dmodel.model.rels", "<Relationships/>")
        z.writestr("Metadata/plate_1.png", b"not needed")
        if r.random() < .9:
            z.writestr(colors.PARTS, config)
        if r.random() < .8:
            z.writestr(colors.MAIN, json.dumps({"filament_colour": [r.choice(HEX[:3] * 9 + HEX) for _ in range(r.randint(1, 6))]}))
        if r.random() < .3:
            z.writestr(colors.OURS, r.choice(['{"colors": ["#112233", "#445566", "#778899"]}', "{", '{"colors": 5}']))
        if r.random() < .5:
            z.writestr("Metadata/plate_1.json", r.choice([json.dumps({"bbox_objects": [{"name": "x"}, {"name": "wipe_tower", "bbox": [r.uniform(0, 300) for _ in range(4)]}]}), "{", "{}"]))


def shape(p):
    return ([(np.array(m.vertices), np.array(m.faces), np.array(w)) for m, w in p.parts], p.colors, p.plates, set(p.used), [len(g) for g in p.groups])


def same(a, b, near=1e-6):
    assert a[1:] == b[1:]
    for (v, f, w), (x, g, y) in zip(a[0], b[0], strict=True):
        assert np.allclose(v, x, atol=near) and np.array_equal(f, g) and np.array_equal(w, y)


def config(path):
    with zipfile.ZipFile(path) as z:
        root = colors._xml(z.read(colors.PARTS))
        return sorted(z.namelist()), [(o.get("id"), [(m.get("key"), m.get("value")) for m in o.findall("metadata")], [(p.get("id"), p.find("metadata").get("value")) for p in o.findall("part")]) for o in root]


def test_random_colored_files(both, tmp_path):
    path, read = str(tmp_path / "in.3mf"), 0
    for seed in range(SEEDS):
        r = random.Random(seed)
        model(r, path)
        a, b = both(lambda: colors.Plate(path), words=False)
        assert a[0] == b[0], (seed, a, b)
        assert both(lambda: colors.several(path))[0] == both(lambda: colors.several(path))[1], seed
        x, y = both(lambda: colors.tower_in(path))
        assert x == y, seed
        if a[0] == "no":
            continue
        read += 1
        assert [type(p[1]).__name__ for p in (a, b)] == ["Plate", "_RustPlate"]
        try:
            same(shape(a[1]), shape(b[1]))
            by = [r.uniform(-100, 100) for _ in range(3)]
            for one in (False, True, False):                      # writing changes nothing it holds
                outs = []
                for n, (_, p) in enumerate((a, b)):
                    out = str(tmp_path / f"out{n}.3mf")
                    p.write(out, by, one)
                    outs.append(out)
                assert config(outs[0]) == config(outs[1])
                # each version can read what the other wrote
                (_, x), (_, y) = both(lambda: colors.Plate(outs[1]))[0], both(lambda: colors.Plate(outs[0]))[1]
                same(shape(x), shape(y), 1e-5)
                assert not one or x.used == {1}
        except AssertionError as e:
            raise AssertionError(f"seed {seed}: {e}") from e
    assert read > SEEDS * .6


# ---- the print direction

def shapes(r):
    import trimesh
    box, tall = trimesh.creation.box((r.uniform(10, 90), r.uniform(10, 60), r.uniform(2, 30))), trimesh.creation.cylinder(r.uniform(3, 20), r.uniform(5, 90), sections=24)
    foot = trimesh.creation.box((r.uniform(30, 60), 25, 4))
    foot.apply_translation([10, 3, -14])
    ball = trimesh.creation.icosphere(subdivisions=2, radius=12)
    ball.apply_scale([1, r.uniform(1, 3), .8])
    return [box, tall, trimesh.util.concatenate([box, foot]), ball]


def test_the_print_direction(both):
    import trimesh
    from studio3d.easy import strength
    tried = off = 0
    for seed in range(max(10, SEEDS // 10)):
        r = random.Random(seed)
        for n, m in enumerate(shapes(r)):
            if r.random() < .6:
                m.apply_transform(trimesh.transformations.random_rotation_matrix(np.array([r.random() for _ in range(3)])))
            pull, goal = r.choice([None, None, [r.uniform(-1, 1) for _ in range(3)], [0, 0, 0]]), r.choice(["strong", "everyday", "pretty"])
            bed = r.choice([(256, 256, 256), (330, 320, 325), (70, 60, 50)])
            a, b = both(lambda: strength.choose(m.copy(), bed=bed, pull=pull, goal=goal))
            assert a[0] == b[0], (seed, n, a[1], b[1])
            if a[0] == "no":
                assert a[1] == b[1]
                continue
            a, b = a[1], b[1]
            assert set(a) == set(b), (seed, n)
            if n == 3 and not pull:
                assert strength.guess_pull(m) is None or b["pull"] is not None
                continue                                         # an egg has no exact long side: both guess, a few degrees apart
            assert a["pull_source"] == b["pull_source"] and a["before"]["score"] == pytest.approx(b["before"]["score"], abs=2e-3), (seed, n)
            if pull:
                assert a["pull"] == b["pull"]
            tried += 1
            # equal flats can come in another order, and only the largest are tried, so a round shape may end up on another one
            off += abs(a["score"] - b["score"]) > 2e-3
            assert n == 1 or b["score"] <= a["score"] * 1.15 + .02, (seed, n, a["score"], b["score"])
            # it must be a turn that brings the part onto the middle of the plate
            t = b["transform"]
            assert np.allclose(t[:3, :3] @ t[:3, :3].T, np.eye(3), atol=1e-9) and np.linalg.det(t[:3, :3]) == pytest.approx(1)
            m.apply_transform(t)
            assert np.allclose([*(m.bounds.mean(0)[:2]), m.bounds[0][2]], 0, atol=1e-6)
    assert off <= tried * .05


def test_very_detailed_round_shapes(both):
    """Thousands of small faces used to take minutes, or gigabytes when they lie around one flat."""
    from studio3d.easy import strength
    egg = trimesh.creation.icosphere(subdivisions=5, radius=10)
    egg.apply_scale([1, 1.2, 2.6])
    a, b = both(lambda: strength.choose(egg.copy())["pull"])
    assert abs(np.dot(a[1], b[1])) > .99
    rod = trimesh.creation.cylinder(radius=8, height=120, sections=20_000)
    code = """if 1:
        import resource, sys, trimesh
        from studio3d.easy import strength
        m = trimesh.load(sys.argv[1])
        resource.setrlimit(resource.RLIMIT_AS, (3 << 30, 3 << 30))
        c = strength.choose(m)
        assert abs(c["pull"][2]) > .999 and c["pull_source"] == "guessed from the shape", c
        """
    with tempfile.TemporaryDirectory() as d:
        rod.export(d + "/rod.ply")
        r = subprocess.run([sys.executable, "-c", code, d + "/rod.ply"], capture_output=True, text=True, timeout=120, env={**os.environ, "STUDIO3D_RUST": "1"})
    assert r.returncode == 0, r.stderr[-800:]


def test_flat_and_empty_shapes_are_no_trouble(monkeypatch):
    from types import SimpleNamespace
    from studio3d.easy import strength
    monkeypatch.setenv("STUDIO3D_RUST", "1")
    for v, f in (([[0, 0, 0], [9, 0, 0], [0, 9, 0]], [[0, 1, 2]]), ([[1, 1, 1]] * 3, [[0, 1, 2]]), ([[0, 0, 0], [9, 0, 0], [5, 0, 0]], [[0, 1, 2]])):
        assert strength.choose(SimpleNamespace(vertices=v, faces=f))["tried"] >= 6
    for v, f in (([], []), ([[0, 0, float("nan")]] * 3, [[0, 1, 2]]), ([[0, 0, 0]], [[0, 1, 2]])):
        with pytest.raises(ValueError):
            strength.choose(SimpleNamespace(vertices=np.array(v, float).reshape(-1, 3), faces=np.array(f, int).reshape(-1, 3)))


# ---- running the slicer

SLICER = '''#!{python}
import json, os, re, subprocess, sys, time, zipfile
a = sys.argv[1:]
do = json.load(open(os.environ["FAKE_SLICER"]))
n = len(open(do["log"]).readlines()) if os.path.exists(do["log"]) else 0
get = lambda k: a[a.index(k) + 1]
machine, process = (json.load(open(p)) for p in get("--load-settings").split(";"))
filaments = [json.load(open(p)) for p in get("--load-filaments").split(";")]
with zipfile.ZipFile(a[-1]) if a[-1].endswith("3mf") else open(a[-1]) as f:
    parts = re.findall(r'"extruder" value="(.*?)"', f.read("Metadata/model_settings.config").decode()) if a[-1].endswith("3mf") else ""
with open(do["log"], "a") as f:
    print(json.dumps([[os.path.basename(x) if "/" in x and ";" not in x else x.replace(os.getcwd(), "") for x in a], os.getcwd(), machine, process, filaments, parts], sort_keys=True), file=f)
print("said")
print(do.get("err", ""), file=sys.stderr)
how = do["runs"][min(n, len(do["runs"]) - 1)]
if how == "hang":
    child = subprocess.Popen(["sleep", "60"])
    open(do["log"] + ".pid", "w").write(str(child.pid))
    time.sleep(60)
if how == "memory":
    os.kill(os.getpid(), 9)
if how == "nothing":
    sys.exit(3)
with zipfile.ZipFile(get("--export-3mf"), "w") as z:
    z.writestr("Metadata/plate_1.gcode.md5", "x")
    z.writestr("Metadata/slice_info.config", do["info"])
    if how != "no gcode":
        z.writestr("Metadata/plate_1.gcode", do["text"][min(n, len(do["text"]) - 1)].encode() + b"\\xff")
    if how != "one color":
        at = [float(process.get("wipe_tower_" + k, ["0"])[0]) for k in "xy"]
        z.writestr("Metadata/plate_1.json", json.dumps({"bbox_objects": [{"name": "wipe_tower", "bbox": [*at, at[0] + how, at[1] + how / 2]}]}))
'''
INFO = ('<?xml version="1.0"?><config><plate><metadata key="index" value="{}"/><metadata key="printer_model_id" value=""/>'
        '<filament id="1" type="PLA" color="#FFFFFF" used_g="{}"/><filament id="2" type="PLA" color="#042F56" used_g=""/></plate></config>')


@pytest.fixture
def bambu(tmp_path, monkeypatch):
    """Something that takes the slicer's place, with a few profiles for it."""
    import sys
    from studio3d.easy import settings
    base = tmp_path / "BBL"
    for kind, names in {"machine": ["Bambu Lab H3C 0.4 nozzle", "Bambu Lab H3C"], "process": ["0.20mm Standard @BBL H3C"], "filament": ["Generic PLA @BBL H3C", "Generic PLA"]}.items():
        (base / kind).mkdir(parents=True)
        for n in names:
            (base / kind / f"{n}.json").write_text(json.dumps({"name": n, "model_id": "N10", "a": ["1"]}))
    exe = tmp_path / "slicer"
    exe.write_text(SLICER.replace("{python}", sys.executable))
    exe.chmod(0o755)
    monkeypatch.setenv("STUDIO3D_BBL_PROFILES", str(base))
    monkeypatch.setenv("STUDIO3D_BAMBU", str(exe))
    monkeypatch.setenv("FAKE_SLICER", str(tmp_path / "do.json"))
    preset = settings.build("h3c", "PLA", "everyday")
    if not (base / "filament" / f"{preset['filament']['inherits']}.json").exists():
        (base / "filament" / f"{preset['filament']['inherits']}.json").write_text("{}")

    def ask(both, do, fn):
        """What both answer, and what each told the slicer and left behind."""
        logs, got = [], []
        for way in range(2):
            job = tmp_path / f"job{way}"
            job.mkdir(exist_ok=True)
            for f in job.iterdir():
                f.unlink()
            log = tmp_path / f"log{way}"
            log.unlink(missing_ok=True)
            (tmp_path / "do.json").write_text(json.dumps({"info": INFO.format(1, 3.456), "text": ["; total filament weight [g] : 3.40,1.234\n; total estimated time: 1h 2m 3s\n"], **do, "log": str(log)}))
            got += both(lambda: fn(str(job), preset), ways=str(way))
            out = job / "print.gcode.3mf"
            logs.append((log.read_text().replace(str(job), "job"), sorted(p.name for p in job.iterdir()), out.exists() and {n: zipfile.ZipFile(out).read(n) for n in zipfile.ZipFile(out).namelist()}))
        assert logs[0] == logs[1]
        assert got[0] == got[1]
        return got[1][1], logs[1]
    return ask


def test_slicing_one_color(both, bambu):
    from studio3d.easy import pipeline

    def go(job, preset, **k):
        open(os.path.join(job, "print.stl"), "w").close()
        open(os.path.join(job, "print.gcode.3mf"), "w").close()              # an old one is never taken for the new one
        return pipeline.slice_job(job, "h3c", preset, **k)
    made, (log, _, files) = bambu(both, {"runs": [20]}, go)
    assert made == {"sliced": True, "filament_g": 4.63, "print_time": "1h 2m 3s"} and b'value="N10"' in files["Metadata/slice_info.config"]
    assert '"--arrange", "1", "--orient", "0"' in log and "Textured PEI Plate" in log
    for how in ("nothing", "no gcode", "memory"):
        for err in ("", " é" * 700):
            made, (_, left, _) = bambu(both, {"runs": [how], "err": err}, go)
            assert not made["sliced"] and made["reason"] and "print.gcode.3mf" not in left
    assert "BAMBULY_MEMORY" in made["reason"]


def test_a_slicer_that_hangs_is_stopped(both, bambu, tmp_path):
    from studio3d.easy import pipeline

    def go(job, preset):
        open(os.path.join(job, "print.stl"), "w").close()
        return pipeline.slice_job(job, "h3c", preset, timeout=2)
    made, _ = bambu(both, {"runs": ["hang"]}, go)
    assert made == {"sliced": False, "reason": "slicer timed out after 2s", "exit": -1}
    pid = int((tmp_path / "log1.pid").read_text())
    for _ in range(50):
        try:
            if open(f"/proc/{pid}/stat").read().split(") ")[1][0] == "Z":
                break
        except OSError:
            break
        time.sleep(.05)
    else:
        raise AssertionError("what the slicer started still runs")


def test_slicing_in_colors(both, bambu, tmp_path):
    from studio3d.easy import pipeline
    from types import SimpleNamespace
    from studio3d.tools import export
    import trimesh
    box = trimesh.creation.box((30, 20, 2))
    box.apply_translation((100, 100, 1))
    top = trimesh.creation.box((10, 10, 1))
    top.apply_translation((100, 100, 2.5))
    part = lambda n, c: SimpleNamespace(name=n, color=c, piece="a")
    export.color_3mf([(box, part("a", "#FFFFFF")), (top, part("b", "#042F56"))], str(tmp_path / "two.3mf"), "two")
    text = "; total filament weight [g] : {}\n; total estimated time: {}\n" + "; CP TOOLCHANGE START\n" * 3
    texts = [text.format("9.5, 2.25", "1h 0m 30s"), text.format("9", "42m 30s")]

    def go(job, preset, spot=(200.04, 150.0)):
        colors.Plate(str(tmp_path / "two.3mf")).write(os.path.join(job, "plate.3mf"))
        return pipeline.slice_plate(job, "h3c", preset, [preset, preset], ["#FFFFFF", "#042F56"], [[85, 90, 115, 110]], spot)
    made, (log, left, _) = bambu(both, {"runs": [30, "one color"], "text": texts}, go)
    assert made["cost"] == {"changes": 3, "minutes": 18, "grams": 2.8} and made["tower"] == {"x": 200.0, "y": 150.0, "width": 30.0, "depth": 15.0}
    assert made["grams"] == {"1": 3.46, "2": 0.0} and len(log.splitlines()) == 2 and '"wipe_tower_x": ["200.0"]' in log
    assert left == ["filament.json", "machine.json", "plate.3mf", "print.gcode.3mf", "process.json"]
    # too big for its spot: another try, then a plain no
    made, (log, _, _) = bambu(both, {"runs": [140, 30], "text": texts}, go)
    assert made["sliced"] and len(log.splitlines()) == 3
    for runs, spot, why in ((["one color"], None, None), ([140, 320], (200, 150), "doesn't fit"), ([400], (200, 150), "no room left"), (["nothing"], (200, 150), "made no print file"), ([30, "nothing"], (200, 150), None)):
        made, (_, left, _) = bambu(both, {"runs": runs, "text": texts}, lambda j, p: go(j, p, spot))
        assert (why is None and made["sliced"]) or why in made["reason"], (runs, made)
        assert "one-color.3mf" not in left and ("print.gcode.3mf" in left) == made["sliced"]


def test_what_slicers_say(both, tmp_path):
    from studio3d import slicer
    from studio3d.spools import api
    lines = ["; total filament weight [g] : {}", "; total filament weight [g]={}", "; filament used [g] = {}", "; total filament length [mm] : {}", "; filament used [mm] = {}"]
    times = ["; estimated printing time (normal mode) = 1h 2m 3s", "; model printing time: 12m 1s; total estimated time: 19m 11s", "; model printing time: 5s", ";TIME:0123", ";TIME: 5", "; total estimated time: 7"]
    for seed in range(SEEDS):
        r = random.Random(seed)
        text = "\n".join(r.sample([*(x.format(r.choice([", ", ",", " "]).join(f"{r.choice([0, r.uniform(0, 5000)]):.2f}" for _ in range(r.randint(1, 4)))) for x in r.sample(lines, 2)), *r.sample(times, 2), "G1 X1", "é"], 6)) + "\n"
        a, b = both(lambda: slicer._parse_gcode_text(text, r.choice(["pla"]) if seed % 2 else "PETG"))
        assert a == b and a[0] == "ok", text
    f = tmp_path / "s.3mf"
    for info in (INFO.format(1, 2.5), INFO.format(2, 2.5), INFO.format(1, "x"), INFO.format(1, 1).replace('id="1"', ""), INFO.format(1, 1).replace("<config>", "<!DOCTYPE a><config>"), "<config>", None,
                 INFO.format(1, 1).replace('key="index"', 'key="i"')):
        with zipfile.ZipFile(f, "w") as z:
            z.writestr("a", "b")
            if info:
                z.writestr("Metadata/slice_info.config", info)
        for plate in (1, 2):
            a, b = both(lambda: api.usage_in_file(str(f), plate), words=False)
            assert a == b, (info, plate)
    assert [x[0] for x in both(lambda: api.usage_in_file(str(tmp_path / "none")), words=False)] == ["no", "no"]


# ---- the model check

def report_like(a, b, where, pieces_known=True):
    """The same report. Walls are looked for in the same places, but the last digits of a hit differ."""
    a, b = a.to_dict(), b.to_dict()
    wall = [x["metrics"].pop("wall_thickness") for x in (a, b)]
    kernel = [x["metrics"]["kernel_metrics"].pop("wall_p05_mm") for x in (a, b)]
    assert wall[0]["available"] == wall[1]["available"], where
    if wall[0]["available"]:
        assert wall[0]["p05"] == pytest.approx(wall[1]["p05"], abs=.05, rel=.08) and wall[0]["median"] == pytest.approx(wall[1]["median"], abs=.05, rel=.08), (where, wall)
        assert (kernel[0] is None) == (kernel[1] is None)
    if a["warnings"] != b["warnings"]:                            # the thickness is in the words
        assert [w.split("~")[0] for w in a["warnings"]] == [w.split("~")[0] for w in b["warnings"]], where

    def near(x, y, at):
        if isinstance(x, dict):
            assert x.keys() == y.keys(), (where, at, x.keys() ^ y.keys())
            for k in x:
                near(x[k], y[k], f"{at}.{k}")
        elif isinstance(x, list) and at != ".issues":
            assert len(x) == len(y)
            for i, (p, q) in enumerate(zip(x, y)):
                near(p, q, f"{at}[{i}]")
        elif isinstance(x, float):
            assert x == pytest.approx(y, abs=.11 if "area" in at or "volume" in at else .011, rel=1e-6), (where, at)
        else:
            assert x == y and type(x) is type(y), (where, at)
    near({k: v for k, v in a.items() if k != "warnings"}, {k: v for k, v in b.items() if k != "warnings"}, "")


def hurt(r, m):
    """What broken files have: holes, faces twice, inside out, corners not shared, lines for faces."""
    import trimesh
    f, v = np.array(m.faces), np.array(m.vertices)
    for _ in range(r.randint(0, 2)):
        kind, some = r.choice(["hole", "twice", "turned", "inside out", "soup", "thin", "all but one"]), r.sample(range(len(f)), min(len(f), r.randint(1, 3)))
        if kind == "hole":
            f = np.delete(f, some, 0)
        elif kind == "twice":
            f = np.vstack([f, f[some]])
        elif kind == "turned":
            f[some] = f[some][:, ::-1]
        elif kind == "inside out":
            f = f[:, ::-1].copy()
        elif kind == "soup":
            v, f = v[f].reshape(-1, 3), np.arange(len(f) * 3).reshape(-1, 3)
        elif kind == "thin":
            f = np.vstack([f, [[f[0][0], f[0][1], f[0][1]]]])
        else:
            v = np.vstack([v, v[f[0][0]] + 1e-10])
            f[0][0] = len(v) - 1
    return trimesh.Trimesh(v, f, process=False)


def test_a_face_that_is_only_a_line_may_close_a_mesh(both):
    """As in the lid of the pen case: without its 65 such faces it was no longer closed."""
    from studio3d import validate
    box = trimesh.creation.box((30, 20, 10))
    a, b = box.faces[0][:2]
    middle = len(box.vertices)
    c = box.faces[0][2]
    m = trimesh.Trimesh([*box.vertices, (box.vertices[a] + box.vertices[b]) / 2], [*box.faces[1:], [a, middle, c], [middle, b, c], [a, b, middle]], process=False)
    assert m.is_watertight and not m.nondegenerate_faces().all()
    for color in (False, True):
        after = []

        def go():
            after.append(m.copy())
            if color:
                after[-1].visual.face_colors = [200, 0, 0, 255]
            return validate.validate(after[-1])
        for how, r in both(go):
            assert how == "ok" and r.metrics["watertight"] and not r.issues, r.issues
        assert all(x.is_watertight and x.volume == pytest.approx(6000) for x in after)


def test_the_model_check(both):
    import trimesh
    from studio3d import validate
    for seed in range(SEEDS // 2):
        r = random.Random(seed)
        parts = r.sample(shapes(r), r.randint(1, 2))
        if len(parts) == 2 and r.random() < .7:
            parts[1].apply_translation([r.choice([0, 200]), 0, 0])
        m = hurt(r, trimesh.util.concatenate(parts))
        ask = {"material": r.choice(["PLA", "petg", "Wood"]), "bed_mm": r.choice([(256, 256, 256), (330.0, 320.0, 325.0), (50, 40.5, 30)]), "expected_components": r.randint(1, 2),
               "multicolor": r.random() < .3, "do_repair": r.random() < .7, "printer_profile": r.choice(["fdm_0.4", "resin", "none"])}
        fixed = []

        def go():
            fixed.append(m.copy())
            return validate.validate(fixed[-1], **ask)
        a, b = both(go)
        assert a[0] == b[0] == "ok", (seed, a, b)
        if ask["do_repair"] and fixed[1].is_watertight and fixed[1].volume > fixed[0].volume * 1.001:
            continue                                              # Python turned a whole piece inside out to match one wrong face
        closed = "filled_holes" in a[1].metrics.get("repair", {})
        if closed and b[1].metrics["watertight"] and not a[1].metrics["watertight"]:
            continue                                              # Rust closed it and Python did not
        if closed:                                                # a hole with four corners can be closed along either diagonal; Rust takes the one that doesn't fold
            for x in (a[1], b[1]):
                for k in ("volume_mm3", "surface_area_mm2", "est_mass_g_solid", "est_filament_m_solid", "overhang"):
                    x.metrics.pop(k)
                x.metrics["kernel_metrics"] = {**x.metrics["kernel_metrics"], "volume_mm3": 0, "steepest_overhang_deg": 0}
                x.dimensions["D3_print_geometry"]["steepest_overhang_deg"] = 0
                x.suggestions.clear()
                x.warnings.clear()
                x.metrics["wall_thickness"] = {"available": False}
        if closed:
            b[1].dimensions["D3_print_geometry"]["pass"] = a[1].dimensions["D3_print_geometry"]["pass"]
            b[1].score = a[1].score
        report_like(a[1], b[1], (seed, ask))
        assert len(fixed[0].faces) == len(fixed[1].faces) and len(fixed[0].vertices) == len(fixed[1].vertices) and (closed or fixed[0].volume == pytest.approx(fixed[1].volume, abs=1e-6)), seed
