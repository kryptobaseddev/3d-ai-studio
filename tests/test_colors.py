"""Printing in several colors: reading the file, the free spot for the tower, and the whole way to a sliced print."""
import re
import zipfile
from types import SimpleNamespace

import pytest
import trimesh

from studio3d.easy import colors, pipeline
from studio3d.tools import export

WHITE, NAVY = "#ffffff", "#042f56"


def _box(size, at):
    m = trimesh.creation.box(size)
    m.apply_translation([at[0], at[1], at[2] + size[2] / 2])
    return m


def _part(piece, color):
    return SimpleNamespace(piece=piece, name=piece, color=color)


@pytest.fixture
def tag(tmp_path):
    path = str(tmp_path / "tag.3mf")
    export.color_3mf([(_box([50, 20, 2.4], [0, 0, 0]), _part("tag", WHITE)), (_box([30, 8, 1.2], [0, 0, 2.4]), _part("tag", NAVY))], path, "tag")
    return path


def _change(path, name, fn):
    with zipfile.ZipFile(path) as z:
        files = {n: z.read(n) for n in z.namelist()}
    files[name] = fn(files[name].decode()).encode()
    with zipfile.ZipFile(path, "w") as z:
        for n, b in files.items():
            z.writestr(n, b)


def _use(a="PETG", b="PETG"):
    return [{"color": WHITE, "material": a, "filament": None, "slot": [32, 0]}, {"color": NAVY, "material": b, "filament": None, "slot": None}]


def test_paint_is_read_like_bambu_studio_writes_it():
    assert colors._paint("4") == {1: 1} and colors._paint("8") == {2: 1} and colors._paint("0C") == {3: 1} and colors._paint("1C") == {4: 1}
    assert colors._paint("08443") == {1: .5, 2: .25, 0: .25}       # a triangle cut in four
    with pytest.raises(ValueError, match="paint"):
        colors._paint("3")


def test_parts_paint_and_places_survive(tag, tmp_path):
    p = colors.Plate(tag)
    assert p.colors == [WHITE, NAVY] and p.used == {1, 2} and len(p.groups) == 1
    assert colors.several(tag) == [WHITE, NAVY]
    _change(tag, colors.MODEL, lambda x: re.sub(r"(<triangle [^/]*)/>", r'\1 paint_color="0C"/>', x, count=1))
    p = colors.Plate(tag)
    assert p.used == {1, 2, 3} and colors.several(tag) is None                    # painted with a color the file doesn't name
    moved = str(tmp_path / "moved.3mf")
    p.write(moved, (100, 50, 0))
    again = colors.Plate(moved)
    assert again.used == {1, 2, 3} and again.mesh.bounds[0].round(3).tolist() == [75, 40, 0]
    p.write(moved, (0, 0, 0), one=True)
    assert colors.Plate(moved).used == {1} and p.used == {1, 2, 3}
    p.write(moved)
    assert colors.Plate(moved).used == {1, 2, 3}                                   # writing changes nothing it holds


@pytest.mark.parametrize("on", "01")
@pytest.mark.parametrize("inside", ["cube", "nothing"])
def test_a_small_file_that_repeats_itself_is_turned_away(tag, tmp_path, monkeypatch, on, inside):
    monkeypatch.setenv("STUDIO3D_RUST", on)
    monkeypatch.setattr(colors, "MOST_USES", 5000)                  # Python takes half a minute to count to the real one

    def repeat(x):
        nest = "".join(f'<object id="{100 + i}"><components>{f"<component objectid=\'{101 + i}\'/>" * 50}</components></object>' for i in range(7))
        last = re.search(r"<mesh>.*?</mesh>", x, re.S)[0] if inside == "cube" else ""
        return re.sub(r"<build>.*</build>", '<build><item objectid="100"/></build>', x.replace("</resources>", f'{nest}<object id="107">{last}</object></resources>'))
    _change(tag, colors.MODEL, repeat)
    with pytest.raises(ValueError, match="too big"):
        colors.Plate(tag)
    assert colors.several(tag) is None
    with pytest.raises(ValueError, match="too large"):              # and in one color, it isn't opened either
        pipeline.prepare(tag, out=str(tmp_path / "out"), do_slice=False)


