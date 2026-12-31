"""The design tools: every one builds, moving parts really move, and nothing leaks out of the app."""
import json
import os
import sys
import threading
import urllib.error
import urllib.request
import wave
import zipfile
from collections import deque

import numpy as np
import pytest
import trimesh
from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "harness"))

from conftest import HOME
from studio3d import tools as T  # noqa: E402
from studio3d.app.server import App  # noqa: E402
from studio3d.easy import pipeline, settings  # noqa: E402
from studio3d.tools import core, shapes as S  # noqa: E402

MODELS = [t.id for t in T.TOOLS.values() if t.makes == "model"]


@pytest.fixture(scope="session")
def fx(tmp_path_factory):
    d = tmp_path_factory.mktemp("fx")
    im = Image.new("RGB", (400, 400), "white")
    g = ImageDraw.Draw(im)
    g.ellipse((70, 110, 330, 370), fill="#f4a62a")
    g.polygon([(90, 190), (110, 40), (200, 130)], fill="#f4a62a")
    g.polygon([(310, 190), (290, 40), (200, 130)], fill="#f4a62a")
    g.ellipse((130, 190, 170, 240), fill="#202020")
    g.ellipse((230, 190, 270, 240), fill="#202020")
    im.save(d / "cat.png")
    (d / "logo.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="90" height="90" rx="12" '
                                'fill="#1144aa"/><path d="M45 15 A30 30 0 1 1 44.9 15 Z M45 30a15 15 0 1 0 .1 0z" fill="#fff"/></svg>')
    t = np.arange(16000) / 8000
    with wave.open(str(d / "a.wav"), "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(8000)
        w.writeframes((np.sin(t * 2000) * np.abs(np.sin(t * 5)) * 20000).astype("<i2").tobytes())
    egg = trimesh.creation.icosphere(subdivisions=3, radius=30)
    egg.apply_scale([1, .8, 1.2])
    egg.export(d / "egg.stl")
    trimesh.creation.capsule(height=130, radius=13).apply_transform(
        trimesh.transformations.rotation_matrix(np.pi / 2, [0, 1, 0])).export(d / "worm.stl")
    painted(d / "painted.3mf")
    return d


def painted(path):
    b = trimesh.creation.box((30, 30, 30)).subdivide().subdivide().subdivide()
    vs = "".join('<vertex x="%g" y="%g" z="%g"/>' % tuple(v) for v in b.vertices)
    ts = "".join('<triangle v1="%d" v2="%d" v3="%d"%s/>' % (*f, ' paint_color="8"' if c[2] > 14.9 else "")
                 for f, c in zip(b.faces, b.triangles_center))
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("3D/3dmodel.model", '<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">'
                   f'<resources><object id="1" type="model"><mesh><vertices>{vs}</vertices><triangles>{ts}</triangles></mesh></object>'
                   '</resources><build><item objectid="1"/></build></model>')
        z.writestr("Metadata/project_settings.config", json.dumps({"filament_colour": ["#FFFFFF", "#FF0000"]}))


def example(t, fx):
    """The least a person must fill in."""
    file = {"image": "cat.png", "svg": "logo.svg", "logo": "logo.svg", "audio": "a.wav",
            "model": {"make_flexi": "worm.stl", "split_colors": "painted.3mf"}.get(t.id, "egg.stl")}
    p = {q.name: str(fx / file[q.type]) if q.type in core.FILES else q.default for q in t.params if q.required or q.type == "image"}
    return {**p, **{"make_flexi": {"joints": 3}, "make_holder": {"tall": 140}}.get(t.id, {})}


def solids(tool, **p):
    """{piece name: solid}, each centered in x and y with its bottom at 0."""
    out = {}
    for x in T.build(tool, p)[2].parts:
        out[x.piece] = S.join(out[x.piece], x.solid) if x.piece in out else x.solid
    return {k: S.center(v) for k, v in out.items()}


def hit(a, b):
    return (a ^ b).volume()


# ---- every tool

@pytest.mark.parametrize("tid", MODELS)
def test_every_tool_makes_solid_parts_that_fit_a_printer(tid, fx):
    t, _, b = T.build(tid, example(T.get(tid), fx))
    pieces = {}
    for x in b.parts:
        m = S.to_trimesh(x.solid)
        assert m.is_watertight and m.volume > .05, x.name
        pieces.setdefault(x.piece, []).append(m.bounds)
    for k, bs in pieces.items():
        bs = np.array(bs)
        size = bs[:, 1].max(0) - bs[:, 0].min(0)
        assert abs(bs[:, 0, 2].min()) < 1e-3, f"{k} floats"
        assert any(S.fits(size, q["bed"]) for q in settings.PRINTERS.values()), f"{k} is {size}"


def test_selling_tools_answer(fx):
    r = T.make("print_cost", {"grams": 100, "hours": 0.05, "spool_price": 20, "minutes": 0, "extras": 0, "printer_price": 0,
                              "power_price": 0, "waste": 0, "margin": 50})
    assert r["numbers"] == {"cost": 2.0, "price": 4.0}
    r = T.make("shop_profit", {"price": 20, "shipping_paid": 0, "shipping_cost": 0, "cost": 5})
    assert r["numbers"]["fees"] == pytest.approx(.2 + .25 + 20 * .095) and r["numbers"]["keep"] == pytest.approx(12.65)
    r = T.make("listing_text", {"item": "Dragon keychain"})["numbers"]
    assert r["title_length"] <= 140 and len(r["tags"]) <= 13 and all(len(x) <= 20 for x in r["tags"])
    assert T.make("sales_plan", {})["steps"]


def test_every_tool_has_a_picture_and_plain_settings():
    for t in T.TOOLS.values():
        assert t.makes == "answer" or os.path.isfile(core.picture_path(t.id)), t.id
        names = {p.name for p in t.params}
        for p in t.params:
            assert set(p.show_if or {}) <= names and p.label, (t.id, p.name)
            if p.type in ("number", "integer", "choice"):
                assert p.read(p.default) == p.default, (t.id, p.name)
    json.dumps(T.catalog())


# ---- moving parts

def screws_on(male, female, zs):
    """Turning finds a free position at each height, and pulling straight up at that turn is blocked."""
    for z in zs:
        over = [hit(male, female.rotate((0, 0, a)).translate((0, 0, z))) for a in range(0, 360, 15)]
        assert min(over) < .02, f"jams at {z}: {min(over):.2f}"
        assert max(over) > 1, f"slips at {z}"


@pytest.mark.parametrize("size", ["M8", "M12", "M20"])
def test_nut_turns_on_its_bolt(size):
    p = solids("bolt", size=size, length=40)
    top = p["bolt"].bounding_box()[5]
    screws_on(p["bolt"], p["nut"], [top - 25, top - 20.3])


def test_jar_lid_screws_down_flat():
    p = solids("screw_jar", width=60, height=30)
    jar, lid = p["jar"], p["lid"].rotate((180, 0, 0))
    lid = lid.translate((0, 0, -lid.bounding_box()[2]))
    screws_on(jar, lid, [30.05, 32, 35])


def test_box_lid_presses_on():
    p = solids("lidded_box", width=70, height=30)
    lid = p["lid"].rotate((180, 0, 0))
    lo = lid.bounding_box()[2]
    top = p["box"].bounding_box()[5]
    turned = [lid.rotate((0, 0, a)).mirror(m) for a in (0, 180) for m in ((1, 0, 0), (0, 1, 0))]
    assert min(hit(p["box"], x.translate((0, 0, top - lo - 6))) for x in turned) < .5


def test_hinge_opens_and_shuts_without_fusing():
    parts = {x.name: x.solid for x in T.build("hinged_box", {"width": 60, "depth": 40, "height": 24})[2].parts}
    base, lid = parts["base"], parts["lid"]
    h = 24 / 2 + 2
    y = base.bounding_box()[1] + 40 + 2 * 2 + 6.5 / 2 + 1.2           # the axis stands off the box by half a barrel
    for a in (0, 30, 60, 90, 120, 150):
        assert hit(base, about(lid, y, h, a)) < .3, a
    assert hit(base, about(lid, y, h, 180)) < .1
    assert hit(base, about(lid, y, h, 178)) > 3                       # the catch has to click over
    assert len(S.join(base, lid).decompose()) == 2
    assert hit(base, lid.translate((0, 3, 0))) > 1                    # and it cannot be pulled off


def about(s, y, z, a):
    return s.translate((0, -y, -z)).rotate((a, 0, 0)).translate((0, y, z))


def test_pen_case_opens_holds_full_size_pens_and_lets_the_tray_out():
    from studio3d.tools import cases
    p = core.Settings(core.read_params(T.get("pen_case"), {"text": "Insulin Pens"}))
    s, made = cases.closed(p)
    base, lid, tray = made["base"], made["lid"], made["tray"]
    assert hit(base, lid) + hit(base, tray) + hit(lid, tray) < .01
    for a in (-1, -3, -10, -45, -90, -135, -180):
        opened = about(lid, s.W / 2 + cases.OFF, s.rim, a)
        assert hit(opened, base) + hit(opened, tray) < .01, a
    assert all(hit(base, tray.translate((0, 0, z))) < .01 for z in (1, 6, 12, 20))
    pen = S.cyl(22, 177).translate((0, 0, -88.5)).rotate((0, 90, 0))
    for k in range(3):
        low = pen.translate((0, -s.win / 2 + (k + .5) * s.slot + k * cases.THIN, 2.52 + 11))
        assert hit(low, base) + hit(low, tray) < .01
    slot = (s.win - 1 - s.bay - 6 * cases.THIN) / 4
    assert slot >= 22.5
    for y in (s.bay / 2 + cases.THIN + slot / 2, s.bay / 2 + 2 * cases.THIN + 1.5 * slot):
        high = pen.translate((0, y, s.tray + cases.TRAY + 11.05))
        assert hit(high.mirror((0, 1, 0)), tray) < .01
        assert hit(high, base) + hit(high, tray) + hit(high, lid) < .01
    # nothing of the tray is outside the case, and 14 mm is free on both sides of its handle
    b, t = [(-s.L / 2, -s.W / 2), (s.L / 2, s.W / 2)], tray.bounding_box()
    assert b[0][0] < t[0] and b[0][1] < t[1] and t[3] < b[1][0] and t[4] < b[1][1] and t[5] < s.top - cases.TOP
    for k in (-1, 1):
        assert hit(S.box(60, 14, 13, z=s.tray + cases.TRAY + .75).translate((0, k * 8.7, 0)), tray) < .01
    # the latch: free of the case, held behind its bar, and out of the way when it swings up
    bar = cases.outside(s, 0, False, S.cyl(5, 40).translate((0, 0, -20)).rotate((0, 90, 0)).translate((0, cases.OFF, s.catch[1])))
    blade = cases.latch(s.catch[0] - s.catch[1])
    at = lambda a: cases.outside(s, 0, False, blade.rotate((0, 0, a)).transform([[0, 0, 1, -cases.LATCH / 2], [1, 0, 0, cases.OFF], [0, 1, 0, s.catch[0] - .7]]))
    assert hit(at(0), bar) + hit(at(0), base) + hit(at(0), lid) < .01
    assert hit(at(5), bar) > 1 and hit(at(30), bar) + hit(at(30), base) + hit(at(30), lid) < .01


@pytest.mark.parametrize("width,height,pens", [(12.75, 3.5, 22), (12.75, 3.5, 23), (10, 2.6, 22), (16, 5, 22)])
def test_pen_cases_stack_on_their_feet(width, height, pens):
    from studio3d.tools import cases
    ask = {"text": "Insulin Pens", "foot_width": width, "foot_height": height, "pen_width": pens}
    p = core.Settings(core.read_params(T.get("pen_case"), ask))
    s, made = cases.closed(p)
    base, lid, tray = made["base"], made["lid"], made["tray"]
    foot = cases.each(s, S.cyl(width, height, z=cases.SEAT - height))              # four bumpers stuck in the pockets
    assert hit(foot, base) < .01
    gap = height - cases.SEAT - s.dimple                                         # the case above rests on its feet, just off the lid
    assert .3 < gap and s.dimple >= .8
    up = lambda m, x=0, y=0, z=0: m.translate((x, y, s.top + gap + z))
    assert hit(up(foot), lid) + hit(up(base), lid) < .01 and hit(up(foot, z=-.1), lid) > 1
    for x, y in ((1.2, 0), (-1.2, 0), (0, 1.2), (0, -1.2)):
        assert hit(up(foot, x, y), lid) > .1                                     # it can't slide off
    assert hit(base, lid) + hit(base, tray) + hit(lid, tray) < .01
    for a in (-3, -45, -135):
        assert hit(about(lid, s.W / 2 + cases.OFF, s.rim, a), base) < .01
    pen = S.cyl(pens, 177).translate((0, 0, -88.5)).rotate((0, 90, 0))
    slot = (s.win - 1 - s.bay - 6 * cases.THIN) / 4
    for k in range(3):
        assert hit(pen.translate((0, -s.win / 2 + (k + .5) * s.slot + k * cases.THIN, cases.FLOOR + cases.LIP + pens / 2)), base) < .01
    for y in (s.bay / 2 + cases.THIN + slot / 2, s.bay / 2 + 2 * cases.THIN + 1.5 * slot):
        high = pen.translate((0, y, s.tray + cases.TRAY + pens / 2 + .02))
        assert hit(high, lid) + hit(high.mirror((0, 1, 0)), lid) + hit(high, tray) < .01
    own = cases.foot(p)                                                          # the printed one: snug in the pocket, loose in the dimple
    seat = own.translate((*s.feet[0], cases.SEAT - height))
    assert len(own.decompose()) == 1 and 0 < hit(seat, base) < 3 and hit(up(seat), lid) < .01


def test_pen_case_words_and_logo_go_where_they_are_put():
    from studio3d.tools import cases
    def at(**more):
        p = core.Settings(core.read_params(T.get("pen_case"), {"text": "Ada", **more}))
        return {n: c.bounds() for n, c, _ in cases.drawing(p, 176, 120)}
    was, now = at(), at(text_x=30, text_y=-12, logo_x=-40)
    assert np.allclose(np.subtract(now["words"], was["words"]), [30, -12, 30, -12], atol=.01)
    assert np.allclose(np.subtract(now["logo"], was["logo"]), [-40, 0, -40, 0], atol=.01)
    far = at(text_x=90, text_y=90, logo_x=-90, logo_y=-90)
    assert far["words"][2] <= 88.01 and far["words"][3] <= 60.01 and far["logo"][0] >= -88.01 and far["logo"][1] >= -60.01


@pytest.mark.parametrize("pins", ["printed", "screws"])
def test_pen_case_prints_on_one_plate_in_its_colors(pins, tmp_path, monkeypatch):
    from studio3d.easy import colors, pipeline
    r = T.make("pen_case", {"text": "Insulin Pens", "pins": pins}, out=str(tmp_path / "d"))
    assert not r["warnings"] and r["size_mm"][0] <= 327 and r["size_mm"][1] <= 314
    (tmp_path / "up").mkdir()
    name = core.hand_over(r["dir"], str(tmp_path / "up"))
    path = str(tmp_path / "up" / name)
    assert name.endswith(".3mf") and colors.several(path) == ["#f4f4f2", "#1d3557"]
    plan = pipeline.prepare(path, "h3c", "PETG", "fast", out=str(tmp_path / "e"), do_slice=False)
    assert len(plan["colors"]) == 2 and not plan["issues"]
    hangs = lambda plan: any("supports are on" in n for n in plan["notes"])
    monkeypatch.setattr(pipeline, "designed_for", lambda made, changes: {**(changes or {}), "process": {"enable_support": "0", **(changes or {}).get("process", {})}} if made else changes)
    if not pipeline.settings.profiles_dir():             # no Bambu Studio here to check a change against, which Rust can't be told to skip
        monkeypatch.setenv("STUDIO3D_RUST", "0")
        monkeypatch.setattr(pipeline.settings, "build", lambda *a, real=pipeline.settings.build: real(*a[:4]))
    plan = pipeline.prepare(path, "h3c", "PETG", "fast", out=str(tmp_path / "e2"), do_slice=False)
    again = pipeline.prepare(path, "h3c", "PETG", "everyday", out=str(tmp_path / "e2"), into=plan["job"], changes=plan["changes"], do_slice=False)
    on = pipeline.prepare(path, "h3c", "PETG", "everyday", out=str(tmp_path / "e2"), into=plan["job"], changes={"process": {"enable_support": "1"}}, do_slice=False)
    assert plan["asked"]["no_supports"] and again["asked"]["no_supports"] and not hangs(plan) and not hangs(again) and "no_supports" not in on["asked"]
    # without the design to ask, what the first plan said still holds
    pipeline.keep.write_json(str(tmp_path / "e2" / plan["job"] / "plan.json"), plan)
    monkeypatch.setattr(pipeline, "designed_for", lambda made, changes: changes)
    assert not hangs(pipeline.prepare(path, "h3c", "PETG", "everyday", out=str(tmp_path / "e2"), into=plan["job"], changes=plan["changes"], do_slice=False))
    monkeypatch.undo()
    made = pipeline.origin.of(path)
    monkeypatch.setattr(pipeline.settings, "profiles_dir", lambda: "somewhere")
    assert pipeline.designed_for(made, None) == {"process": {"wall_loops": "4", "enable_support": "0"}}
    assert pipeline.designed_for(made, {"process": {"wall_loops": "3"}})["process"]["wall_loops"] == "3"      # the person's own wins


def test_drawers_slide_in():
    p = solids("drawers", drawers=2)
    cab = p["cabinet"].rotate((90, 0, 0))
    b = cab.bounding_box()
    d = p["drawer 1"]
    box = d.bounding_box()
    room = []
    for flip in (0, 180):
        c = S.center(cab.rotate((0, 0, flip)))
        for y in np.arange(-14, 14, 1.0):
            for z in (2.2, 2.5, 3):
                if hit(c, d.translate((0, y, z))) == 0 and (c.bounding_box()[1] - 1 < y + box[4] and y + box[4] < c.bounding_box()[4]):
                    room.append((flip, y, z))
    assert room, (b, box)


@pytest.mark.parametrize("magnets", [False, True])
def test_grid_bin_drops_into_its_base(magnets):
    b = solids("grid_bin", what="bin", columns=2, rows=1, height=3, magnets=magnets)["main"]
    base = solids("grid_bin", what="base", columns=2, rows=1, magnets=magnets)["main"]
    z = base.bounding_box()[5] - 4.65
    assert hit(base, b.translate((0, 0, z + .02))) < .01
    assert S.size(b)[:2] == pytest.approx((83.5, 41.5), abs=.05)
    assert hit(base, b.translate((3, 0, z))) > 1


def test_grid_bins_stack():
    b = solids("grid_bin", columns=1, rows=1, height=3, dividers=1)["main"]
    assert hit(b, b.translate((0, 0, 21.05))) < .1


def test_sword_slides_out_then_catches():
    parts = [x for x in T.build("space_sword", {"segment": 80, "sections": 4})[2].parts if x.name.startswith("blade")]
    blades = [x.solid for x in parts]
    for a, b in zip(blades, blades[1:]):
        assert hit(a, b) == 0
        assert hit(a, b.translate((0, 0, 60))) < .01
        assert hit(a, b.translate((0, 0, 74))) > 1


def test_flexi_pieces_are_loose_but_cannot_come_apart():
    for p in ({"shape": "fish", "joints": 4}, {"shape": "snake", "joints": 8, "length": 180}):
        body = next(x.solid for x in T.build("flexi", {**p, "face": False})[2].parts)
        bits = sorted(body.decompose(), key=lambda q: q.bounding_box()[0])
        assert len(bits) == p["joints"] + 1
        for a, b in zip(bits, bits[1:]):
            for way in ((1, 0, 0), (0, 0, 1), (0, 0, -1)):
                assert max(hit(a, b.translate(tuple(d * w for w in way))) for d in (1, 2, 3)) > .5, way
            assert hit(a, b.translate((.2, 0, 0))) == 0


@pytest.mark.parametrize("seed", [1, 7])
def test_maze_can_be_solved_but_not_pulled_open(seed):
    p = solids("maze_box", inside=22, height=50, level=2, seed=seed, hint=False)
    tube, sleeve = p["maze"], p["sleeve"].rotate((180, 0, 0))
    sleeve = sleeve.translate((0, 0, -sleeve.bounding_box()[2] + 6))              # resting on the grip: closed
    core_d = 22 + 2 * 1.6 + 4
    pin = sleeve ^ S.cyl(core_d + .3, sleeve.bounding_box()[5] - 6 - 3)
    assert 0 < pin.volume() < 60
    turn, lift = 4, 1.5
    top = int(np.ceil((tube.bounding_box()[5] - pin.bounding_box()[2]) / lift)) + 1
    free = lambda a, z: hit(tube, pin.rotate((0, 0, a * turn)).translate((0, 0, z * lift))) < .02
    n = 360 // turn
    start = next(a for a in range(n) if free(a, 0) and hit(tube, sleeve.rotate((0, 0, a * turn))) < .05)
    seen, todo = {(start, 0)}, deque([(start, 0)])
    while todo and max(z for _, z in seen) < top:
        a, z = todo.popleft()
        for q in (((a + 1) % n, z), ((a - 1) % n, z), (a, z + 1), (a, z - 1)):
            if q not in seen and 0 <= q[1] <= top and free(*q):
                seen.add(q)
                todo.append(q)
    assert max(z for _, z in seen) == top, "no way out"
    assert not all(free(start, z) for z in range(top)), "it just pulls open"


def test_split_pieces_add_up_and_fit(fx):
    p = {"model": str(fx / "egg.stl"), "how": "count", "across": 2, "high": 2, "deep": 1, "peg": 5}
    parts = T.build("split_model", p)[2].parts
    egg = S.load_model(str(fx / "egg.stl"))[0]
    pieces = [x.solid for x in parts if x.name.startswith("piece")]
    pegs = [x for x in parts if x.name == "peg"]
    assert len(pieces) == 4 and pegs
    assert egg.volume() * .95 < sum(x.volume() for x in pieces) < egg.volume()
    big = T.build("split_model", {"model": str(fx / "egg.stl"), "tall": 600})[2].parts
    assert len(big) > 4 and all(S.fits(S.size(x.solid), settings.PRINTERS["a1"]["bed"]) for x in big)


def test_qr_sign_matches_the_code():
    zxingcpp = pytest.importorskip("zxingcpp")
    link = "https://example.com/hello"
    parts = T.build("qr_sign", {"link": link, "caption": "", "mount": "flat"})[2].parts
    ink = next(x.solid for x in parts if x.color == "#111111" or "code" in x.name.lower())
    b = ink.bounding_box()
    flat = ink.slice((b[2] + b[5]) / 2)
    x0, y0, x1, y1 = flat.bounds()
    n = 25                                                   # squares across, for a link this long
    s = (x1 - x0) / n
    dark = np.array([[not (flat ^ S.rect(.05, .05).translate((x0 + (c + .5) * s, y1 - (r + .5) * s))).is_empty() for c in range(n)] for r in range(n)])
    picture = np.kron(np.pad(~dark, 4, constant_values=True), np.ones((6, 6))).astype(np.uint8) * 255
    [code] = zxingcpp.read_barcodes(picture)
    assert code.text == link
    # none of the spare information was needed, so no square is wrong (Rust and segno may choose another mask or filler, so they are not compared)
    assert code.extra["UEC"] == 1


# ---- helpful with mistakes

@pytest.mark.parametrize("tool,params,says", [
    ("name_sign", {}, "needed"), ("name_sign", {"text": "Hi", "height": 9999}, "must be from"), ("name_sign", {"txt": "Hi"}, "no setting"),
    ("name_sign", {"text": "Hi", "base_color": "red"}, "color like"), ("nmae_sign", {}, "no tool called"),
    ("magnet", {"image": "/etc/passwd"}, "use a"), ("magnet", {"image": "/nope/x.png"}, "not found"), ("name_sign", {"text": "Hi", "height": "nan"}, "number"),
    ("spacer", {"outside": 10, "hole": 10}, "smaller than the outside")])
def test_mistakes_get_a_plain_answer(tool, params, says):
    with pytest.raises(ValueError, match=says):
        T.build(tool, params)


def test_find_understands_plain_words():
    for q, want in (("a box with a hinged lid", "hinged_box"), ("cookie cutter", "cookie_cutter"), ("wall mount for tools pegboard", "pegboard"),
                    ("photo that glows lithophane", "lithophane"), ("nut and bolt", "bolt"), ("cut my model into pieces", "split_model")):
        assert want in [t["id"] for t in T.find(q)[:3]], (q, [t["id"] for t in T.find(q)[:5]])
    assert len(T.find()) == len(core.every())


# ---- files

def test_make_then_change(tmp_path):
    r = T.make("name_keychain", {"text": "Mia"}, out=str(tmp_path))
    assert r["name"] == "mia-name-keychain"
    for f in ("stl", "3mf", "glb", "preview"):
        assert os.path.getsize(os.path.join(r["dir"], r["files"][f])) > 500
    r2 = T.make(None, {"text": "Leo"}, out=str(tmp_path), change=r["name"])
    assert r2["dir"] == r["dir"] and r2["params"]["text"] == "Leo" and r2["params"]["font"] == r["params"]["font"]
    with pytest.raises(FileNotFoundError):
        T.make(None, {}, out=str(tmp_path), change="../" + r["name"])


def test_color_3mf_keeps_each_part_in_its_filament(tmp_path):
    r = T.make("name_keychain", {"text": "Mia"}, out=str(tmp_path))
    with zipfile.ZipFile(os.path.join(r["dir"], "model.3mf")) as z:
        cfg = z.read("Metadata/model_settings.config").decode()
        assert z.read("3D/3dmodel.model").count(b"<item ") == 1
    assert 'key="extruder" value="1"' in cfg and 'key="extruder" value="2"' in cfg
    m = trimesh.load(os.path.join(r["dir"], "model.3mf"))
    assert m.extents == pytest.approx(r["size_mm"], abs=.1)


def test_print_step_leaves_a_plate_of_pieces_alone(tmp_path):
    r = T.make("lidded_box", {"width": 50}, out=str(tmp_path / "d"))
    (tmp_path / "up").mkdir()
    path = tmp_path / "up" / core.hand_over(r["dir"], str(tmp_path / "up"))
    plan = pipeline.prepare(str(path), out=str(tmp_path / "jobs"), do_slice=False)
    assert plan["size_mm"] == pytest.approx(r["size_mm"], abs=.2) and plan["fins"]["fins"] == 0
    trimesh.creation.box((20, 20, 5)).export(path)                    # another file under the old name is a normal model again
    assert not pipeline.is_laid_out(str(path))


# ---- the app and agents

@pytest.fixture
def app(tmp_path):
    s = App(0, str(tmp_path / "out"), str(tmp_path))
    threading.Thread(target=s.serve_forever, daemon=True).start()

    def req(path, body=None, headers=None, signed_in=True):
        h = {**HOME, "X-Engine-Secret": s.secret, **({"X-Person": "test"} if signed_in else {}), **(headers or {})}
        data = body if body is None or isinstance(body, bytes) else json.dumps(body).encode()
        try:
            with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{s.server_address[1]}{path}", data=data, headers=h), timeout=60) as x:
                return x.status, x.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()
    yield req
    s.shutdown()
    s.server_close()


def test_app_makes_a_model_from_an_uploaded_picture(app, fx, tmp_path):
    assert app("/api/tools", signed_in=False)[0] == 401
    c = json.loads(app("/api/tools")[1])
    assert len(c["tools"]) == len(core.every()) and isinstance(c["tools"][0]["keywords"], list)
    assert app("/api/tools/picture?id=name_sign")[1][:4] == b"RIFF"
    up = json.loads(app("/api/tools/upload", (fx / "cat.png").read_bytes(), {"X-File-Name": "..%2Fcat.png"})[1])["upload"]
    code, body = app("/api/tools/make", {"tool": "charm", "params": {"image": up}, "name": "charm"})
    assert code == 200, body
    assert str(tmp_path) not in body.decode()                         # no paths leave this computer
    r = json.loads(body)
    assert (tmp_path / "out" / "_uploads" / r["upload"]).exists()
    for f in r["files"].values():
        assert app(f"/api/tools/file?name={r['name']}&file={f}")[0] == 200
    for n, f in ((r["name"], "design.json"), (r["name"], "../../_uploads/" + up), ("..", "model.stl"), ("nope", "model.stl")):
        assert app(f"/api/tools/file?name={n}&file={f}")[0] == 404
    assert app("/api/tools/make", {"tool": "charm", "params": {"image": "/etc/x.png"}})[0] == 400
    assert app("/api/tools/upload", b"x", {"X-File-Name": "a.html"})[0] == 400


def test_app_prints_one_piece_and_answers_sums(app):
    r = json.loads(app("/api/tools/make", {"tool": "lidded_box", "params": {"width": 50}})[1])
    up = json.loads(app("/api/tools/piece", {"name": r["name"], "file": r["files"]["pieces"][0]})[1])["upload"]
    assert up.startswith(r["name"])
    assert app("/api/tools/piece", {"name": r["name"], "file": "../../x"})[0] == 400
    r = json.loads(app("/api/tools/make", {"tool": "print_cost", "params": {}})[1])
    assert r["result"]["Cost"].startswith("$")


def test_agents_use_the_tools_and_the_person_sees_the_result(app, tmp_path, monkeypatch):
    from studio3d.app.agents import Call
    from studio3d.app.server import Workspace
    ws = Workspace(str(tmp_path / "out"))
    def use(_name, **inputs):
        return ws.agents.call(_name, inputs, Call(ws, "test"))
    assert "bolt" in use("design_tools", query="nut and bolt")[0]["text"]
    assert '"length"' in use("design_tool_details", id="bolt")[0]["text"]
    text, pic = use("design_make", tool="spacer", params={"outside": 30}, name="foot")
    assert json.loads(text["text"])["size_mm"][0] == 30 and pic["mimeType"] == "image/png"
    again = use("design_make", change="foot", params={"height": 5})[0]
    assert json.loads(again["text"])["size_mm"] == [30, 30, 5]
    with pytest.raises(ValueError, match="smaller"):
        use("design_make", tool="spacer", params={"hole": 20})
    with pytest.raises(ValueError, match="not a path"):
        use("design_make", tool="charm", params={"image": "/etc/x.png"})
    assert [d["id"] for d in json.loads(app("/api/designs")[1])["designs"] if d["id"] == "foot"]
    assert app("/api/designs/picture?id=foot")[1][:4] == b"\x89PNG"
    assert json.loads(app("/api/designs/use", {"id": "foot"})[1]) == {"upload": "foot.stl"}


def test_a_look_writes_only_the_model_to_show(app, tmp_path):
    r = json.loads(app("/api/tools/make", {"tool": "lidded_box", "params": {"width": 50}, "look": True})[1])
    assert "upload" not in r and set(r["files"]) == {"glb", "pieces"} and r["size_mm"]
    assert app(f"/api/tools/file?name={r['name']}&file=model.glb")[0] == 200
    full = json.loads(app("/api/tools/make", {"tool": "lidded_box", "params": {"width": 50}})[1])
    assert full["size_mm"] == r["size_mm"] and full["files"]["pieces"] == r["files"]["pieces"] and full["upload"]


def test_picture_tools_start_with_words_in_the_app_but_never_by_themselves():
    p = next(x for x in T.get("charm").public()["params"] if x["name"] == "text")
    assert p["example"] and not p["default"]
    with pytest.raises(ValueError, match="add a picture"):
        T.build("charm", {})


@pytest.mark.parametrize("font", sorted(S.FONTS))
def test_every_lettering_is_shipped_and_prints(font, app):
    code, body = app(f"/api/tools/font?id={font}")
    assert code == 200 and body[:4] in (b"\0\1\0\0", b"OTTO")
    assert S.text("Zoë & Leo 2026!", 20, font).area() > 50
    assert app("/api/tools/font?id=../../sky")[0] == 404
