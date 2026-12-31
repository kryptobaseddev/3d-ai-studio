"""The design tools in Rust (rust/tools) make what the Python ones make.

TOOL_SEEDS=100 tries more settings for each tool."""
import io
import json
import os
import re
import tempfile
import wave
import zipfile

import numpy as np
import pytest
import trimesh
from PIL import Image, ImageDraw

from studio3d import native, rust
from studio3d.tools import core
from studio3d.tools import shapes as S
from studio3d.tools.shapes import M

SEEDS = int(os.environ.get("TOOL_SEEDS", 6))
WORDS = ["", "EMMA", "Jo & Al", "50% off", "it's|two lines", "Zoë", "pens\\nand ink", "g", "$9.99", "A 🙂"]
IDS = native.module().tool_ids() if native.on() and native.has("tool") else []
pytestmark = pytest.mark.skipif(not (rust.on() and IDS), reason="the Rust part is not here")


def sound(rng):
    path = os.path.join(tempfile.mkdtemp(), "hello.wav")
    wide, channels = int(rng.integers(1, 5)), int(rng.integers(1, 3))
    n = int(rng.integers(150, 5000)) * channels
    a = np.sin(np.arange(n) / 40) * np.linspace(0, .9, n)
    with wave.open(path, "wb") as f:
        f.setparams((channels, wide, 8000, 0, "NONE", ""))
        f.writeframes(b"".join(int(v * 2 ** (8 * wide - 1) + (128 if wide == 1 else 0)).to_bytes(wide, "little", signed=wide > 1) for v in a))
    return path


def picture(rng):
    """Pictures of every kind people have: drawings, photos, clear backgrounds, small and large, turned by the phone."""
    w, h = (int(v) for v in rng.integers(40, [200, 900][rng.integers(2)], 2))
    kind = ["drawing", "clear", "photo", "gray", "few colors", "tiny"][rng.choice(6, p=[.4, .2, .25, .06, .06, .03])]
    if kind == "tiny":
        w = 5
    back = tuple(int(v) for v in rng.integers(170, 256, 3))
    im = Image.new("RGBA", (w, h), back + ((0,) if kind == "clear" else (255,)))
    draw = ImageDraw.Draw(im)
    for _ in range(rng.integers(1, 6)):
        ink = tuple(int(v) for v in rng.integers(0, 256, 3)) + (255,)
        x, y = rng.uniform(.1, .6, 2) * (w, h)
        a, b = rng.uniform(.1, .4, 2) * (w, h)
        [draw.ellipse, draw.rectangle][rng.integers(2)]((x, y, x + a, y + b), fill=ink)
    if kind == "photo":
        y, x = np.mgrid[:h, :w]
        soft = [128 + 60 * np.sin(x / rng.uniform(20, 90) + c) + 60 * np.cos(y / rng.uniform(20, 90) - c) for c in range(3)]
        im = Image.fromarray(np.clip(np.dstack(soft) + rng.normal(0, 4, (h, w, 3)), 0, 255).astype(np.uint8))
    im = {"gray": lambda: im.convert("L"), "few colors": lambda: im.convert("P")}.get(kind, lambda: im)()
    path = os.path.join(tempfile.mkdtemp(), "it" + [".png", ".bmp"][int(kind in ("photo", "drawing") and rng.random() < .3)])
    turned = Image.Exif()
    turned[274] = int(rng.integers(1, 9))
    if path.endswith("p"):
        im = im.convert("RGB")
    im.save(path, **({} if path.endswith("p") else {"exif": turned}))
    return path


