"""What only the Rust build plate does: settings for one model, and painted supports and seams."""
import re
import shutil
import zipfile
from pathlib import Path

import pytest
import trimesh

import studio3d
from studio3d import plate as plates
from studio3d import rust
from studio3d.easy import settings

pytestmark = pytest.mark.skipif(not rust.on() or not settings.profiles_dir(), reason="needs the Rust part and Bambu Studio's settings")


@pytest.fixture
def plate(tmp_path):
    (tmp_path / "_uploads").mkdir()
    trimesh.creation.box((20, 20, 40)).export(str(tmp_path / "_uploads" / "tower.stl"))
    p = plates.start(str(tmp_path), "file:tower.stl", "h3c")

    def change(*ops):
        return plates.change(str(tmp_path), p["id"], list(ops))
    change.id = p["id"]
    return change


def no(plate, *ops):
    with pytest.raises(ValueError) as e:
        plate(*ops)
    return str(e.value)


def test_settings_for_one_model(plate):
    a, b = (o["id"] for o in plate({"do": "copy"})["objects"])
    one = plate({"do": "settings", "object": a, "process": {"wall_loops": 5, "sparse_infill_density": "80%"}})["objects"]
    assert one[0]["settings"] == {"wall_loops": "5", "sparse_infill_density": "80%"} and not one[1].get("settings")
    assert "whole print" in no(plate, {"do": "settings", "object": a, "process": {"travel_speed": 300}})
    assert "from 0 to" in no(plate, {"do": "settings", "object": a, "process": {"wall_loops": 900}})
    # a copy takes them along, and null puts one back
    assert plate({"do": "copy", "object": a})["objects"][-1]["settings"]["wall_loops"] == "5"
    left = plate({"do": "settings", "object": a, "process": {"wall_loops": None}})["objects"][0]["settings"]
    assert left == {"sparse_infill_density": "80%"}


def test_supports_and_seams_are_painted_like_colors(plate):
    o = plate({"do": "supports", "mark": "here", "where": {"side": "front"}}, {"do": "seam", "mark": "avoid", "where": {"side": "back"}})["objects"][0]
    part = o["parts"][0]
    assert part["supports"] and part["seam"] and not part["paint"]
    halves = plate({"do": "cut", "axis": "z", "at": 20, "keep": "both"})["objects"]
    assert len(halves) == 2 and all(h["parts"][0]["supports"] and h["parts"][0]["seam"] for h in halves)
    gone = plate({"do": "supports", "object": halves[0]["id"], "mark": "none", "where": {"all": True}})["objects"][0]["parts"][0]
    assert not gone.get("supports") and gone["seam"]
    assert "mark" in no(plate, {"do": "seam", "object": halves[0]["id"], "mark": "sideways", "where": {"all": True}})


def test_the_slicer_gets_all_of_it(plate, tmp_path):
    a = plate({"do": "copy"})["objects"][0]["id"]
    plate({"do": "settings", "object": a, "process": {"wall_loops": 5}}, {"do": "supports", "object": a, "mark": "here", "where": {"side": "front"}})
    made = plates._to_slice(str(tmp_path), plate.id, None)
    assert made["objects"] == [{"process": {"wall_loops": "5"}, "supports": True}, {"process": {}, "supports": False}]
    with zipfile.ZipFile(made["path"]) as z:
        text = "".join(z.read(n).decode() for n in z.namelist() if n.endswith(".model"))
    assert re.search(r'paint_supports="4', text) and "paint_seam" not in text


def test_small_gaps_in_the_paint(plate):
    def paint(*ops):
        return plate(*ops)["objects"][0]["parts"][0]["paint"]
    x, y = plate({"do": "rename", "name": "tower"})["objects"][0]["at"]

    def spot(r, color):
        return {"do": "paint", "color": color, "where": {"at": [x, y, 40], "radius": r}}
    whole = paint(spot(5, "#0000ff"))
    holed = paint(spot(1, "none"))
    assert holed != whole and paint({"do": "gaps", "mm2": 0.5}) == holed
    assert paint({"do": "gaps", "mm2": 6}) not in (holed, None)
    assert not paint({"do": "gaps", "mm2": 500})


def test_layers_that_follow_the_shape(plate, tmp_path):
    a = plate({"do": "copy"})["objects"][0]["id"]
    made = plate({"do": "layers", "object": a, "how": "both"})["objects"]
    assert made[0]["layers"] == "both" and not made[1].get("layers")
    assert "even, smooth" in no(plate, {"do": "layers", "object": a, "how": "odd"})
    assert plate({"do": "copy", "object": a})["objects"][-1]["layers"] == "both"
    assert [o.get("layers") for o in plates._to_slice(str(tmp_path), plate.id, None)["objects"]] == ["both", None, "both"]
    assert not plate({"do": "layers", "object": a, "how": "even"})["objects"][0].get("layers")


