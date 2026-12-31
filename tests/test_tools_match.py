"""The design tools in Rust (rust/tools) make what the Python ones make.

TOOL_SEEDS=100 tries more settings for each tool."""
import json
import os

import numpy as np
import pytest

from studio3d import native, rust
from studio3d.tools import core
from studio3d.tools import shapes as S

SEEDS = int(os.environ.get("TOOL_SEEDS", 6))
WORDS = ["", "EMMA", "Jo & Al", "50% off", "it's|two lines", "Zoë", "pens\\nand ink", "g", "$9.99", "A 🙂"]
IDS = native.module().tool_ids() if native.on() and native.has("tool") else []
pytestmark = pytest.mark.skipif(not (rust.on() and IDS), reason="the Rust part is not here")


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
    if p.type == "text":
        return WORDS[rng.integers(len(WORDS))][:int(p.max)]
    return p.default


def made(tool, given):
    try:
        return core.build(tool, given)[2]
    except ValueError as e:
        return str(e)


@pytest.mark.parametrize("tool", IDS)
def test_same_design(tool, monkeypatch):
    rng = np.random.default_rng(sum(map(ord, tool)))
    for i in range(SEEDS):
        given = {p.name: v for p in core.TOOLS[tool].params if i and (v := some(rng, p)) is not None}
        if not i:
            given = {p.name: "EMMA" for p in core.TOOLS[tool].params if p.required}
        monkeypatch.setenv("STUDIO3D_RUST", "0")
        a = made(tool, given)
        monkeypatch.delenv("STUDIO3D_RUST")
        b = made(tool, given)
        if isinstance(a, str) or isinstance(b, str):
            assert a == b, given
            continue
        assert (a.notes, a.warnings) == (b.notes, b.warnings), given
        assert [(x.name, x.color, x.piece) for x in a.parts] == [(x.name, x.color, x.piece) for x in b.parts], given
        for x, y in zip(a.parts, b.parts):
            v, area = x.solid.volume(), x.solid.surface_area()
            about = (tool, x.name, given)
            assert np.allclose(x.solid.bounding_box(), y.solid.bounding_box(), atol=.01), about
            assert abs(v - y.solid.volume()) <= 1e-4 * v + .01, (*about, v, y.solid.volume())
            assert abs(area - y.solid.surface_area()) <= 1e-3 * area + .05, (*about, area, y.solid.surface_area())
            # the same place, not only the same size
            assert (x.solid - y.solid).volume() <= 1e-3 * v + .05, about


@pytest.mark.parametrize("font", sorted(S.FONTS))
def test_same_letters(font):
    """Every lettering style, every plain letter. Compared as they are: a wall round them is all or nothing where two letters just touch."""
    given = {p.name: p.read(None) for p in core.TOOLS["tray"].params}
    for text in ("ABCDEFGHIJKLM|NOPQRSTUVWXYZ|0123456789", "abcdefghijklm|nopqrstuvwxyz|&.,!?-'()$%", "Zoë|AVA To fi"):
        given.update(text=text, font=font, width=320, height=250)
        parts, *_ = native.ask("tool", "tray", json.dumps(given), S.FONT_DIR)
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
