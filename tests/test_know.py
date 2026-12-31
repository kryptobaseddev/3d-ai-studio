"""What the app knows about printing (docs/KNOW.md): the data holds together, rules fit the right models, and a person's choice wins."""
import json
import os
import re

import pytest
import trimesh

from studio3d import kb, know, rust
from studio3d.easy import options, pipeline, settings
from studio3d.spools import store

needs_rust = pytest.mark.skipif(not rust.on(), reason="needs bin/build-native")
needs_bambu = pytest.mark.skipif(not settings.profiles_dir(), reason="needs Bambu Studio's profiles")
FACTS = {"length_mm", "height_mm", "thick_mm", "contact_mm2", "tall", "overhang_mm2", "ceiling_mm2", "ceiling_share", "top_mm2", "thin_share", "hair_share",
         "printer", "material", "goal", "brand", "supports", "braced"}


def box(size, at=(0, 0, 0)):
    b = trimesh.creation.box(size)
    b.apply_translation([at[0], at[1], at[2] + size[2] / 2])
    return b


@pytest.fixture
def table(tmp_path):
    """A wide flat top on a thin leg, saved as it lies."""
    p = str(tmp_path / "table.stl")
    trimesh.boolean.union([box((12, 12, 31)), box((60, 50, 4), (0, 0, 30))]).export(p)
    return p


@pytest.fixture
def ribs(tmp_path):
    """Lines too thin for a full loop, standing on a tag."""
    p = str(tmp_path / "ribs.stl")
    trimesh.boolean.union([box((60, 20, 2)), *[box((0.5, 14, 1.2), (x, 0, 1.9)) for x in range(-24, 25, 4)]]).export(p)
    return p


def test_the_knowledge_holds_together():
    sources = know.read("sources")
    rows = [*know.read("rules"), *know.read("guide"), *know.read("pairs"), *know.read("materials")["materials"]]
    assert not [(r.get("id"), s) for r in rows for s in r["sources"] if s not in sources]
    ids = [r["id"] for r in know.read("rules")]
    assert len(ids) == len(set(ids)) and know.ALL not in ids
    for r in know.read("rules"):
        assert set(r["when"]) <= FACTS and r["sources"] and r["sure"] in ("high", "fair")
        assert {k for d in r["set"].values() for k in d} <= set(r["leave"]), r["id"]       # a person's own value always stops the rule
        assert "layer_height" not in r["set"].get("process", {}) or not r["apply"]          # fins are drawn for a layer height
    traits = know.read("materials")["traits"]
    assert all(set(m["traits"]) == set(traits) for m in know.read("materials")["materials"])
    keys = options.catalog()
    assert not [k for g in know.read("guide") for k in g["keys"] if k not in {**keys["process"], **keys["filament"]}]
    said = json.dumps(rows, ensure_ascii=False)
    assert not re.search("—|Bambu Studio's window|colour|favour", said)
    from studio3d.know import read
    here = open(os.path.join(os.path.dirname(__file__), "..", "rust", "know", "src", "choose.rs")).read()
    assert set(re.findall(r'"([A-Z-]+)"', here.split("const HERE")[1].split(";")[1])) == set(settings.MATERIALS) <= {m["id"] for m in read("materials")["materials"]}


@needs_bambu
def test_every_rule_is_allowed_everywhere():
    for printer in settings.PRINTERS:
        for mat in settings.MATERIALS:
            for goal in settings.GOALS:
                s = options.Setup(printer, mat, goal)
                for r in know.read("rules"):
                    if mat in r["when"].get("material", [mat]) and goal in r["when"].get("goal", [goal]):
                        assert not options.check(s, r["set"])["warnings"] or not r["apply"], (printer, mat, goal, r["id"])


@needs_rust
def test_rules_fit_the_shape(table, ribs):
    def used(file, goal="everyday", **more):
        return [x["id"] for x in know.advise(file, "h3c", "PLA", goal, **more)["used"]]
    assert "slim-trees" in used(table, supports=True) and "slim-trees" not in used(table)
    assert {"fine-walls", "slow-top"} <= set(used(ribs)) and "strong-walls" in used(ribs, "strong")
    assert "fine-walls" not in used(ribs, chosen=["wall_generator"])
    assert "smooth-under" in used(table, "pretty", supports=True) and "silk-shine" in used(table, brand="SUNLU Silk PLA+")
    a = know.advise(ribs, "h3c", "PLA", "everyday", chosen=["wall_generator"], dropped=["wall_generator"], skip=["slow-top"])
    assert a["skip"] == ["slow-top", "fine-walls"] and [x["id"] for x in a["off"]] == ["fine-walls", "slow-top"] and not a["set"]
    a = know.advise(ribs, "h3c", "PLA", "strong", skip=[know.ALL])
    assert not a["used"] and not a["ideas"] and len(a["off"]) == 3


