"""The build plate: laying out, painting and cutting, by a person's page or an agent."""
import json
import os
import threading
from types import SimpleNamespace

import numpy as np
import pytest
import trimesh

from studio3d import plate, rust
from studio3d.easy import colors


@pytest.fixture(autouse=True, params=["rust", "python"])
def language(request, monkeypatch):
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not rust.on():
        pytest.skip("the Rust part is not built")


@pytest.fixture
def out(tmp_path):
    os.makedirs(tmp_path / "_uploads")
    m = trimesh.creation.box((60, 40, 30))
    m.export(tmp_path / "_uploads" / "block.stl")
    return str(tmp_path)


@pytest.fixture
def p(out):
    return plate.start(out, "file:block.stl", "h3c")


def _go(out, p, *ops):
    return plate.change(out, p["id"], list(ops))


def _seen(out, p, i=0):
    return plate.read(out, p["id"])["objects"][i]


def test_a_model_starts_in_the_middle_of_the_right_plate(out, p):
    assert p["printer"]["bed"][:2] == [330, 320] and p["objects"][0]["at"] == [165, 160]
    assert plate.start(out, "file:block.stl", "a1")["printer"]["bed"][:2] == [256, 256]
    with pytest.raises((ValueError, OSError)):
        plate.start(out, "file:../../etc/passwd", "h3c")


def test_turning_sizing_and_laying_keep_it_on_the_plate(out, p):
    _go(out, p, {"do": "turn", "axis": "x", "degrees": 90})
    assert _seen(out, p)["size_mm"] == [60, 30, 40] and _seen(out, p)["from_mm"][2] == 0
    _go(out, p, {"do": "size", "longest_mm": 120}, {"do": "lay", "side": "best"})
    s = _seen(out, p)
    assert sorted(s["size_mm"]) == [60, 80, 120] and s["size_mm"][2] == 60 and s["from_mm"][2] == 0


def test_all_changes_happen_or_none(out, p):
    with pytest.raises(ValueError):
        _go(out, p, {"do": "move", "x": 50, "y": 50}, {"do": "explode"})
    assert plate._raw(out, p["id"])["objects"][0]["at"] == [165, 160]


def test_copies_are_arranged_without_touching(out, p):
    q = _go(out, p, {"do": "copy", "count": 11}, {"do": "arrange"})
    assert len(q["objects"]) == 12 and plate.problems(out, q) == []
    _go(out, p, *[{"do": "move", "object": o["id"], "x": 100, "y": 100} for o in q["objects"][:2]])
    assert "in each other's way" in plate.problems(out, plate._raw(out, p["id"]))[0]
    _go(out, p, {"do": "move", "object": q["objects"][5]["id"], "x": 0, "y": 0})
    assert any("over the edge" in s for s in plate.problems(out, plate._raw(out, p["id"])))


def _area_by_color(out, p):
    by = {}
    for m, part in plate._colored(out, plate._raw(out, p["id"])):
        by[part.color] = by.get(part.color, 0) + m.area
    return by


def test_paint_is_exact_and_survives_a_cut_and_a_mirror(out, p):
    _go(out, p, {"do": "paint", "color": "#2a9d8f", "where": {"from_mm": 10, "to_mm": 14}})
    assert _area_by_color(out, p)["#2a9d8f"] == pytest.approx(2 * (60 + 40) * 4, rel=.01)
    _go(out, p, {"do": "mirror", "axis": "x"}, {"do": "cut", "axis": "x", "at": 20})
    q = plate._raw(out, p["id"])
    assert len(q["objects"]) == 2 and plate.problems(out, q) == []
    assert _area_by_color(out, p)["#2a9d8f"] == pytest.approx(2 * (60 + 40) * 4, rel=.02)      # the new faces are not painted
    assert sorted(o["size_mm"][0] for o in plate.read(out, p["id"])["objects"]) == [20, 40]


def test_a_side_and_a_spot_can_be_painted_and_cleaned(out, p):
    _go(out, p, {"do": "paint", "color": "#111111", "where": {"side": "top"}})
    assert _area_by_color(out, p)["#111111"] == pytest.approx(60 * 40, rel=.001)
    _go(out, p, {"do": "paint", "color": "none", "where": {"all": True}}, {"do": "paint", "color": "#111111", "where": {"at": [165, 160, 30], "radius": 5}})
    assert _area_by_color(out, p)["#111111"] == pytest.approx(np.pi * 25, rel=.05)


