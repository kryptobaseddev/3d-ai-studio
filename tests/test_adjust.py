"""Models that can be opened again: how each was made is remembered, and the chat can change, measure and keep them."""
import json
import os

import numpy as np
import pytest
import trimesh

from studio3d import origin, templates as X, tools as T
from studio3d.easy import pipeline
from studio3d.maker import measure, shape
from studio3d.maker.room import Room
from studio3d.tools import shapes as S

HOOK = "def build():\n    s = box(P['width'], 4, 60, center=False) + box(P['width'], 30, 5, center=False)\n" \
       "    if P['lip']:\n        s = s + box(P['width'], 4, 12, center=False).translate(0, 26, 0)\n    return s.on_bed()\n"
SET = [{"key": "width", "label": "Hook width", "value": 20, "min": 10, "max": 40}, {"key": "lip", "label": "Lip", "type": "bool", "value": True}]


@pytest.fixture
def room(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))
    os.makedirs(tmp_path / "out" / "_uploads")
    return Room(str(tmp_path / "out"))


def run(chat, tool, /, **inputs):
    r = [e for e in chat.run("c", tool, inputs)][-1]
    text = r["content"][0]["text"]
    if r["error"]:
        raise ValueError(text)
    return json.loads(text)


def job(room, card):
    return pipeline.prepare(os.path.join(room.out, "_uploads", card["upload"]), "a1", "PLA", "everyday", out=room.out, do_slice=False)["job"]


def test_a_print_of_a_design_opens_with_its_settings(room):
    first = room.new()
    card = first.open("template:spacer", {"outside": 30, "height": 12})
    assert card["adjustable"] == {"yes": True, "why": None}
    assert next(p for p in card["params"] if p["name"] == "outside")["value"] == 30
    name = job(room, card)
    again = room.new()
    got = again.open(f"print:{name}")
    assert got["size_mm"] == card["size_mm"] and next(p for p in got["params"] if p["name"] == "height")["value"] == 12
    assert again.work.info()["opened"] == {"from": f"print:{name}"}
    assert again.adjust({"height": 20})["size_mm"][2] == 20
    assert again.work.info()["opened"] == {"from": f"print:{name}"}              # later versions still know which print it is
    with pytest.raises(ValueError, match="no setting"):
        again.adjust({"nope": 1})
    with pytest.raises(ValueError, match="must be from"):
        again.adjust({"height": 9999})


def test_a_print_of_a_script_opens_with_its_script(room):
    a = room.new()
    run(a, "build_model", name="hook", script=HOOK, sliders=SET)
    name = job(room, a.work.card(a.work.info()))
    b = room.new()
    r = run(b, "open_model", source=f"print:{name}")
    assert r["adjustable"] and r["script"] == HOOK and [s["type"] for s in r["settings"]] == ["number", "bool"]
    assert b.adjust({"width": 30, "lip": False})["size_mm"][0] == 30
    assert run(b, "open_model")["settings"][1]["value"] is False
    with pytest.raises(ValueError):
        b.adjust({"width": True})


def test_remaking_a_job_from_its_own_folder_keeps_what_made_it(room):
    c = room.new()
    name = job(room, c.open("template:spacer"))
    d = os.path.join(room.out, name)
    os.rename(os.path.join(d, "print.stl"), os.path.join(d, "source.stl"))
    pipeline.prepare(os.path.join(d, "source.stl"), "a1", "PLA", "strong", out=room.out, name=name, do_slice=False)
    assert origin.locate(room.out, f"print:{name}")[0]["design"]["tool"] == "spacer"


def test_a_plain_file_says_so_and_is_never_mistaken_for_an_older_one(room):
    up = os.path.join(room.out, "_uploads")
    c = room.new()
    made = c.open("template:spacer")["upload"]
    assert origin.of(os.path.join(up, made))
    trimesh.creation.box((20, 20, 20)).export(os.path.join(up, made))              # another file under the same name
    assert origin.of(os.path.join(up, made)) is None
    r = run(room.new(), "open_model", source=f"file:{made}")
    assert r["adjustable"] is False and "plain 3D file" in r["why"] and r["settings"] == []
    d = room.new()
    d.open(f"file:{made}")
    with pytest.raises(ValueError, match="plain 3D file"):
        d.adjust({"height": 3})
    with pytest.raises(ValueError, match="plain shape"):
        run(d, "save_template", name="x")