DRAWINGS = [
    '<rect x="2" y="3" width="40" height="20" rx="4" fill="red"/><circle cx="30" cy="20" r="9" fill="#00f"/>',
    '<g transform="translate(5 5) rotate(20) scale(2,1.5)" style="fill: rgb(10, 20,30); stroke:#0a0; stroke-width:1.5px"><path d="M0 0h10v10H0z M2 2l6 0 0 6-6 0Z" fill-rule="evenodd"/><line x1="0" y1="20" x2="30" y2="25"/></g>',
    '<path d="M10,30 A20,20 0,0,1 50,30 A20,20 0,0,1 90,30 Q90,60 50,90 Q10,60 10,30 z" fill="tomato"/><path d="M20 20c5-5 10-5 15 0s10 5 15 0t9 3 T70 20l0 9z" fill="hsl(200, 50%, 40%)"/>',
    '<path d="m5 5 a3 3 0 015 5 l-9 1e0.5.5z" stroke="black" fill="none"/><polygon points="0,0 10,0 5,9" transform="matrix(1 .2 -.1 1 3 4) skewX(10)"/><polyline points="1 1 20 30 40 2" fill="none" stroke="gold"/>',
    '<defs><rect width="9" height="9"/></defs><g display="none"><circle r="5"/></g><ellipse cx="5" cy="5" rx="9" ry="4"/><rect width="5" height="5" fill="url(#x)" x="20"/>',
    '<text x="3" y="3">hi</text>', '<rect width="5"',
]


def drawing(rng):
    path = os.path.join(tempfile.mkdtemp(), "it.svg")
    with open(path, "w") as f:
        f.write(f'<?xml version="1.0"?><!DOCTYPE svg><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 99 99">{DRAWINGS[rng.integers(len(DRAWINGS))]}</svg>')
    return path


def solid(rng):
    """Models people bring in, some of them hollow, thin, tilted or in two bodies."""
    ball, box, cyl = S.ball, S.box, S.cyl
    r = lambda lo, hi: float(rng.uniform(lo, hi))
    kind = rng.integers(7)
    if kind == 0:
        m = S.join(ball(40, 48).scale((1, r(.7, 1.2), 1.2)).translate((0, 0, 50)), cyl(r(18, 30), 40), box(r(45, 70), 30, 12, 5))
    elif kind == 1:
        m = box(r(20, 90), r(20, 60), r(8, 50), r(0, 9)).rotate((0, 0, r(0, 40)))
    elif kind == 2:
        m = cyl(80, 90) - cyl(r(66, 75), 90, z=3)
    elif kind == 3:
        m = S.join(box(r(80, 160), 22, r(9, 16), 8), ball(r(20, 30)).translate((r(-40, 40), 0, 8)))
    elif kind == 4:
        m = M.sphere(30, 40).refine_to_length(4).warp(lambda q: (q[0] * (1 + .2 * np.sin(q[2] / 7)), q[1] * (1 + .1 * np.sin(q[0] / 5)), q[2] * 1.3))
    elif kind == 5:
        m = S.join(box(30, 30, 40, 3), box(20, 12, 25).translate((45, r(-9, 9), 0)))
    else:
        m = cyl(r(30, 60), r(40, 80), r(5, 30)).rotate((r(-20, 20), r(-20, 20), 0))
    k = float(rng.choice([1, 1, 1, 1, .4, 4]))
    path = os.path.join(tempfile.mkdtemp(), "it" + [".stl", ".ply"][rng.integers(2)])
    S.to_trimesh(m.scale((k, k, k)).translate((r(-50, 50), 7, r(-3, 3)))).export(path)
    return path


PAINT = ["4", "8", "0C", "1C", "4882", "8044423", "80882", "", "0"]