def test_several_plates_for_one_thing(plate, tmp_path):
    a, b = (o["id"] for o in plate({"do": "copy"}, {"do": "color", "object": "tower", "color": "#ff0000"})["objects"])
    first = plate({"do": "paint", "object": b, "color": "#0000ff", "where": {"side": "top"}}, {"do": "send", "object": b, "to": "new"})
    assert [(p["number"], p["models"]) for p in first["plates"]] == [(1, 1), (2, 1)] and len(first["objects"]) == 1
    two = plates.get(str(tmp_path), first["plates"][1]["id"]) if hasattr(plates, "get") else plates.shown(str(tmp_path), first["plates"][1]["id"])
    assert two["objects"][0]["id"] == b and two["name"].endswith(", plate 2")
    # colors keep what they look like where the numbers differ
    plates.change(str(tmp_path), two["id"], [{"do": "color", "object": b, "color": "#00ff00"}, {"do": "send", "object": b, "to": 1}])
    now = plates.shown(str(tmp_path), plate.id)
    assert {o["id"]: now["colors"][o["parts"][0]["color"] - 1]["color"] for o in now["objects"]} == {a: "#ff0000", b: "#00ff00"}
    assert "number of another plate" in no(plate, {"do": "send", "object": a, "to": 9})
    # all or nothing, also on the other plate
    no(plate, {"do": "send", "object": a, "to": 2}, {"do": "explode"})
    assert [p["models"] for p in plates.shown(str(tmp_path), plate.id)["plates"]] == [2, 0]


def test_what_finds_no_place_goes_to_more_plates(plate):
    a, b = (o["id"] for o in plate({"do": "add", "source": "file:tower.stl"})["objects"])
    big = [{"do": "size", "object": o, "mm": [200, 200, None]} for o in (a, b)]
    assert "not everything fits" in no(plate, *big, {"do": "arrange"})
    two = plate(*big, {"do": "arrange", "more_plates": True})
    assert [p["models"] for p in two["plates"]] == [1, 1]
    assert "too big" in no(plate, {"do": "size", "mm": [400, 400, None]}, {"do": "arrange", "more_plates": True})


def test_a_file_with_several_plates(plate, tmp_path):
    path = plates._to_slice(str(tmp_path), plate({"do": "copy"}) and plate.id, None)["path"]
    with zipfile.ZipFile(path) as z, zipfile.ZipFile(tmp_path / "_uploads" / "two.3mf", "w") as out:
        ids = re.findall(r'<item objectid="(\d+)"', z.read("3D/3dmodel.model").decode())
        for n in z.namelist():
            text = z.read(n)
            if n.endswith("model_settings.config"):
                each = "".join(f'<plate><metadata key="plater_id" value="{i + 1}"/><model_instance><metadata key="object_id" value="{o}"/></model_instance></plate>' for i, o in enumerate(ids))
                text = text.replace(b"</config>", each.encode() + b"</config>")
            out.writestr(n, text)
    p = plates.start(str(tmp_path), "file:two.3mf", "h3c")
    assert [x["models"] for x in p["plates"]] == [1, 1] and len(p["objects"]) == 1


def test_fins_stand_under_each_model(plate, tmp_path):
    """A fin is part of its model in the file, wherever the model stands and however it is turned."""
    node = shutil.which("node")
    if not node:
        pytest.skip("needs Node")
    arm = trimesh.util.concatenate([trimesh.creation.box((10, 20, 30)), trimesh.creation.box((50, 20, 5), trimesh.transformations.translation_matrix((0, 0, 17.4)))])
    arm.export(str(tmp_path / "_uploads" / "arm.stl"))
    id = plates.start(str(tmp_path), "file:arm.stl", "h3c")["id"]
    o = plates.change(str(tmp_path), id, [{"do": "turn", "axis": "z", "degrees": 30}])["objects"][0]["id"]
    made = plates._to_slice(str(tmp_path), id, None)
    vendor = Path(studio3d.__file__).parent / "easy"
    plan = rust.ask("pipeline.prepare_plate", {
        "path": made["path"], "filaments": made["filaments"], "printer": "h3c", "goal": "everyday", "name": "arm", "out": str(tmp_path), "fins": True,
        "do_slice": False, "node": node, "script": str(vendor / "vendor" / "support-fins.mjs"), "names": str(vendor.parent / "data" / "fin_settings.json")})["plan"]
    assert plan["fins"]["fins"] > 0 and any("snap-off" in n for n in plan["notes"]), plan["notes"]
    with zipfile.ZipFile(tmp_path / plan["job"] / "plate.3mf") as z:
        assert z.read("Metadata/model_settings.config").decode().count("Snap-off fins") == 1
    both, alone = trimesh.load(tmp_path / plan["job"] / "plate.3mf", force="mesh"), trimesh.load(made["path"], force="mesh")
    assert both.volume > alone.volume and both.bounds[0][2] == pytest.approx(0, abs=.01) and both.bounds[1][2] == pytest.approx(alone.bounds[1][2], abs=.01)
    assert (abs(both.bounds - alone.bounds)[:, :2] < 4).all()
    assert o
