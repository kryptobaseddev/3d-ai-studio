"""Print and filament settings, the printfins fins and the fixes to the sliced file."""
import json
import os
import shutil
import zipfile

import numpy as np
import pytest
import trimesh

from studio3d import rust, slicer
from studio3d.easy import about, brands, fins, options, pipeline, settings

node = pytest.mark.skipif(not shutil.which("node"), reason="needs Node")
studio = pytest.mark.skipif(not settings.profiles_dir(), reason="needs Bambu Studio's own profiles")


@pytest.fixture(autouse=True, params=["python", "rust"])
def config(request, tmp_path, monkeypatch):
    """Every test runs against both versions: Python is the reference until it is removed."""
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not rust.on():
        pytest.skip("the Rust part is not built")
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))


def test_catalog_has_every_setting_and_nothing_dangerous():
    c = options.catalog()
    assert len(c["process"]) > 250 and len(c["filament"]) > 90
    for bad in ("post_process", "machine_start_gcode", "filament_start_gcode", "filament_end_gcode", "printer_model"):
        assert bad not in c["process"] and bad not in c["filament"]


@studio
def test_changes_are_cleaned_explained_and_bounded():
    s = options.Setup("h3c", "PLA")
    got = options.check(s, {"process": {"wall_loops": "4"}, "filament": {"nozzle_temperature": 225}})
    assert got["said"] and set(got["changes"]) == set(options.KINDS)
    for kind, key, value in (("filament", "nozzle_temperature", 400), ("process", "outer_wall_speed", 5000), ("process", "nope", 1)):
        with pytest.raises(ValueError):
            options.check(s, {kind: {key: value}})


@studio
@pytest.mark.parametrize("printer", ["h3c", "a1"])
@pytest.mark.parametrize("material", list(settings.MATERIALS))
def test_every_material_builds_on_both_printers(printer, material):
    p = settings.build(printer, material, "everyday", changes={"process": {"wall_loops": 5}})
    assert p["process"]["name"].endswith(" changed") and p["changed"]["process"]
    assert set(np.atleast_1d(p["process"]["wall_loops"])) == {"5"}
    assert " changed" not in settings.build(printer, material, "everyday")["process"]["name"]


@studio
def test_saved_sets_can_be_undone():
    options.save("vase", "h3c", "PLA", "pretty", {"process": {"wall_loops": 4}})
    options.save("vase", "h3c", "PLA", "pretty", {"process": {"wall_loops": 6}})
    options.undo("vase")
    assert str(options.recall("vase")["changes"]["process"]["wall_loops"]) == "4"
    options.forget("vase")
    with pytest.raises((ValueError, KeyError)):
        options.recall("vase")


def _table():
    top, leg = trimesh.creation.box((50, 20, 4)), trimesh.creation.box((6, 20, 30))
    top.apply_translation((0, 0, 32))
    leg.apply_translation((0, 0, 15))
    return trimesh.boolean.union([top, leg])


@node
def test_printfins_hold_a_wide_overhang():
    r = fins.best_fins(_table(), 0.2, "PLA")
    assert r["fins"] > 0 and r["covered"] > 0.8 and r["mesh"].is_watertight