def test_pegs_fit_their_holes(out, p):
    q = _go(out, p, {"do": "cut", "axis": "z", "at": 12, "pegs": True})
    assert [o["name"] for o in q["objects"]][2:] == ["Peg 1", "Peg 2"] and plate.problems(out, q) == []


def test_the_page_can_save_only_what_makes_sense(out, p):
    ok = json.loads(json.dumps(plate._raw(out, p["id"])))
    ok["objects"][0]["at"] = [100, 90]
    rev = plate.put(out, p["id"], ok["rev"], ok)["rev"]
    with pytest.raises(ValueError, match="somewhere else"):
        plate.put(out, p["id"], ok["rev"], ok)
    for bad in ({"at": [float("nan"), 0]}, {"size": [0, 1, 1]}, {"turn": [0, 0, 0, 0]}):
        broken = json.loads(json.dumps(ok))
        broken["objects"][0].update(bad)
        with pytest.raises(ValueError):
            plate.put(out, p["id"], rev, broken)
    broken = json.loads(json.dumps(ok))
    broken["objects"][0]["parts"][0]["shape"] = "../../secret"
    with pytest.raises(ValueError):
        plate.put(out, p["id"], rev, broken)
    for key in ("../x", "", "a/b"):
        with pytest.raises(ValueError):
            plate.file_of(out, key, "mesh")
    with pytest.raises(ValueError):
        plate.keep_paint(out, "<script>")


def test_a_print_keeps_places_paint_and_the_way_back(out, p):
    _go(out, p, {"do": "copy"}, {"do": "paint", "object": p["objects"][0]["id"], "color": "#2a9d8f", "where": {"from_mm": 10, "to_mm": 14}}, {"do": "arrange"})
    app = SimpleNamespace(out=out, lock=threading.RLock())
    plan = plate.ready(app, p["id"])
    made = colors.Plate(os.path.join(out, plan["job"], "plate.3mf"))
    assert made.used == {1, 2} and len(made.groups) == 2
    want = [o["from_mm"][:2] for o in plate.read(out, p["id"])["objects"]]
    have = [np.min([m.bounds[0] for m, _ in g], axis=0)[:2].tolist() for g in made.groups]
    assert np.allclose(sorted(want), sorted(have), atol=.02)
    assert plate.start(out, f"print:{plan['job']}")["id"] == p["id"]            # opens the same plate again
    assert plate.ready(app, p["id"])["job"] == plan["job"]                      # and updates the same print
    os.remove(os.path.join(out, plan["job"], "from-plate.json"))
    again = plate.start(out, f"print:{plan['job']}")                            # or reads the print's own file, paint included
    assert again["id"] != p["id"] and len(again["objects"]) == 2
    assert _area_by_color(out, again)["#2a9d8f"] == pytest.approx(800, rel=.01)
    assert plate.start(out, f"print:{plan['job']}")["id"] == again["id"]


def test_words_come_back_on_the_same_model_with_its_paint(out, p):
    from studio3d.tools import export
    _go(out, p, {"do": "mirror", "axis": "x"}, {"do": "paint", "color": "#2a9d8f", "where": {"from_mm": 10, "to_mm": 14}}, {"do": "move", "x": 90, "y": 80})
    o = plate._raw(out, p["id"])["objects"][0]
    up = plate.as_upload(out, p["id"], o["id"])
    words = trimesh.creation.box((20, 6, 1))
    words.apply_translation((5, 0, 30.5))
    block = trimesh.creation.box((60, 40, 30))
    block.apply_translation((0, 0, 15))
    os.makedirs(os.path.join(out, "_tools", "made"))
    part = lambda n, c: SimpleNamespace(piece="main", name=n, color=c)
    export.color_3mf([(block, part("model", "#8ecae6")), (words, part("Text", "#023047"))], os.path.join(out, "_tools", "made", "model.3mf"), "made")
    q = _go(out, p, {"do": "swap", "object": o["id"], "upload": up, "made": "made"})["objects"]
    assert len(q) == 1 and q[0]["id"] == o["id"] and np.allclose(q[0]["at"], [90, 80])
    by = _area_by_color(out, p)
    assert by["#2a9d8f"] == pytest.approx(800, rel=.02) and by["#023047"] == pytest.approx(words.area) and "#8ecae6" not in by


def test_overlaps_are_not_sliced(out, p):
    q = _go(out, p, {"do": "copy"})
    _go(out, p, *[{"do": "move", "object": o["id"], "x": 100, "y": 100} for o in q["objects"]])
    with pytest.raises(ValueError, match="way"):
        plate.ready(SimpleNamespace(out=out, lock=threading.RLock()), p["id"])
