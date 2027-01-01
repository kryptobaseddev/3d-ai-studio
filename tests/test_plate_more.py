"""What only the Rust build plate does: settings for one model, and painted supports and seams."""
import re
import zipfile

import pytest
import trimesh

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
