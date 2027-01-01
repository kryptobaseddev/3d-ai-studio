"""Getting a model ready in Rust (rust/job) must make the same print as the Python version (easy/pipeline.py)."""
import inspect
import json
import os
import shutil
import sys
import zipfile
from types import SimpleNamespace

import numpy as np
import pytest
import trimesh
from PIL import Image

from studio3d import journal, know, native, opened, origin, rust
from studio3d.easy import pipeline, settings
from studio3d.tools import export
from test_fins_match import SHAPES, table
from test_ready_match import INFO, SLICER
from newer import older

pytestmark = pytest.mark.skipif(not rust.on() or not native.has("fins_best") or not shutil.which("node"), reason="the Rust part or Node is missing")


@pytest.fixture
def both(monkeypatch, tmp_path):
    """Runs one job in each version, each in its own folder: [plan or error, plan or error]."""
    takes = inspect.signature(know.advise)

    def advise(*a, **k):                                          # knowing what suits a model has no Python version
        given = takes.bind(*a, **k)
        given.apply_defaults()
        return rust.ask("know.advise", given.arguments)
    monkeypatch.setattr(know, "advise", advise)

    def ask(fn, path, keep=False, **k):
        got = []
        for on in "01":
            monkeypatch.setenv("STUDIO3D_RUST", on)
            out = tmp_path / ("rust" if on == "1" else "python")
            if not keep:
                shutil.rmtree(out, ignore_errors=True)
            try:
                got.append(fn(str(path), out=str(out), **{"do_slice": False, **k}))
            except (ValueError, KeyError, FileNotFoundError) as e:
                got.append(f"{type(e).__name__}: {e}")
        return got
    return ask


def close(a, b, at=""):
    """The same but for the last digits, and for which places were tried on the fins."""
    if at.endswith((".dir", ".covered", ".uncovered_mm2", ".fin_volume_mm3")):
        if at.endswith(".covered"):
            assert b == pytest.approx(a, abs=.05), at
        return
    if at.endswith(".orientation.pull") and a and b:                # which end of the line it starts from means nothing
        assert np.allclose(a, b, atol=.01) or np.allclose(a, np.negative(b), atol=.01), (at, a, b)
    elif isinstance(a, dict):
        assert isinstance(b, dict) and set(a) == set(b), (at, a, b)
        for k in a:
            close(a[k], b[k], f"{at}.{k}")
    elif isinstance(a, list | tuple):
        assert len(a) == len(b), (at, a, b)
        for i, (x, y) in enumerate(zip(a, b)):
            close(x, y, f"{at}.{i}")
    elif isinstance(a, float) and isinstance(b, float | int):
        assert b == pytest.approx(a, rel=1e-3, abs=.06), at
    elif isinstance(a, str) and "% of the overhang" in a:
        assert a.split("%")[1] == b.split("%")[1], at
    else:
        assert a == b, at


def same(a, b):
    a, b = older(a), older(b)
    if isinstance(a, str):
        assert a == b
        return
    calm = lambda d: json.loads(json.dumps(d), object_hook=lambda o: {k: [x for x in v if not str(x).startswith("Fins reach")] if k in ("warnings", "notes") else v for k, v in o.items()})
    near = abs(a["fins"].get("covered", 0) - .9) < .02             # each version tries its own places, so just at the limit one may warn
    close(*(calm(x) for x in (a, b)) if near else (a, b))
    assert older(json.load(open(os.path.join(b["dir"], "plan.json"), encoding="utf-8"))) == b
    has = [sorted(os.listdir(x["dir"])) for x in (a, b)]
    assert has[0] == has[1]
    for name in has[0]:
        p, q = (os.path.join(x["dir"], name) for x in (a, b))
        if name.endswith(".stl"):
            m, n = opened.read(p), opened.read(q)
            assert n.volume == pytest.approx(m.volume, rel=1e-2 if name in ("fins.stl", "print.stl") else 1e-5) and np.allclose(m.bounds, n.bounds, atol=.01), name
        elif name.endswith(".zip"):
            with zipfile.ZipFile(p) as y, zipfile.ZipFile(q) as z:
                assert {n: json.loads(y.read(n)) for n in y.namelist()} == {n: json.loads(z.read(n)) for n in z.namelist()}
        elif name.endswith(".png"):
            m, n = (np.asarray(Image.open(x).convert("RGB"), float) for x in (p, q))
            assert m.shape == n.shape and np.abs(m - n).mean() < 1.5, name
        elif name.endswith(".glb"):
            m, n = (trimesh.load(x, force="mesh") for x in (p, q))
            assert np.allclose(m.bounds, n.bounds, atol=.01) and len(m.faces) == len(n.faces)
        elif name.startswith("slice-") or name.endswith(".json") and name != "plan.json":
            m, n = (json.load(open(x)) for x in (p, q))
            assert m == n, name
        elif name.startswith("source"):
            assert open(p, "rb").read() == open(q, "rb").read(), name