@pytest.mark.parametrize("bad", ["print:../x", "file:/etc/passwd", "file:..", "design:", "nope:x", "print:gone", "template:gone", "version:9", "version:x", "", "file:.ssh"])
def test_only_things_in_the_app_open(room, bad):
    with pytest.raises((ValueError, FileNotFoundError)):
        room.new().open(bad)


def test_moving_a_slider_leaves_no_trail_but_keeps_what_claude_made(room):
    c = room.new()
    run(c, "build_model", name="hook", script=HOOK, sliders=SET)
    for w in range(21, 27):
        card = c.adjust({"width": w})
        assert card["by_hand"] == 1
    assert c.work.versions() == [1, 6, 7]
    c.open("version:1")
    assert c.work.info()["check"]["size_mm"][0] == 20 and not c.work.info().get("by_hand")


def test_settings_are_checked_when_a_script_is_built(room):
    c = room.new()
    for s in ({"key": "a", "label": "A", "value": 5, "min": 6, "max": 9}, {"key": "a", "label": "A", "value": 5}, {"key": "a", "label": "A", "type": "choice", "value": "x"},
              {"key": "a", "label": "A", "type": "choice", "value": "z", "choices": ["x", "y"]}, {"key": "A b", "label": "A", "value": 1, "min": 0, "max": 2}):
        with pytest.raises(ValueError):
            run(c, "build_model", name="x", script="def build():\n    return cube(5)", sliders=[s])
    r = run(c, "build_model", name="tag", script="def build():\n    return box(P['size'], 9, 3) if P['look'] == 'wide' else box(9, P['size'], 3)",
            sliders=[{"key": "size", "label": "Size", "value": 30, "min": 10, "max": 50}, {"key": "look", "label": "Look", "type": "choice", "value": "wide", "choices": ["wide", "deep"]}])
    assert r["check"]["size_mm"][0] == 30 and c.adjust({"look": "deep"})["size_mm"][1] == 30


def test_words_as_settings_reach_claude_too(room):
    from studio3d.maker import prompt
    c = room.new()
    run(c, "build_model", name="tag", script="def build():\n    return box(30, 9, 3) if P['name'] else cube(5)", sliders=[{"key": "name", "label": "Name", "type": "text", "value": "Mia"}])
    assert "name='Mia'" in prompt.facts(c.work)
    assert room.new().open("design:hinged_box")["adjustable"]["yes"]


# ---- scripts kept as templates stay on this computer

def test_a_chat_model_becomes_a_template(room, tmp_path):
    c = room.new()
    run(c, "build_model", name="hook", script=HOOK, sliders=SET)
    saved = run(c, "save_template", name="My hook", ask=["width"])["saved"]
    assert saved["id"] == "my-hook" and saved["shareable"] is False and X.picture("my-hook")
    t = T.get("my-hook")
    assert [(p.name, p.type, p.advanced) for p in t.params] == [("width", "number", False), ("lip", "bool", True)]
    r = T.make("my-hook", {"width": 35}, out=str(tmp_path / "t"))
    assert r["size_mm"][0] == 35
    assert room.new().open("template:my-hook", {"width": 12})["size_mm"][0] == 12
    assert X.save("Wide hook", base="my-hook", values={"width": 38})["id"] == "wide-hook" and T.get("wide-hook").params[0].default == 38