@node
def test_unheld_overhang_turns_supports_on(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_BAMBU", str(tmp_path / "missing"))
    engine = tmp_path / "engine.mjs"
    monkeypatch.setattr(fins, "ENGINE", str(engine))
    _table().export(tmp_path / "t.stl")
    engines = {"finds no place": "console.log(JSON.stringify({stats: {}}))"}
    if rust.on():                                                    # Python has older fins of its own for this one
        engines["breaks"] = "throw new Error('no')"
    for how, code in engines.items():
        engine.write_text(code)
        for wants, on in ((None, True), ({"process": {"enable_support": "0"}}, False)):
            if wants and not settings.profiles_dir():
                continue
            p = pipeline.prepare(str(tmp_path / "t.stl"), out=str(tmp_path / "o"), orient=False, do_slice=False, changes=wants)
            with zipfile.ZipFile(os.path.join(p["dir"], "bambu-settings.zip")) as z:
                found = [json.loads(z.read(n)) for n in z.namelist()]
            assert any(f.get("enable_support") == "1" for f in found) == on, how
            assert any("supports are on" in w for w in p["warnings"]) == on and p["warnings"] and p["fins"]["fins"] == 0, how


def test_sliced_file_names_its_printer(tmp_path):
    f = tmp_path / "p.gcode.3mf"
    with zipfile.ZipFile(f, "w") as z:
        z.writestr("Metadata/slice_info.config", '<metadata key="printer_model_id" value=""/>')
        z.writestr("Metadata/plate_1.gcode", "G1 X1")
    pipeline._name_printer(str(f), "N10")
    with zipfile.ZipFile(f) as z:
        assert b'value="N10"' in z.read("Metadata/slice_info.config") and z.read("Metadata/plate_1.gcode") == b"G1 X1"


def test_time_includes_heating():
    r = slicer._parse_gcode_text("; model printing time: 12m 1s; total estimated time: 19m 11s\n", "PLA")
    assert "19m 11s" in json.dumps(r) or 1151 in r.values()


def test_the_fin_engine_sees_a_lighter_copy_of_a_heavy_model():
    big = trimesh.creation.icosphere(subdivisions=7, radius=30)
    small = fins._lighter(big)
    assert len(small.faces) < len(big.faces) / 4 and small.is_watertight
    assert abs(np.linalg.norm(small.vertices, axis=1) - 30).max() < 0.05
    assert fins._lighter(_table()).faces.shape == _table().faces.shape


# ---- makers' own numbers

def test_a_filament_is_found_by_its_words():
    assert brands.find("SUNLU", "PETG")["line"] == "PETG"
    assert brands.find("sunlu petg 2.0", "PETG")["line"] == "PETG 2.0"
    assert brands.find("ELEGOO PLA+", "PLA")["line"] == "PLA Plus"
    assert brands.find("SUNLU PLA+ 2.0", "PLA")["line"] == "PLA+ 2.0"
    assert brands.find("SUNLU Moon Dust PLA", "PLA") is None and brands.find("Acme", "PLA") is None
    for x in brands.table():
        assert brands.find(f"{x['brand']} {x['line']}", x["material"])["line"] == x["line"]


def test_temperature_follows_the_speed():
    f = brands.find("SUNLU PETG", "PETG")
    assert [brands.nozzle_c(f, v, 245) for v in (30, 50, 100, 150, 200, 400)] == [230, 230, 240, 250, 260, 260]
    assert brands.nozzle_c(brands.find("ELEGOO PLA PRO", "PLA"), 130, 220) == 210     # never outside the maker's range


@pytest.mark.parametrize("printer", ["h3c", "a1"])
def test_every_known_filament_stays_in_its_makers_range(printer):
    for x in brands.table():
        if x["material"] not in settings.MATERIALS:
            continue
        fil = settings.build(printer, x["material"], "everyday", f"{x['brand']} {x['line']}")["filament"]
        lo, hi = min(s["c"][0] for s in x["nozzle"]), max(s["c"][1] for s in x["nozzle"])
        assert all(lo <= int(t) <= hi for t in fil["nozzle_temperature"] + fil["nozzle_temperature_initial_layer"]), x
        if x["bed_c"]:
            assert x["bed_c"][0] <= int(fil["textured_plate_temp"][0]) <= x["bed_c"][1]


def test_slower_walls_print_cooler():
    slow = settings.build("h3c", "PETG", "everyday", "SUNLU PETG", {"process": {"inner_wall_speed": 60}} if settings.profiles_dir() else None)
    usual = settings.build("h3c", "PETG", "everyday", "SUNLU PETG")
    assert int(usual["filament"]["nozzle_temperature"][0]) == 247
    if settings.profiles_dir():
        assert int(slow["filament"]["nozzle_temperature"][0]) == 232


@studio
def test_bambus_own_filament_uses_bambus_own_profile():
    p = settings.build("h3c", "PLA", "everyday", "Bambu PLA Palette")
    assert p["filament"]["inherits"].startswith("Bambu PLA Palette @BBL H3C") and p["known"] == "Bambu PLA Palette"
    assert "nozzle_temperature" not in p["filament"]
    assert "0.4 nozzle" in settings.build("a1", "PLA", "everyday", "Bambu PLA Palette")["filament"]["inherits"]
    assert brands.in_slot("H3C", {"material": "PLA", "filament_id": "GFA20"}) == "Bambu PLA Palette"
    assert brands.in_slot("H3C", {"material": "PLA", "filament_id": "GFL99"}) is None
    assert brands.in_slot("H3C", {"material": "PETG", "filament_id": "GFG99"}, {"brand": "SUNLU", "line": "PETG", "name": "Ceramic"}) == "SUNLU PETG"
    assert brands.in_slot("H3C", {"material": "PETG"}, {"id": 2, "brand": "SUNLU", "line": None}) == "SUNLU PETG"
    assert brands.same("Acme PLA, spool 7", "Acme PLA") and not brands.same("SUNLU PETG", "SUNLU PLA")
    boxed = {"id": 3, "brand": "Bambu Lab", "line": "PLA Palette", "label": {"nozzle": [{"speed": None, "c": [190, 230]}]}}
    assert brands.in_slot("H3C", {"material": "PLA"}, boxed) == "Bambu PLA Palette"
    assert settings.build("a1", "PLA", "everyday", "Bambu Lab")["filament"]["inherits"].startswith("Bambu PLA Basic @BBL A1")


def test_what_the_box_says_wins():
    from studio3d.spools import store
    label = {"nozzle": [{"speed": None, "c": [200, 210]}], "bed_c": [45, 50]}
    spool = store.add({"brand": "Acme", "material": "PLA", "color": "#808080", "label": label})
    name = brands.in_slot("H3C", {"material": "PLA", "filament_id": "GFL99"}, spool)
    assert name == "Acme PLA, spool 1"
    p = settings.build("h3c", "PLA", "everyday", name)
    assert p["filament"]["nozzle_temperature"][0] == "210" and p["filament"]["textured_plate_temp"] == ["50"] and p["known"] == "Acme PLA"


def test_only_a_clear_answer_about_the_plate_counts():
    from studio3d.maker import look
    good = look.read('{"plate": "on", "empty": "yes", "why": "A textured sheet."}')
    assert good["ok"] and not good["stop"] and "textured sheet" in good["text"]
    assert look.read('Sure: {"plate": "missing", "empty": "yes", "why": "Black bed."}')["stop"]
    assert look.read('{"plate": "on", "empty": "no"}')["stop"]
    for vague in ("", "looks fine to me", "{}", "[]", '{"plate": "probably on", "empty": "yes"}', "{bad"):
        r = look.read(vague)
        assert not r["ok"] and not r["stop"]


@pytest.mark.skipif(not shutil.which("node"), reason="needs Node")
def test_fin_settings_reach_the_engine():
    few = fins.best_fins(_table(), 0.2, "PLA", {"fin_mode": "fewer", "fin_coverage": "0%"})
    many = fins.best_fins(_table(), 0.2, "PLA", {"fin_mode": "every overhang", "fin_coverage": "100%"})
    assert 0 < few["fins"] < many["fins"]
    tall = trimesh.creation.box((12, 12, 160))
    tall.apply_translation([0, 0, 80])
    r = fins.best_fins(tall, 0.2, "PLA", {"fin_braces": "1"})
    assert r["braces"] and r["teeth"] and not r["fins"]
    assert fins.gap_for(0.2, "PETG") == "0.4" and fins.gap_for(0.12, "PLA") == "0.2"


@pytest.mark.skipif(not shutil.which("node"), reason="needs Node")
def test_a_sunk_screw_hole_gets_steps_instead_of_a_fin():
    head, hole = trimesh.creation.cylinder(8, 8, sections=48), trimesh.creation.cylinder(3, 60, sections=32)
    head.apply_translation([0, 0, 2])
    part = trimesh.creation.box((40, 40, 12))
    part.apply_translation([0, 0, 6])
    part = part.difference(head).difference(hole)
    r = fins.best_fins(part, 0.2, "PLA")
    assert r["screw_holes"] == 1 and not r["fins"] and r["covered"] == 1 and not r["warnings"]
    assert r["mesh"].is_watertight and r["mesh"].volume < part.volume
    r = fins.best_fins(part, 0.2, "PLA", {"fin_screw_holes": "0"})
    assert r["fins"] and not r["screw_holes"] and r["mesh"].volume > part.volume


@studio
def test_fin_settings_are_settings_like_any_other():
    s = options.Setup("h3c", "PETG", "everyday")
    rows = {r["key"]: r for r in options.listing(s, kind="fins")}
    assert len(rows) == 19 and rows["fin_gap"]["usual"] == "0.4" and all(r["help"] for r in rows.values())
    assert not any(r["kind"] == "fins" for r in options.listing(s))                       # not in the short list
    got = options.check(s, {"fins": {"fin_grip": 40, "fin_gap": 0.2, "fin_teeth": "yes"}})
    assert got["changes"]["fins"] == {"fin_grip": "40%", "fin_gap": "0.2"} and "weld" in got["warnings"][0]
    with pytest.raises(ValueError, match="from 0 to 100"):
        options.check(s, {"fins": {"fin_grip": 400}})
    with pytest.raises(ValueError, match="fins setting"):
        options.check(s, {"process": {"fin_grip": 4}})
    p = settings.build("h3c", "PETG", "everyday", None, {"fins": {"fin_grip": 40}})
    assert p["fins"] == {"fin_grip": "40%"} and not any(k.startswith("fin_") for k in p["process"])


@node
def test_fins_a_person_placed_stay_with_the_print(tmp_path):
    src = str(tmp_path / "table.stl")
    _table().export(src)
    out = str(tmp_path / "jobs")
    kw = dict(out=out, do_slice=False, orient=False)
    first = pipeline.prepare(src, "h3c", "PLA", fins=False, **kw)
    part = trimesh.load(tmp_path / "jobs" / "table" / "part.stl", force="mesh")
    under = [f for f in part.triangles[part.face_normals[:, 2] < -0.99] if f[0][2] > 5]
    top = np.concatenate(under)
    z, y0, y1, x = float(top[0][2]), top[:, 1].min() + 2, top[:, 1].max() - 2, top[:, 0].max() - 4
    line = [[x, y0, z], [x, y1, z]]
    tried = fins.draw(str(tmp_path / "jobs" / "table" / "part.stl"), [line, [[x, y0, z], [x + 0.5, y0, z]]], 0.2, "PLA")
    assert tried[0]["height"] > 3 and "triangles" in tried[0] and "too short" in tried[1]["reason"]
    beside = [[x + 60, y0, z], [x + 60, y1, z]]
    half = [[x, y0, z], [x + 60, y0, z]]
    loose = fins.draw(str(tmp_path / "jobs" / "table" / "part.stl"), [beside, half], 0.2, "PLA")
    assert all("reason" in w for w in loose)                                                      # never a wall that holds nothing
    mine = pipeline.prepare(src, "h3c", "PLA", fins=False, into="table", own_fins=[line], **kw)
    assert mine["fins"]["own"] == mine["fins"]["fins"] == 1 and first["fins"]["fins"] == 0
    again = pipeline.prepare(src, "h3c", "PETG", fins=False, into="table", **kw)                # another filament keeps them
    assert again["fins"]["own"] == 1 and again["asked"]["own_fins"] == [line]
    _table().apply_transform(trimesh.transformations.rotation_matrix(np.pi, [1, 0, 0])).export(src)
    turned = pipeline.prepare(src, "h3c", "PLA", fins=False, into="table", **kw)
    assert "own" not in turned["fins"] and any("lies differently" in n for n in turned["notes"])
    with pytest.raises(ValueError):
        fins.lines_of([[[0, 0, float("nan")], [1, 1, 1]]])


def test_a_print_made_again_keeps_a_name_that_says_something():
    assert about.kept_name("bambuly-tag", {"source": "model.stl", "name": "model"}) == "bambuly tag"
    assert about.kept_name("bambuly-tag", {"source": "model.stl"}) == "bambuly tag"
    assert about.kept_name("model-2", {"name": "Gift for Sam"}) == "Gift for Sam"
    assert about.kept_name("model", {"source": "model.stl"}) == "model"
