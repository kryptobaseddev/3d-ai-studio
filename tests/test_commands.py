"""The command line in Rust (rust/cli): it answers as the Python one did, and does more."""
import json
import os
import subprocess
import sys

import pytest
import trimesh
from studio3d import opened

from test_check import slicer  # noqa: F401

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROGRAM = os.path.join(ROOT, "rust", "target", "release", "studio3d")
pytestmark = pytest.mark.skipif(not os.path.isfile(PROGRAM), reason="needs bin/build-native")


def run(*ask, ok=True, **k):
    r = subprocess.run([PROGRAM, *map(str, ask)], capture_output=True, text=True, timeout=120, env={**os.environ, "STUDIO3D_PYTHON": sys.executable}, **k)
    said = json.loads(r.stdout)
    assert said["ok"] == ok == (r.returncode == 0), (ask, said, r.stderr)
    return said


def python(*ask):
    r = subprocess.run([sys.executable, "-m", "studio3d.cli", *map(str, ask)], capture_output=True, text=True, timeout=120,
                       env={**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness"), "STUDIO3D_RUST": "0"})
    return json.loads(r.stdout)


@pytest.fixture
def part(tmp_path):
    """A table: it needs support the way it stands, and none on its head."""
    m = trimesh.boolean.union([trimesh.creation.box((60, 40, 4)).apply_translation([0, 0, 22]), trimesh.creation.box((6, 6, 21)).apply_translation([0, 0, 10.5])])
    p = tmp_path / "table.stl"
    m.export(p)
    return p


@pytest.mark.parametrize("ask", [
    ["examples"], ["examples", "--show", "owl.py"], ["styles"], ["styles", "lowpoly"], ["styles", "anime"], ["reference"], ["reference", "a cute owl"], ["reference", "cats", "--style", "chibi"],
    ["printers"], ["printers", "--search", "bambu a1"], ["printers", "--search", "x1", "--full"], ["kb", "overhang limit", "-k", "2"], ["profile", "list"]], ids=" ".join)
def test_what_it_knows(ask):
    a, b = python(*ask), run(*ask)
    assert a == b


def test_what_it_does_not_know():
    for ask in (["examples", "--show", "../cli.py"], ["styles", "baroque"], ["reference", "zzqx"], ["kb"], ["profile", "use"], ["profile", "add"], ["profile", "use", "--name", "none"],
                ["profile", "add", "--printer", "zzz"], ["validate", "none.stl"], ["orient", __file__]):
        assert run(*ask, ok=False)["error"], ask


def test_profiles_are_shared_with_python(part):
    add = ["profile", "add", "--name", "My A1", "--printer", "Bambu Lab A1", "--colors", "#000, #fff", "--ams", "true"]
    a = python(*add)
    assert run("profile", "show")["profile"] == {**a["profile"], "multicolor_capable": True}, "it reads what Python wrote"
    b = run(*[x.replace("My A1", "Mine: 2") for x in add])
    assert b["active"] and {**b["profile"], "name": 0} == {**a["profile"], "multicolor_capable": True, "name": 0}
    assert python("profile", "show")["profile"]["name"] == "Mine: 2" and run("profile", "list")["profiles"] == ["my-a1", "mine-2"]
    run("profile", "use", "--name", "My A1")
    assert python("profile", "list")["active"] == "my-a1"
    assert run("validate", part)["dimensions"]["D3_print_geometry"]["bed_mm"] == [256, 256, 256]


def test_the_check(part):
    a, b = python("validate", part, "--printer", "h3c"), run("validate", part, "--printer", "h3c")
    assert a["print_ready"] and b["print_ready"] and a["score"] == b["score"] and a["suggestions"] == b["suggestions"]
    assert {k: a["metrics"][k] for k in ("bbox_mm", "volume_mm3", "triangles", "overhang")} == {k: b["metrics"][k] for k in ("bbox_mm", "volume_mm3", "triangles", "overhang")}
    two = trimesh.util.concatenate([trimesh.creation.box((9, 9, 9)), trimesh.creation.box((9, 9, 9)).apply_translation([30, 0, 0])])
    two.export(part.with_name("two.3mf"))
    assert not run("validate", part.with_name("two.3mf"))["print_ready"] and run("validate", part.with_name("two.3mf"), "--parts", "2")["print_ready"]


def test_slicing(slicer, part):                                    # noqa: F811
    log = slicer()
    r = run("slice", part)
    assert (r["print_time"], r["filament_g"], r["printer"]) == ("1h 2m 3s", 3.4, "H3C")
    assert run("validate", part, "--slice", "--printer", "a1")["dimensions"]["D2_slicer_pass"]["filament_g"] == 3.4
    assert "A1" in log()[1][2]["name"]
    slicer("nothing")
    os.remove(part.with_name("log"))
    assert "it broke" in run("slice", part, ok=False)["error"]
    assert "slice_error" in run("validate", part, "--slice", "--material", "Wood")["dimensions"]["D2_slicer_pass"]


def test_another_slicer(part, monkeypatch):
    exe = part.with_name("prusa-slicer")
    exe.write_text(f"#!{sys.executable}\nimport sys\na = sys.argv\nassert a[1] == '-g' and a[-1].endswith('.stl'), a\n"
                   "open(a[a.index('--output') + 1], 'w').write('; filament used [g] = 5.5\\n; estimated printing time (normal mode) = 7m 1s\\n')\n")
    exe.chmod(0o755)
    monkeypatch.setenv("STUDIO3D_SLICER", str(exe))
    r = run("slice", part)
    assert (r["slicer"], r["filament_g"], r["print_time"]) == ("prusaslicer", 5.5, "7m 1s")
    assert run("slicer", "status")["slicer"] == "prusaslicer"
    assert not run("slicer", "install")["executed"] and "steps" in run("slicer", "install", "--name", "prusaslicer")


def test_turning(part):
    to = part.with_name("turned.stl")
    r = run("orient", part, "--out", to)
    assert r["turn_it"] and r["best"]["overhang_area_mm2"] == 0
    m = opened.read(str(to))
    assert m.is_watertight and abs(m.bounds[0][2]) < 1e-4 and m.extents[2] == pytest.approx(24) and m.volume == pytest.approx(opened.read(str(part)).volume, rel=1e-5)


def test_step_and_pictures(part):
    a, b = part.with_name("a.step"), part.with_name("b.step")
    said, r = python("step", part, "--out", a), run("step", part, "--out", b)
    assert (r["faces"], r["vertices"]) == (said["faces"], said["vertices"])
    count = lambda p: {k: p.read_text().count(k) for k in ("ADVANCED_FACE", "EDGE_CURVE", "VERTEX_POINT", "ORIENTED_EDGE", "CARTESIAN_POINT", "DIRECTION(")}      # noqa: E731
    assert count(a) == count(b)
    lines = b.read_text().split("DATA;\n")[1].split("\nENDSEC")[0].splitlines()
    ids = {int(x.split(" ")[0][1:]) for x in lines}
    import re
    assert ids == set(range(1, len(lines) + 1)) and all(int(n) in ids for x in lines for n in re.findall(r"#(\d+)", x))
    from PIL import Image
    v = run("render", part, "--size", "200", "--views", "front,bottom")["views"]
    assert list(v) == ["front", "bottom"] and all(max(Image.open(p).size) >= 180 for p in v.values())
    assert run("render", part, "--views", "inside", ok=False)


def test_a_design_from_a_script_and_its_earlier_versions(tmp_path):
    out = tmp_path / "out"
    make = lambda size: run("gen-script", "--code", "result = box(P['size'], 9, 9)", "--name", "My Box!", "--params", json.dumps({"size": size}), "--out", out, "--no-slice", "--formats", "stl,3mf,glb,step")      # noqa: E731
    r = make(10)
    d = out / "my-box"
    assert r["bundle_dir"] == str(d) and r["print_ready"] and r["editable"] and r["summary"]["bbox_mm"] == [10, 9, 9]
    assert all((d / f).stat().st_size > 100 for f in r["files"].values() if f.startswith("model.") and f != "model.py")
    assert opened.read(str(d / "model.3mf")).volume == pytest.approx(810)
    from studio3d import origin
    assert origin.of(str(d / "model.stl"))["script"].startswith("result")
    make(20)
    make(30)
    h = run("history", "my box", "--out", out)
    assert [v["bbox_mm"][0] for v in h["history"]] == [20, 10] and h["history"][0]["params"] == {"size": 20}
    run("history", "my-box", "--back", "1", "--out", out)
    assert json.loads((d / "params.json").read_text()) == {"size": 10} and run("history", "my-box", "--out", out)["count"] == 3
    assert run("history", "my-box", "--back", "9", "--out", out, ok=False)
    assert run("gen-script", "--code", "result = box(5,5,5)", "--name", "my box", "--out", out, "--no-slice", "--variant")["bundle_dir"].endswith("my-box-v2")
    m = run("manifest", "--out", out)
    listed = json.loads((out / "manifest.json").read_text())
    assert m["count"] == 2 and [x["id"] for x in listed["models"]] == ["my-box", "my-box-v2"]
    assert python("manifest", "--out", out)["count"] == 2 and json.loads((out / "manifest.json").read_text()) == listed, "Python makes the same list"
    assert "failed" in run("gen-script", "--code", "result = boxx(1)", "--out", out, ok=False)["error"]


def test_parts_keep_their_colors(tmp_path):
    import zipfile
    r = run("gen-script", "--code", "result = multicolor_union(paint(box(20,20,3), '#ff0000'), paint(box(5,5,3).translate(0,0,3), '#0000ff'))", "--name", "two", "--out", tmp_path, "--no-slice")
    z = zipfile.ZipFile(os.path.join(r["bundle_dir"], "model.3mf"))
    assert z.read("Metadata/model_settings.config").count(b'"extruder"') >= 2


def test_bringing_in(part, tmp_path):
    broken = trimesh.load(part)
    broken.update_faces([True] * (len(broken.faces) - 1) + [False])
    broken.export(tmp_path / "hole.stl")
    r = run("import", tmp_path / "hole.stl", "--name", "Hole", "--reorient", "--out", tmp_path / "o")
    assert r["print_ready"] and r["mended"] and r["bbox_mm"] == [60, 40, 24]


def test_a_script_alone(tmp_path):
    r = run("run-script", "--script", "-", "--out", tmp_path / "x.glb", input="result = sphere(10)")
    assert r["watertight"] and os.path.getsize(tmp_path / "x.glb") > 1000


def test_filament():
    a = run("spools", "add", "material=PETG", "color=#ffffff", "brand=SUNLU", "count=2")
    assert run("spools", "list") == python("spools", "list") and a
    for bad in (["get"], ["dance"], ["add", "material"]):
        assert run("spools", *bad, ok=False)["error"]


@pytest.mark.parametrize("ask", [["tools", "list"], ["tools", "list", "name sign"], ["tools", "list", "--group", "play"], ["tools", "show", "name_sign"], ["templates", "guide"], ["templates", "list"],
                                 ["maker", "tools"], ["maker", "status"], ["easy", "printers"], ["easy", "settings", "wall", "--material", "PETG", "--set", "wall_loops=5"], ["easy", "settings"]], ids=" ".join)
def test_groups_answer_as_python(ask):
    if ask[:2] == ["easy", "settings"]:
        from studio3d.easy import settings
        if not settings.profiles_dir():
            pytest.skip("needs Bambu Studio's profiles")
    a, b = python(*ask), run(*ask)
    a.pop("extras", 0), b.pop("extras", 0)                     # which engines are here is asked in another way
    if ask == ["maker", "tools"]:                              # only Rust can slice with OrcaSlicer
        assert sum(t["input_schema"]["properties"].pop("slicer", None) is not None for t in b["tools"]) == 1
    assert a == b


def test_a_tool_makes_a_design_and_changes_it(tmp_path):
    k = ("--out", tmp_path / "t")
    a = run("tools", "make", "name_sign", "--params", '{"text": "Hi"}', "--name", "Sign", *k)
    b = run("tools", "make", "--change", a["name"], "--params", '{"text": "Ho"}', *k)
    assert b["name"] == a["name"] and run("tools", "make", "none", *k, ok=False) and run("tools", "make", "name_sign", "--params", "[]", *k, ok=False)


def test_templates(part, tmp_path):
    got = run("templates", "add", part)["added"][0]
    assert got["id"] in [t["id"] for t in python("templates", "list")["templates"]]
    f = run("templates", "share", got["id"], cwd=tmp_path)["file"]
    assert os.path.dirname(f) == str(tmp_path) and run("templates", "delete", got["id"])["deleted"]
    back = run("templates", "add", f)
    assert back["added"], back
    assert run("templates", "delete", "../x", ok=False) and run("templates", "add", tmp_path / "none", ok=False)
    r = run("templates", "save", input=json.dumps({"name": "Mine", "base": "name_sign", "values": {"text": "Bo"}, "ask": ["text"]}))
    assert r["id"] and "picture" in r


def test_the_chats_tools(part, tmp_path):
    k = ("--out", tmp_path / "o", "--project", "peg")
    r = run("maker", "use", "build_model", *k, input=json.dumps({"name": "peg", "script": "result = box(9, 9, 20)"}))
    assert any(b["type"] == "image" for b in r["content"]) and run("maker", "attach", part, *k)
    for bad in ("my_prints", "=open", "dance"):
        assert "no tool" in run("maker", "use", bad, *k, ok=False, input="{}")["error"]


def test_a_paid_step_only_asks(part, tmp_path, monkeypatch):
    """An agent at the command line can't spend: it is told what the person has to agree to."""
    from studio3d.maker import keys
    keys._keep("meshy", "msy_" + "x" * 40)
    monkeypatch.setenv("HTTPS_PROXY", "http://127.0.0.1:9")
    r = run("maker", "use", "sculpt", "--out", tmp_path / "o", ok=False, input=json.dumps({"words": "a frog", "longest_mm": 60}))
    assert "say yes first" in r["error"] and "credits" in r["error"], r


def test_getting_ready(part, tmp_path):
    from studio3d.easy import settings
    if not settings.profiles_dir():
        pytest.skip("needs Bambu Studio's profiles")
    ask = ("easy", "prepare", part, "--material", "PETG", "--goal", "strong", "--pull", "0,0,-1", "--set", "wall_loops=6", "--no-slice", "--out", tmp_path / "o")
    r = run(*ask)
    assert r["printer"] == "H3C" and r["changes"]["process"] == {"wall_loops": "6"} and os.path.isfile(os.path.join(r["dir"], "print.stl"))
    assert run("easy", "open", r["dir"])["opened"] is False
    assert "easy settings" in run(*ask, "--set", "nonsense=1", ok=False)["error"] and run("easy", "prepare", ok=False)


def test_a_printer(tmp_path):
    from test_bambu import FakePrinter, save
    f = FakePrinter(tmp_path)
    save(f)
    s = run("easy", "status", "Small")
    assert s["name"] == "Small" and s["model"] == "a1" and "state" in s
    assert run("easy", "filaments", "Small")["filaments"] and run("spools", "sync")["refreshed"]
    run("easy", "light", "Small", "--value", "on")
    assert f.got and run("easy", "status", "None", ok=False)
    assert not any("approve" in x or "start" in x for x in run_help("easy")), "starting a print stays with the person"


def run_help(*ask):
    return subprocess.run([PROGRAM, *ask, "--help"], capture_output=True, text=True).stdout.split("[possible values: ")[1].split("]")[0].split(", ")


def test_finding_and_the_app_itself(part, tmp_path):
    d = json.dumps({"downloads": str(part.parent), "download": "table.stl"})
    k = ("--json", d, "--out", tmp_path / "o")
    assert run("find", "downloads", *k)["files"][0]["file"] == "table.stl"
    assert os.path.isfile(run("find", "import", *k)["path"])
    r = run("app", "password")
    from studio3d.profiles import config_dir
    kept = os.path.join(config_dir(), "owner-link")
    assert r["open"].endswith("#join=main." + json.load(open(kept))["code"]) and os.stat(kept).st_mode & 0o77 == 0
    open(os.path.join(config_dir(), "accounts.db"), "w").close()
    assert run("app", "reset") and not os.path.exists(os.path.join(config_dir(), "accounts.db"))


def test_everything_works():
    assert run("doctor")["checks"]["cutting"] == "ok"