def test_the_tower_gets_a_free_spot_or_a_plain_no():
    x, y = colors.room([[140, 150, 190, 170]], (330, 320, 325), (46, 46))
    assert x + 46 <= 134.01 or x >= 196 - .01 or y + 46 <= 144.01 or y >= 176 - .01
    assert colors.room([[5, 5, 325, 315]], (330, 320, 325), (36, 36)) is None


def test_what_cannot_work_is_said_plainly(tag, tmp_path):
    out = str(tmp_path / "jobs")
    with pytest.raises(ValueError, match="don't stick"):
        pipeline.prepare_plate(tag, _use("PLA", "PETG"), out=out, arrange=True)
    with pytest.raises(ValueError, match="only 1 filaments"):
        pipeline.prepare_plate(tag, _use()[:1], out=out, arrange=True)
    with pytest.raises(ValueError, match="edge of the plate"):
        pipeline.prepare_plate(tag, _use(), out=out)
    full = str(tmp_path / "full.3mf")
    export.color_3mf([(_box([310, 300, 2], [165, 160, 0]), _part("a", WHITE)), (_box([10, 10, 1], [165, 160, 2]), _part("a", NAVY))], full, "a")
    with pytest.raises(ValueError, match="no room"):
        pipeline.prepare_plate(full, _use(), out=out)


def test_a_colored_model_becomes_a_colored_print(tag, tmp_path):
    out = str(tmp_path / "jobs")
    p = pipeline.prepare(tag, "h3c", "PETG", out=out, do_slice=False)              # nothing special to ask for
    assert [c["color"] for c in p["colors"]] == [WHITE, NAVY] and p["asked"]["filaments"][1]["material"] == "PETG"
    assert not any("supports are on" in n for n in p["notes"])                       # letters on a tag hang over nothing
    job = tmp_path / "jobs" / p["job"]
    assert (job / "print.glb").stat().st_size and trimesh.load(job / "print.stl").bounds.mean(0)[:2].round(1).tolist() == [165, 160]
    kept = pipeline.prepare_plate(tag, _use(), out=out, into=p["job"], arrange=True, do_slice=False)
    again = pipeline.prepare(pipeline.source_of(str(job)), "h3c", "PETG", "strong", out=out, into=p["job"], do_slice=False)
    assert again["asked"]["filaments"] == kept["asked"]["filaments"] and again["goal"] == "strong"
    other = pipeline.prepare(pipeline.source_of(str(job)), "h3c", "PLA", out=out, into=p["job"], do_slice=False)
    assert {c["material"] for c in other["colors"]} == {"PLA"}
    plain = pipeline.prepare(pipeline.source_of(str(job)), "h3c", "PLA", out=out, into=p["job"], do_slice=False, one_color=True)
    assert "colors" not in plain and not (job / "print.glb").exists()


@pytest.mark.skipif(not pipeline.bambu_exe(), reason="needs Bambu Studio")
def test_real_slice_in_two_colors(tag, tmp_path):
    p = pipeline.prepare_plate(tag, _use(), out=str(tmp_path / "jobs"), arrange=True)
    assert p["slice"]["sliced"], p["slice"]
    assert all(c["grams"] > .2 for c in p["colors"]) and p["color_cost"]["changes"] == 1 and p["color_cost"]["grams"] > 0
    t = p["tower"]
    assert t["y"] + t["depth"] < 150 or t["y"] > 170 or t["x"] > 190 or t["x"] + t["width"] < 140
    text = zipfile.ZipFile(tmp_path / "jobs" / p["job"] / "print.gcode.3mf").read("Metadata/plate_1.gcode").decode()
    assert re.findall(r"^T[01]$", text, re.M)[-1] == "T1"
