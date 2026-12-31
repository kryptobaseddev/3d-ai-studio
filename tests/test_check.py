"""A model file checked with a real slice: by an agent (`model_check`) and by the old commands."""
import json
import sys

import pytest
import trimesh
from studio3d import cli, opened
from studio3d.app.features import knowledge
from studio3d.easy import printer
from studio3d.validate import validate

from test_ready_match import INFO, SLICER


@pytest.fixture(params=["0", "1"], ids=["python", "rust"])
def slicer(request, tmp_path, monkeypatch):
    """A stand-in for Bambu Studio. The answer: what it was told."""
    from studio3d.easy import settings
    if not settings.profiles_dir():
        pytest.skip("needs Bambu Studio's profiles")
    exe, log, do = tmp_path / "slicer", tmp_path / "log", tmp_path / "do.json"
    exe.write_text(SLICER.replace("{python}", sys.executable))
    exe.chmod(0o755)
    for k, v in {"STUDIO3D_BAMBU": exe, "FAKE_SLICER": do, "STUDIO3D_RUST": request.param}.items():
        monkeypatch.setenv(k, str(v))
    monkeypatch.delenv("STUDIO3D_SLICER", raising=False)

    def told(how=20):
        text = ["; total filament weight [g] : 3.40\n; total estimated time: 1h 2m 3s\n"]
        do.write_text(json.dumps({"info": INFO.format(1, 3.4), "text": text, "runs": [how], "log": str(log), "err": "it broke"}))
        return lambda: [json.loads(x) for x in log.read_text().splitlines()]
    return told


@pytest.fixture
def cube(tmp_path):
    p = tmp_path / "long.glb"
    trimesh.creation.box((300, 20, 20)).export(p)
    return str(p)


class Desk:
    def file(self, name):
        return name


def test_an_agent_gets_the_time_and_the_grams(slicer, cube):
    log = slicer()
    r = knowledge._check(Desk(), cube, slice=True)
    d2 = r["dimensions"]["D2_slicer_pass"]
    assert r["print_ready"] and d2["pass"] and d2["print_time"] == "1h 2m 3s" and d2["filament_g"] == 3.4, r
    machine, filament = log()[0][2], log()[0][4][0]
    assert "H3C" in machine["name"] and "PLA" in filament["filament_type"][0]
    r = knowledge._check(Desk(), cube, slice=True, printer="a1", material="PETG")
    assert "A1" in log()[1][2]["name"] and not r["print_ready"] and "256" in str(r["issues"]), "30 cm is too long for the A1"


def test_a_failed_slice_says_why(slicer, cube):
    slicer("nothing")
    d2 = knowledge._check(Desk(), cube, slice=True)["dimensions"]["D2_slicer_pass"]
    assert not d2["pass"] and "it broke" in d2["error"]


def test_a_material_it_does_not_know_is_not_a_bad_model(slicer, cube):
    slicer()
    r = validate(opened.read(cube), material="Wood", bed_mm=(330, 320, 325), do_slice=True)
    assert r.print_ready and "slice_error" in r.dimensions["D2_slicer_pass"]


def test_the_commands(slicer, cube, capsys):
    log = slicer()
    for ask in (["slice", cube], ["validate", cube, "--slice"]):
        assert cli.main(ask) == 0
        said = json.loads(capsys.readouterr().out)
        assert said.get("sliced") or said["print_ready"], said
    printer.save_printer("Desk", "a1", "192.0.2.1", "01S00000000000", "12345678")
    cli.main(["validate", cube])
    assert not json.loads(capsys.readouterr().out)["print_ready"], "it is checked for the printer that was saved"
    cli.main(["slice", cube, "--printer", "h3c"])
    assert "H3C" in log()[-1][2]["name"]


def test_a_list_of_designs_says_what_each_is_like(tmp_path):
    from types import SimpleNamespace

    from studio3d import tools
    from studio3d.app.features import designs
    sign = tools.make("name_sign", {"text": "Hi"}, out=str(tmp_path / "_designs"), name="Sign")
    assert cli.main(["gen-script", "--code", "result = box(P['w'], 9, 9)", "--params", '{"w": 12}', "--name", "Bar", "--no-slice", "--color", "#00ff00", "--out", str(tmp_path / "_builds")]) == 0
    (tmp_path / "_builds" / "bar" / "spec.json").touch()
    app = SimpleNamespace(out=str(tmp_path), home="somebody")
    a = {d["id"]: d for d in designs._all(app, facts=True)}
    assert a["bar"]["size_mm"] == [12, 9, 9] and a["bar"]["grams"] > 0 and a["bar"]["settings"] == {"w": 12} and a["bar"]["colors"] == ["#00ff00"]
    s = a[sign["name"]]
    assert s["tool"] == "name_sign" and len(s["colors"]) == 2 and s["settings"]["text"] == "Hi" and s["size_mm"] == sign["size_mm"]
    assert "size_mm" not in designs._all(app)[0], "the page asks for less"
