"""What people and agents fill in is read the same by Rust (rust/tools/src/forms.rs) as by Python."""
import json
import os

import numpy as np
import pytest

from studio3d import native, rust
from studio3d.tools import core, onto

pytestmark = pytest.mark.skipif(not (rust.on() and native.has("read_params")), reason="the Rust part is not here")

ODD = [None, "", 0, 1, -1, 3, 2.5, 12.0, 1e9, "3", " 4.5 ", "4,5", "abc", "it's", 'a"b\'c', "x\ny", True, False, "yes", "NO", "maybe", [], [1, 2], ["1", 2.5], [1, "x"], "1, 2; 3", {}, {"a": 1},
       "#FFaa00", "#ffff", "front", "bold", "raised", "A" * 61, "A" * 250, "inf", "nan", "1e3", "~/nothing.png", "/nowhere/a.stl", "Zoë 🙂"]


def answers(monkeypatch, do):
    out = []
    for on in ("0", "1"):
        monkeypatch.setenv("STUDIO3D_RUST", on)
        try:
            out.append(do())
        except ValueError as e:
            out.append(str(e))
    return out


@pytest.mark.parametrize("tool", sorted(core.TOOLS))
def test_same_settings(tool, monkeypatch):
    rng = np.random.default_rng(sum(map(ord, tool)))
    t = core.TOOLS[tool]
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    for p in t.params:                                  # each setting by itself, with everything
        alone = core.Tool("x", "It", "home", "", [p], None)
        for v in ODD:
            a, b = answers(monkeypatch, lambda: core.read_params(alone, {p.name: v}))
            assert a == b and json.dumps(a) == json.dumps(b), (p, v)
        filled = core.Tool("x", "It", "home", "", [core.replace(p, filled=True)], None)
        a, b = answers(monkeypatch, lambda: core.read_params(filled, {}))
        assert a == b, p
    for _ in range(20):
        given = {k: ODD[rng.integers(len(ODD))] for k in rng.choice([p.name for p in t.params] + ["what", "zz"], 3)}
        a, b = answers(monkeypatch, lambda: core.read_params(t, given))
        assert a == b, given


def test_same_items(tmp_path, monkeypatch):
    (tmp_path / "a.png").write_bytes(b"x")
    (tmp_path / "b.SVG").write_bytes(b"x")
    rng = np.random.default_rng(3)
    values = {"text": ["Hi", "|", "a|b", "", 7, "A" * 201], "picture": [str(tmp_path / "a.png"), str(tmp_path / "b.SVG"), "c.gif", None, "/no.png"], "side": ["top", "up"], "across": [3, "4", 9999], "up": [1, None],
              "at": [[1, 2, 3], [1, 2], ["1", 2, 3], "abc", None, [1, 2, 1e5]], "out": [[0, 0, 1], [0, 0, 0], None], "size": [5, .1, "x"], "depth": [1, 99], "turn": [90, -400], "style": ["cut", "level", "no"],
              "color": ["#ABCDEF", "red"], "font": ["script", "x"], "look": ["relief", "shape", "dark", "x"], "invert": [True, 0, ""], "bogus": [1, 0, None, False]}
    good = 0
    for _ in range(3000):
        x = {k: values[k][min(int(rng.exponential(.7)), len(values[k]) - 1)] for k in rng.choice(list(values), rng.integers(1, 7), replace=False)}
        said = answers(monkeypatch, lambda: onto.read([x]) if os.environ["STUDIO3D_RUST"] == "0" else [json.loads(native.module().read_item(json.dumps(x), "Item 1"))])
        assert said[0] == said[1], x
        good += isinstance(said[0], list)
    assert good > 300