@needs_rust
@needs_bambu
def test_a_print_gets_them_and_keeps_a_no(ribs, tmp_path):
    out = str(tmp_path / "out")
    make = lambda **k: pipeline.prepare(ribs, "h3c", "PLA", "strong", out=out, do_slice=False, name="ribs", **k)        # noqa: E731
    p = make()
    assert p["advice"]["set"]["process"]["wall_generator"] == "arachne" and not any((p["changes"] or {}).values()) and "skip" not in p["asked"]
    preset = settings.build("h3c", "PLA", "strong")
    know.tune(preset, ribs, "h3c", "strong", None, None)
    assert preset["process"]["wall_loops"] == "6" and preset["process"]["top_surface_speed"] == ["60"] * 3
    again = lambda **k: pipeline.prepare(pipeline.source_of(p["dir"]), "h3c", "PLA", "strong", out=out, do_slice=False, into=p["job"], **k)        # noqa: E731
    assert again(skip=["slow-top"])["asked"]["skip"] == ["slow-top"]
    assert [x["id"] for x in again()["advice"]["off"]] == ["slow-top"]
    q = again(changes={"process": {"wall_loops": "5"}})                 # the goal's own number, so the plan has no change to remember it by
    assert set(q["asked"]["skip"]) == {"slow-top", "strong-walls"} and "wall_loops" not in q["advice"]["set"]["process"]
    q = again(changes={"process": {"wall_loops": "8"}}, skip=[])
    assert q["changes"]["process"] == {"wall_loops": "8"} and "strong-walls" not in [x["id"] for x in q["advice"]["used"]]


@needs_rust
@needs_bambu
def test_the_page_turns_one_off_and_takes_up_an_idea(tmp_path):
    from types import SimpleNamespace
    import threading
    from studio3d.app.features import printing
    out, cube = str(tmp_path / "out"), str(tmp_path / "cube.stl")
    box((40, 40, 40)).export(cube)
    p = pipeline.prepare(cube, "h3c", "PLA", "fast", out=out, do_slice=False)
    app = SimpleNamespace(out=out, uploads=out, lock=threading.Lock(), job_dir=lambda j: os.path.join(out, j))
    assert "light-inside" in [x["id"] for x in p["advice"]["ideas"]]
    q = printing.tune(app, {"job": p["job"], "rule": "light-inside", "on": True})
    assert q["changes"]["process"] == {"sparse_infill_pattern": "lightning"} and "light-inside" not in [x["id"] for x in q["advice"]["ideas"]]
    with pytest.raises(ValueError, match="no such advice"):
        printing.tune(app, {"job": p["job"], "rule": "nonsense"})
    assert printing.tune(app, {"job": p["job"], "rule": know.ALL, "on": False})["asked"]["skip"] == [know.ALL]


@needs_rust
def test_filament_for_a_use(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_SPOOLS_DB", str(tmp_path / "s.db"))
    store.add({"material": "PLA", "color": "#ffffff", "brand": "ELEGOO"})
    store.add({"material": "PETG", "color": "#1b2a4a", "brand": "SUNLU", "location": "Shelf", "left_g": 300})
    d = know.choose("outside", material="PLA", need_g=100)
    assert not d["fine"] and d["now"]["lacks"] == ["sun", "water"] and d["best"][0]["material"] == "PETG"
    assert [(s["material"], s["location"], s["loaded"]) for s in d["spools"]] == [("PETG", "Shelf", False)]
    assert not know.choose("outside", need_g=400)["spools"]             # not enough left on it
    assert know.choose("hot")["best"][0]["material"] == "ASA" and know.choose("bends")["best"][0]["prints_here"] is False
    assert "ASA" not in [b["material"] for b in know.choose("outside", model="A1")["best"]]           # it has no door to shut
    with pytest.raises(ValueError, match="choose one of"):
        know.choose("space")


@needs_rust
def test_what_sticks_to_what():
    assert know.pair("PETG", "PLA-CF")["stick"] == "no" and know.pair("tpu", "petg")["stick"] == "well" and know.pair("PLA", "PLA")["stick"] == "well"
    assert know.pair("PLA", "WOOD")["stick"] is None
    assert know.filament_advice()["uses"]["outside"] == "Lives outdoors"


def test_an_agent_finds_it_by_asking():
    assert "PLA and PETG together in one print" in [x["title"] for x in kb.search("does PETG stick to PLA")]
    assert any("Arachne at 50" in x["title"] for x in kb.search("arachne 50 degrees wall transition angle"))


def test_without_rust_prints_are_as_before(ribs, tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    p = pipeline.prepare(ribs, "h3c", "PLA", "strong", out=str(tmp_path / "out"), do_slice=False)
    assert p["advice"] is None
    with pytest.raises(ValueError, match="Rust part"):
        know.filament_advice(use="outside")


def test_a_print_is_made_even_when_no_advice_can_be_given(monkeypatch, tmp_path):
    def broken(*a, **k):
        raise OSError("rules.json is gone")
    monkeypatch.setattr(know, "advise", broken)
    assert know.tune({"material": "PLA", "process": {}}, str(tmp_path / "x.stl"), "H3C", "everyday", None, None) is None


@needs_rust
def test_searching_gives_the_same_in_rust_and_python():
    for q in ("does PETG stick to PLA", "overhang angle support 45 degrees", "arachne 50 degrees wall", "", "the", "zzzqq", "ASA outdoors sun", "Clearance for a hinge?", "boolean union fails coplanar", "é 0.2 mm"):
        for k in (1, 4, 30):
            assert kb.search(q, k) == kb.search.python(q, k), q