CASES = [{}, {"printer": "a1", "material": "PETG", "goal": "strong"}, {"material": "PETG", "goal": "fast", "brand": "SUNLU PETG", "pull": [0, 0, 1]},
         {"fins": False}, {"orient": False}, {"changes": {"fins": {"fin_mode": "fewer", "fin_gap": "0.3"}}}]


@pytest.mark.parametrize("name", ["table", "wide", "box", "ball", "sunk", "shelf", "tall"])
def test_the_same_print(both, tmp_path, name):
    p = tmp_path / f"my_{name}-v2.stl"
    SHAPES[name]().export(p)
    for k in CASES if name in ("table", "sunk") else CASES[:2]:
        a, b = both(pipeline.prepare, p, **k)
        if isinstance(a, str) and "unknown goal" in a:
            pytest.fail(a)
        same(a, b)


def test_changes_supports_and_names(both, tmp_path):
    p = tmp_path / "Phone Stand" / "model.stl"
    p.parent.mkdir()
    table(120).export(p)
    if settings.profiles_dir():
        for v in ("0", "1"):
            same(*both(pipeline.prepare, p, changes={"process": {"enable_support": v, "wall_loops": "5"}}))
    a, b = both(pipeline.prepare, p, skip=["*"])
    same(a, b)
    assert b["name"] == "Phone Stand" and b["asked"]["skip"] == ["*"]
    same(*both(pipeline.prepare, p, keep=True))                      # the same model takes its own place
    assert [x["job"] for x in both(pipeline.prepare, p, keep=True, name="Ünder & Over_2!")] == ["nder-over-2"] * 2
    same(*both(pipeline.prepare, p, keep=True, into=a["job"], goal="pretty"))
    table(60).export(p)                                              # another one doesn't
    a, b = both(pipeline.prepare, p, keep=True)
    same(a, b)
    assert b["job"].endswith("-2")


def test_made_again_with_placed_fins(both, tmp_path):
    p = tmp_path / "table.stl"
    table().export(p)
    lines = [[[20, -8, 30], [20, 8, 30]], [[90, -8, 30], [90, 8, 30]]]
    a, b = both(pipeline.prepare, p, orient=False, own_fins=lines)
    same(a, b)
    assert b["fins"]["own"] == 1 and a["asked"]["pose"] == b["asked"]["pose"]
    a, b = both(pipeline.prepare, os.path.join(b["dir"], "source.stl"), keep=True, orient=False, into="table")
    same(a, b)
    assert b["fins"]["own"] == 1
    a, b = both(pipeline.prepare, p, keep=True, orient=False, into="table", pull=[1, 0, 0])
    same(a, b)
    table(70).export(p)
    a, b = both(pipeline.prepare, p, keep=True, orient=False, into="table")
    same(a, b)
    assert any("now lies differently" in n for n in b["notes"])


def test_the_way_a_part_lies_is_known_by_both(monkeypatch, tmp_path):
    for name, make in SHAPES.items():
        make().export(p := str(tmp_path / f"{name}.stl"))
        assert rust.ask("pipeline.pose", {"path": p}) == pipeline._pose(opened.read(p)), name


def test_laid_out_broken_and_wrong(both, tmp_path):
    p = tmp_path / "chain.stl"
    table().export(p)
    pipeline.keep_as_laid(str(p))
    origin.note(str(p), {"name": "x", "design": {"tool": "spacer", "params": {}}})
    a, b = both(pipeline.prepare, p)
    same(a, b)
    assert "Kept the way it was designed to print." in b["notes"] and os.path.exists(os.path.join(b["dir"], "source.stl.as-is"))
    m = trimesh.creation.box((30, 20, 10))
    m.update_faces(np.arange(12) != 3)
    m.export(hole := tmp_path / "hole.stl")
    same(*both(pipeline.prepare, hole))
    trimesh.creation.box((.03, .02, .5)).export(tiny := tmp_path / "tiny.stl")
    same(*both(pipeline.prepare, tiny, fins=False))
    trimesh.creation.box((500, 400, 390)).export(big := tmp_path / "big.stl")
    for k in ({}, {"orient": False}):
        same(*both(pipeline.prepare, big, **k))
    (empty := tmp_path / "empty.stl").write_bytes(b"")
    for q, k in ((p, {"printer": "x1"}), (p, {"material": "WOOD"}), (p, {"goal": "best"}), (p, {"own_fins": [[1, 2]]}), (hole, {"pull": [0, 0, 0]}), (hole, {"pull": [1, 2]}), (empty, {}), (p, {"saved": "none"})):
        a, b = both(pipeline.prepare, q, **k)
        assert isinstance(b, str) and (a == b or q == empty and isinstance(a, str)), k      # each says in its own words why it can't be read


