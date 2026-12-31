"""The design tools in Rust (rust/tools) make what the Python ones make.

TOOL_SEEDS=100 tries more settings for each tool."""
import json
import os
import tempfile
import wave

import numpy as np
import pytest

from studio3d import native, rust
from studio3d.tools import core
from studio3d.tools import shapes as S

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
    if p.type == "audio":
        return sound(rng)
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


def differs(a, b):
    """What is not the same about two designs."""
    if isinstance(a, str) or isinstance(b, str):
        return a != b and (a, b)
    if (a.notes, a.warnings) != (b.notes, b.warnings):
        return a.notes, a.warnings, b.notes, b.warnings
    if [(x.name, x.color, x.piece) for x in a.parts] != [(x.name, x.color, x.piece) for x in b.parts]:
        return [x.name for x in a.parts], [x.name for x in b.parts]
    for x, y in zip(a.parts, b.parts):
        (v, area), (w, brea) = ((s.solid.volume(), s.solid.surface_area()) for s in (x, y))
        if not np.allclose(x.solid.bounding_box(), y.solid.bounding_box(), atol=.01):
            return x.name, x.solid.bounding_box(), y.solid.bounding_box()
        if abs(v - w) > 3e-4 * v + .01 or abs(area - brea) > 1e-3 * area + .05:
            return x.name, v, w, area, brea
        if (off := (x.solid - y.solid).volume()) > 1e-3 * v + .05:       # the same place, not only the same size
            return x.name, v, off


def read_code(b):
    """What a phone reads."""
    import zxingcpp
    from PIL import Image, ImageDraw
    x0, y0, z0, x1, y1, z1 = b.parts[1].solid.bounding_box()
    im = Image.new("L", (int((x1 - x0) * 10) + 200, int((y1 - y0) * 10) + 200), 255)
    draw = ImageDraw.Draw(im)
    for part in b.parts[1].solid.slice((z0 + z1) / 2).decompose():
        for q in sorted(part.to_polygons(), key=lambda q: -np.ptp(q[:, 0])):
            turns = (q[:, 0] * np.roll(q[:, 1], -1) - q[:, 1] * np.roll(q[:, 0], -1)).sum() > 0
            draw.polygon([(100 + (x - x0) * 10, 100 + (y1 - y) * 10) for x, y in q], fill=0 if turns else 255)
    return [r.text for r in zxingcpp.read_barcodes(im)] or pytest.fail("no phone can read that code")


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
        off = differs(a, b)
        if tool == "qr_sign" and not isinstance(b, str) and off and off[0] == "lettering":
            off = read_code(a) != read_code(b) and "another code"     # the same words can be written in several patterns
        assert not off, (tool, given, off)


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