def painted(rng):
    """A 3MF with colors on it, painted in a slicer or given to its triangles by a drawing program."""
    m = trimesh.creation.icosphere(subdivisions=2, radius=15) if rng.random() < .5 else trimesh.creation.box((30, 20, 15)).subdivide().subdivide()
    way, objects = rng.integers(3), rng.integers(1, 3)
    marks = lambda i, c: "" if c[2] < rng.uniform(-3, 5) or way == 2 else f' paint_color="{PAINT[int(c[0] > 2) * 2 + int(c[1] > 0) + int(rng.integers(6) == 0) * 4]}"' if way == 0 else f' pid="5" p1="{int(c[0] > 0) + 1}"'
    bodies = "".join(f'<object id="{o + 1}" type="model"{' pid="5" pindex="0"' if way == 1 else ""}><mesh><vertices>{"".join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in m.vertices)}</vertices><triangles>'
                     + "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"{marks(i, m.triangles_center[i])}/>' for i, (a, b, c) in enumerate(m.faces)) + "</triangles></mesh></object>" for o in range(objects))
    path = os.path.join(tempfile.mkdtemp(), "it.3mf")
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("3D/3dmodel.model", '<?xml version="1.0"?><model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02"><resources>'
                   f'<m:colorgroup id="5"><m:color color="#FF0000FF"/><m:color color="#00ff00"/><m:color color="#0000FF"/></m:colorgroup>{bodies}</resources><build/></model>')
        if rng.random() < .6:
            z.writestr("Metadata/project_settings.config", '{"filament_colour": ["#ABCDEF", "#112233FF", "red"]}')
            z.writestr("Metadata/model_settings.config", '<config><object id="1"><metadata key="extruder" value="2"/></object></config>')
    return path


def items(rng):
    r = lambda lo, hi: round(float(rng.uniform(lo, hi)), 1)
    out = []
    for _ in range(rng.integers(1, 4)):
        x = {"side": ["front", "back", "left", "right", "top", "bottom"][rng.integers(6)], "across": r(-8, 8), "up": r(-8, 8), "size": r(4, 14), "depth": r(.3, 2), "turn": r(-90, 90) * int(rng.integers(2)),
             "style": ["raised", "cut", "level"][rng.integers(3)], "color": ["#023047", "#8ecae6"][rng.integers(2)]}
        if rng.random() < .6:
            x |= {"text": ["Hi", "Mia|7", "it's"][rng.integers(3)], "font": ["bold", "script", "slab"][rng.integers(2)]}
        else:
            x |= {"picture": [picture, drawing][rng.integers(2)](rng), "look": ["dark", "shape", "relief"][rng.integers(3)], "invert": bool(rng.integers(2))}
        out.append(x)
    return out


FILES = {"model": solid, "items": items, "audio": sound, "image": picture, "svg": drawing, "logo": lambda rng: [picture, drawing][rng.integers(2)](rng)}


def some(rng, p):
    """A setting as a person might give it; often left alone."""
    if rng.random() < .35 and not p.required:
        return None
    if p.type in ("number", "integer"):
        near = rng.random() < .7 and isinstance(p.default, (int, float))
        lo, hi = (max(p.min, p.default * .6), min(p.max, p.default * 1.7 + 1)) if near else (p.min, p.max)
        v = lo + (hi - lo) * rng.random()
        return int(round(v)) if p.type == "integer" else float(np.clip(round(v, int(rng.integers(0, 3))), p.min, p.max))
    if p.type == "bool":
        return bool(rng.random() < .5)
    if p.type == "choice":
        return p.choices[rng.integers(len(p.choices))]["value"]
    if p.type == "list":
        return [float(rng.integers(1, 5)) for _ in range(rng.integers(0, 5))]
    if p.label == "Painted 3MF":
        return painted(rng)
    if p.type in FILES:
        return FILES[p.type](rng)
    if p.type == "text":
        if p.name in ("date", "time"):
            return {"date": ["2026-6-1", "1999-12-31", "2024-02-29", "2025-02-29", "soon"], "time": ["9:05", "23:59", "", "24:00"]}[p.name][rng.integers(4)]
        return WORDS[rng.integers(len(WORDS))][:int(p.max)]
    return p.default


def made(tool, given):
    try:
        return core.build(tool, given)[2]
    except ValueError as e:
        return str(e)


HOLLOW = {"hollow_model": .05, "make_wearable": .1}                # about a tenth of the grid


def differs(a, b, rough=1, skin=0):
    """What is not the same about two designs. An outline taken from a picture may start at another dot, so those are compared a little
    less strictly. The room inside a model is found on a grid, so its walls may be ``skin`` mm off."""
    if isinstance(a, str) and isinstance(b, str) and "SVG could not be read" in a:
        return b.split("(")[0] != a.split("(")[0] and (a, b)             # each reader has its own words for what is wrong
    if isinstance(a, str) or isinstance(b, str):
        return a != b and (a, b)
    said = [" ".join(x.notes + x.warnings) for x in (a, b)]
    near = r"\d+(?=% (?:of the lett|less plas)| cm around)" if rough + skin > 1 else "(?!)"
    if len({re.sub(near, "", t) for t in said}) > 1 or any(abs(int(x) - int(y)) > (5 if skin else 2) for x, y in zip(*(re.findall(near, t) for t in said))):
        return a.notes, a.warnings, b.notes, b.warnings
    if [(x.name, x.color, x.piece) for x in a.parts] != [(x.name, x.color, x.piece) for x in b.parts]:
        return [x.name for x in a.parts], [x.name for x in b.parts]
    if a.laid != b.laid or [(x.name, x.color) for x in a.show or []] != [(x.name, x.color) for x in b.show or []]:
        return "laid out or shown another way"
    if "hangs past" in said[0]:                                       # past the edge the nearest corner counts, and each has its own corners
        rough *= 20
    for x, y in zip([*a.parts, *(a.show or [])], [*b.parts, *(b.show or [])]):
        (v, area), (w, brea) = ((s.solid.volume(), s.solid.surface_area()) for s in (x, y))
        if not np.allclose(x.solid.bounding_box(), y.solid.bounding_box(), atol=.01 if rough + skin == 1 else max(.05, 5e-4 * max(S.size(x.solid)), rough / 200, 3 * skin)):
            return x.name, x.solid.bounding_box(), y.solid.bounding_box()
        if abs(v - w) > 3e-4 * rough * v + .01 + skin * area or abs(area - brea) > (.08 if skin else 1e-3 * rough) * area + .05:
            return x.name, v, w, area, brea
        if rough < 20 and (off := (x.solid - y.solid).volume()) > 1e-3 * rough * v + .05 + skin * area:       # the same place, not only the same size
            return x.name, v, off


CODES = {"qr_sign": "lettering", "song_plaque": "code"}


def read_code(b, name):
    """What a phone reads."""
    import zxingcpp
    code = next(x.solid for x in b.parts if x.name == name)
    b.parts = [x for x in b.parts if x.name != name]
    x0, y0, z0, x1, y1, z1 = code.bounding_box()
    im = Image.new("L", (int((x1 - x0) * 10) + 200, int((y1 - y0) * 10) + 200), 255)
    draw = ImageDraw.Draw(im)
    for part in code.slice((z0 + z1) / 2).decompose():
        for q in sorted(part.to_polygons(), key=lambda q: -np.ptp(q[:, 0])):
            turns = (q[:, 0] * np.roll(q[:, 1], -1) - q[:, 1] * np.roll(q[:, 0], -1)).sum() > 0
            draw.polygon([(100 + (x - x0) * 10, 100 + (y1 - y) * 10) for x, y in q], fill=0 if turns else 255)
    return [r.text for r in zxingcpp.read_barcodes(im)] or pytest.fail("no phone can read that code")


ANSWERS = native.module().answer_ids() if native.on() and native.has("answer") else []


@pytest.mark.parametrize("tool", ANSWERS)
def test_same_answer(tool, monkeypatch):
    rng = np.random.default_rng(3)
    for _ in range(SEEDS * 10):
        given = {p.name: v for p in core.TOOLS[tool].params if (v := some(rng, p)) is not None}
        a, b = in_python(monkeypatch, tool, given), made(tool, given)
        if isinstance(b, dict) and "photo" in b:                          # the file is a little lossy
            a, b = dict(a), dict(b)
            x, y = np.asarray(a.pop("photo"), float), np.asarray(Image.open(io.BytesIO(b.pop("photo"))), float)
            assert x.shape == y.shape and np.abs(x - y).mean() < 1 and np.abs(x - y).max() < 60, given
        assert a == b, given


def in_python(monkeypatch, tool, given):
    with monkeypatch.context() as m:
        m.setenv("STUDIO3D_RUST", "0")
        return made(tool, given)


@pytest.mark.parametrize("tool", IDS)
def test_same_design(tool, monkeypatch):
    rng = np.random.default_rng(sum(map(ord, tool)))
    params = core.TOOLS[tool].params
    for i in range(SEEDS):
        if i:
            given = {p.name: v for p in params if (v := some(rng, p)) is not None}
        else:
            given = {p.name: p.example or p.default if p.type == "text" else some(rng, p) for p in params if p.required}
        a, b = in_python(monkeypatch, tool, given), made(tool, given)
        off = differs(a, b, rough=5 if any(p.type in ("image", "svg", "logo", "items") for p in params) else 1, skin=HOLLOW.get(tool, 0))
        if off and off[0] == CODES.get(tool):                            # the same words can be written in several patterns
            off = read_code(a, CODES[tool]) != read_code(b, CODES[tool]) and "another code" or differs(a, b, rough=5)
        assert not off, (tool, given, off)


@pytest.mark.parametrize("name,how", [("a.jpg", {"quality": 90}), ("b.jpg", {"quality": 60, "progressive": True, "subsampling": 2}), ("c.webp", {}), ("d.webp", {"lossless": True}),
                                      ("e.png", {}), ("f.png", "P"), ("g.png", "LA"), ("h.png", "1"), ("i.jpg", "L"), ("j.jpg", "CMYK"), ("k.png", "I;16")])
def test_same_photo(name, how, tmp_path, monkeypatch):
    """Every kind of picture file. JPEG readers round a little differently, which must not show."""
    y, x = np.mgrid[:360, :520]
    a = np.clip(np.dstack([127 + 120 * np.sin(x / 40 + c) * np.cos(y / (30 + 9 * c)) for c in range(3)]), 0, 255).astype(np.uint8)
    im = Image.fromarray(a)
    ImageDraw.Draw(im).ellipse((150, 90, 330, 280), fill=(250, 240, 30))
    if how == "I;16":
        im = Image.fromarray(np.asarray(im.convert("L")).astype(np.uint16) * 257)
    elif isinstance(how, str):
        im = im.convert(how)
    im.save(tmp_path / name, **(how if isinstance(how, dict) else {}))
    for look in ("relief", "layers"):
        given = {"image": str(tmp_path / name), "look": look, "colors": 3}
        a, b = in_python(monkeypatch, "picture_to_model", given), made("picture_to_model", given)
        if look == "layers":                                                 # the colors may be one step off
            assert [p.name for p in a.parts] == [p.name for p in b.parts]
        for p, q in zip(a.parts, b.parts):
            assert (p.solid - q.solid).volume() + (q.solid - p.solid).volume() < .01 * p.solid.volume(), look


def test_only_specks(tmp_path, monkeypatch):
    """A picture so small that every piece is a speck is no reason to stop."""
    im = Image.new("RGB", (200, 200), "white")
    ImageDraw.Draw(im).rectangle((20, 20, 60, 25), fill="black")
    im.save(tmp_path / "a.png")
    given = {"image": str(tmp_path / "a.png"), "size": 20, "look": "silhouette", "outline": "circle"}
    a, b = in_python(monkeypatch, "picture_keychain", given), made("picture_keychain", given)
    assert not isinstance(a, str) and not differs(a, b)


@pytest.mark.parametrize("font", sorted(S.FONTS))
def test_same_letters(font):
    """Every lettering style, every plain letter. Compared as they are: a wall round them is all or nothing where two letters just touch."""
    given = {p.name: p.read(None) for p in core.TOOLS["tray"].params}
    for text in ("ABCDEFGHIJKLM|NOPQRSTUVWXYZ|0123456789", "abcdefghijklm|nopqrstuvwxyz|&.,!?-'()$%", "Zoë|AVA To fi"):
        given.update(text=text, font=font, width=320, height=250)
        parts, *_ = native.ask("tool", "tray", json.dumps(given), S.DATA)
        want = S.center(S.ext(S.text(text, 18, font, max_w=256, max_h=245), .8))
        got = S.center(S.solid_from(*parts[1][3:]).rotate((-90, 0, 0)))
        off = (want - got).volume() + (got - want).volume()
        assert off < 1e-3 * want.volume(), text


def test_missing_letters(monkeypatch):
    """Something the lettering can't write is said, not printed as a box."""
    for on in ("0", "1"):
        monkeypatch.setenv("STUDIO3D_RUST", on)
        with pytest.raises(ValueError, match="no shape for some characters in 'A 🙂'"):
            core.build("tray", {"text": "A 🙂"})


def test_a_template_of_a_tool_runs_in_rust_too(monkeypatch):
    from studio3d.templates import as_tool
    monkeypatch.setattr(core.TOOLS["tray"], "fn", lambda p: pytest.fail("that was Python"))
    t = as_tool({"id": "mine", "name": "Mine", "group": "home", "base": "tray", "values": {"text": "Hi"}}, "")
    assert t.fn(core.Settings(core.read_params(t, {}))).parts