def three(path):
    """A plate with a letter-like bump on it and a piece beside it that hangs over."""
    def box(size, *at):
        m = trimesh.creation.box(size)
        m.apply_translation(at)
        return m
    part = lambda n, c, piece: SimpleNamespace(name=n, color=c, piece=piece)
    export.color_3mf([(box((50, 20, 2), 60, 60, 1), part("a", "#FFFFFF", "tag")), (box((10, 10, 1), 60, 60, 2.5), part("b", "#042F56", "tag")),
                      (box((6, 20, 30), 120, 60, 15), part("c", "#AA3300", "t")), (box((50, 20, 4), 120, 60, 32), part("d", "#AA3300", "t"))], str(path), "three")


def test_colored_plates(both, tmp_path):
    p = tmp_path / "three.3mf"
    three(p)
    same(*both(pipeline.prepare, p, material="PETG", brand="SUNLU PETG", fins=False))      # under several colors only Rust stands fins
    same(*both(pipeline.prepare, p, one_color=True))
    fil = [{"color": c, "material": "PLA", "filament": None, "slot": [0, i]} for i, c in enumerate(["#ff0000", "#00ff00", "#0000ff"])]
    for k in ({"arrange": True}, {"arrange": False}, {"arrange": True, "printer": "a1", "goal": "strong"}):
        same(*both(pipeline.prepare_plate, p, filaments=fil, **k))
    for bad in ([], fil[:1], [*fil[:2], {**fil[2], "material": "PETG"}], [{**f, "slot": [1]} for f in fil], [{**f, "color": "red"} for f in fil]):
        a, b = both(pipeline.prepare_plate, p, filaments=bad, arrange=True)
        assert isinstance(b, str) and a == b, bad


def test_own_rules_and_old_slices(both, tmp_path, monkeypatch):
    p = tmp_path / "table.stl"
    table().export(p)
    mine = {"id": "mine-1", "name": "Mine", "say": "s", "why": "w", "sure": "tried", "when": {}, "set": {"process": {"wall_loops": "7"}}, "leave": ["wall_loops"], "sources": [], "apply": True, "mine": True}
    for rules in ([mine], [{**mine, "set": {"process": {"no_such_setting": "7"}}}]):
        monkeypatch.setattr(know, "own", lambda rules=rules: rules)
        a, b = both(pipeline.prepare, p)
        same(a, b)
    for x in (a, b):
        open(os.path.join(x["dir"], "print.gcode.3mf"), "w").close()
    same(*both(pipeline.prepare, p, keep=True))
    assert not os.path.exists(os.path.join(b["dir"], "print.gcode.3mf"))


def test_sliced_and_noted(both, tmp_path, monkeypatch):
    if not settings.profiles_dir():
        pytest.skip("needs Bambu Studio's profiles")
    exe, log = tmp_path / "slicer", tmp_path / "log"
    exe.write_text(SLICER.replace("{python}", sys.executable))
    exe.chmod(0o755)
    monkeypatch.setenv("STUDIO3D_BAMBU", str(exe))
    monkeypatch.setenv("FAKE_SLICER", str(tmp_path / "do.json"))
    lines = []
    monkeypatch.setattr(journal, "note", lambda code, **k: lines.append((code, {x: v for x, v in k.items() if x != "seconds"})))
    table().export(one := tmp_path / "table.stl")
    three(many := tmp_path / "three.3mf")
    for path in (one, many):
        for how in (20, "nothing"):
            text = ["; total filament weight [g] : 3.40,1.234\n; total estimated time: 1h 2m 3s\n; CP TOOLCHANGE START\n"]
            (tmp_path / "do.json").write_text(json.dumps({"info": INFO.format(1, 3.456), "text": text, "runs": [how], "log": str(log)}))
            lines.clear()
            log.unlink(missing_ok=True)
            a, b = older(both(pipeline.prepare, path, do_slice=True, fins=path == one))
            assert b["slice"]["sliced"] == (how == 20) and lines[0] == lines[1] and len(lines) == 2, lines
            for x in (a, b):                                      # the zips hold the time they were made
                for n in ("print.gcode.3mf",):
                    if os.path.exists(f := os.path.join(x["dir"], n)):
                        os.remove(f)
            same(a, b)
