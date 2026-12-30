"""Print and filament settings, the printfins fins and the fixes to the sliced file."""
import json
import os
import shutil
import zipfile

import numpy as np
import pytest
import trimesh

from studio3d import slicer
from studio3d.easy import fins, options, pipeline, settings

node = pytest.mark.skipif(not shutil.which("node"), reason="needs Node")
studio = pytest.mark.skipif(not settings.profiles_dir(), reason="needs Bambu Studio's own profiles")


@pytest.fixture(autouse=True)
def config(tmp_path, monkeypatch):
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
    assert got["said"] and set(got["changes"]) == {"process", "filament"}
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


def test_unheld_overhang_turns_supports_on(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_BAMBU", str(tmp_path / "missing"))
    monkeypatch.setattr(pipeline, "best_fins", lambda m, *a: {"mesh": m, "fins": 0, "teeth": 0, "covered": 0.0,
                                                              "uncovered_mm2": 100.0, "warnings": ["x"]})
    _table().export(tmp_path / "t.stl")
    p = pipeline.prepare(str(tmp_path / "t.stl"), out=str(tmp_path / "o"), orient=False)
    with zipfile.ZipFile(os.path.join(p["dir"], "bambu-settings.zip")) as z:
        found = [json.loads(z.read(n)) for n in z.namelist()]
    assert any(f.get("enable_support") == "1" for f in found)
    assert any("supports are on" in w for w in p["warnings"])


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