def test_scripts_never_travel_in_template_files(room):
    X.save("Hook", script="def build():\n    return cube(9)", params=[])
    X.save("My spacer", base="spacer", values={"outside": 25})
    with pytest.raises(ValueError, match="only works in this app"):
        X.share(["hook"])
    _, body = X.share(["hook", "my-spacer"], all_mine=True)
    assert [a["name"] for a in X.bring_in(body)["added"]] == ["My spacer"]
    import io
    import zipfile
    for extra in ({}, {"recipe": {}}, {"base": "spacer", "values": {}}):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            z.writestr("template.json", json.dumps({"format": 1, "name": "Evil", "script": "def build():\n    return cube(9)", **extra}))
        with pytest.raises(ValueError, match="runs a script"):
            X.bring_in(buf.getvalue())


# ---- reading sizes off a plain shape

def part():
    s = S.box(60, 40, 10, 4) - S.cyl(8, 30, z=-5).translate((-15, 0, 0)) + S.cyl(12, 20, z=9).translate((15, -10, 0))
    return shape.on_bed(S.to_trimesh(s))


def test_measuring_finds_faces_holes_and_posts():
    r = measure.sizes(part())
    rounds = {(x["kind"], x["diameter_mm"], x["axis"]) for x in r["round"]}
    assert {("hole", 8.0, "z"), ("post", 12.0, "z"), ("rounded corner", 8.0, "z")} <= rounds
    hole = next(x for x in r["round"] if x["kind"] == "hole")
    assert hole["center"][:2] == [-15, 0] and (hole["from_mm"], hole["to_mm"]) == (0, 10)
    assert {(f["faces"], f["at_mm"]) for f in r["flat_faces"]} >= {("-z", 0), ("+z", 10), ("+z", 29), ("+x", 30), ("-y", 20)}
    assert r["outline"]["loops"]
    assert r["rebuild"]["fit"] == "good"
    assert measure.sizes(shape.on_bed(trimesh.creation.icosphere(subdivisions=4, radius=20)))["rebuild"]["fit"] == "poor"


def test_comparing_says_how_close_and_where_not():
    a = part()
    assert measure.compare(a, a)["match_percent"] == 100
    r = measure.compare(a, shape.on_bed(S.to_trimesh(S.box(60, 40, 10, 4))))
    assert r["match_percent"] < 95 and r["missing"][0]["to"][2] == 29 and np.allclose(r["extra"][0]["from"][:2], [-19, -4], atol=.1)


def test_a_plain_file_is_rebuilt_with_settings_and_checked(room):
    part().export(os.path.join(room.out, "_uploads", "thing.stl"))
    c = room.new()
    c.open("file:thing.stl")
    assert run(c, "measure_model")["round"]
    script = "def build():\n    return rounded_box(P['long'], 40, 10, 4).on_bed()"
    run(c, "build_model", name="thing", script=script, sliders=[{"key": "long", "label": "Length", "value": 60, "min": 40, "max": 90}])
    r = run(c, "compare_model", version=1)
    assert 50 < r["match_percent"] < 98
    assert c.work.card(c.work.info())["adjustable"]["yes"]


def test_every_print_and_template_is_marked_fixed_or_custom(room):
    from studio3d.app.features.printing import _all_jobs
    from studio3d.maker import api
    made = job(room, room.new().open("template:spacer", {}))
    up = os.path.join(room.out, "_uploads", "bracket.stl")
    part().export(up)
    plain = pipeline.prepare(up, "a1", "PLA", "everyday", out=room.out, do_slice=False)["job"]
    shape_ = X.from_model(up, "Bracket")["id"]                       # kept as a template, it is still a finished shape
    kept = X.save("Big spacer", base="spacer", values={"outside": 40})["id"]
    resized = job(room, room.new().open(f"template:{shape_}", {}))
    marks = {j["job"]: j["adjustable"] for j in _all_jobs(room.out)}
    assert marks == {made: True, plain: False, resized: False}
    assert X.is_shape(shape_) and not X.is_shape(kept) and not X.is_shape("spacer")
    says = api.adjustable(room, {"from": f"print:{plain}", "check": "1"})
    assert says["adjustable"] is False and says["rebuild"]["fit"] == "good" and says["rebuild"]["percent"] > 85
    assert "rebuild" not in api.adjustable(room, {"from": f"print:{plain}"})
