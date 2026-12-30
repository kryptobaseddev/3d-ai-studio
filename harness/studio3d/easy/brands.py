"""What each maker says about printing its filament, and how that becomes settings.

A filament is named in words, brand first: "SUNLU PETG", "ELEGOO PLA PRO", "Bambu PLA Palette". Bambu's own have an exact profile in
Bambu Studio, so those are used as they are. SUNLU and ELEGOO come from data/filament_lines.json (scripts/filament_lines.py).
"""
from __future__ import annotations

import functools
import json
import os
import re

_DATA = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "filament_lines.json")
# stock profiles that behave differently from plain PLA or PETG, on both printers
_KIN = (("silk", "PLA", "Generic PLA Silk"), ("high speed", "PLA", "Generic PLA High Speed"), ("rapid", "PLA", "Generic PLA High Speed"))
_GRITTY = ("glow", "luminous", "sparkle", "twinkling", "galaxy", "metal", "wood", "marble")


@functools.cache
def table() -> list[dict]:
    with open(_DATA, encoding="utf-8") as f:
        return json.load(f)


def _words(s) -> str:
    s = re.sub(r"\bplus\b", "+", str(s or "").lower().replace("bambu lab", "bambu"))
    return " ".join(re.findall(r"[a-z]+|\d+(?:\.\d+)?|\+", s))


def lines(brand: str) -> list[str]:
    return [x["line"] for x in table() if _words(x["brand"]) == _words(brand)]


def facts(brand: str | None, line: str | None, material: str) -> dict | None:
    return find(f"{brand or ''} {line or ''}", material)


def find(name: str | None, material: str) -> dict | None:
    """The maker's numbers for a filament. A brand alone means its plain PLA, PETG and so on."""
    if m := _SPOOL.search(name or ""):
        return _from_box(name[:m.start()], material, int(m[1]))
    want = _words(name)
    mine = [x for x in table() if x["material"] == material.upper() and want.split(" ")[:1] == [_words(x["brand"])]]
    rest = set(want.split(" ")[1:])
    full = [x for x in mine if set(_words(x["line"]).split(" ")) == rest]
    plain = [x for x in mine if _words(x["line"]) == _words(material)]
    return (full or (plain if rest <= set(_words(material).split(" ")) else None) or [None])[0]


_SPOOL = re.compile(r", spool (\d+)$")


def _from_box(name: str, material: str, spool: int) -> dict | None:
    """What a person typed off the box wins over the table, part by part."""
    from ..spools import store
    base = find(name, material)
    try:
        label = store.get(spool).get("label") or {}
    except ValueError:
        return base
    steps = [{"speed": s.get("speed"), "c": s["c"]} for s in label.get("nozzle") or [] if _pair(s.get("c")) and (not s.get("speed") or _pair(s["speed"]))]
    if len(steps) > 1 and not all(s["speed"] for s in steps):
        steps = [{"speed": None, "c": [min(s["c"][0] for s in steps), max(s["c"][1] for s in steps)]}]
    if not base and not steps:
        return None
    brand, _, line = name.partition(" ")
    out = dict(base or {"brand": brand, "line": line or material, "material": material.upper(), "bed_c": None, "dry": None})
    if steps:
        out["nozzle"] = sorted(steps, key=lambda s: s["speed"] or [0])
    if _pair(label.get("bed_c")):
        out["bed_c"] = label["bed_c"]
    if (label.get("dry") or {}).get("temp_c"):
        out["dry"] = {"temp_c": label["dry"]["temp_c"], "hours": label["dry"].get("hours")}
    return {**out, "source": "the label on the spool"}


def _pair(v) -> bool:
    return isinstance(v, (list, tuple)) and len(v) == 2 and all(isinstance(x, (int, float)) for x in v) and 0 < v[0] <= v[1] <= 1000


def _tagged(tag: str, name: str) -> str | None:
    m = re.fullmatch(rf"(.+?) @BBL {re.escape(tag)}( 0\.4 nozzle)?", name)
    return m[1] if m else None


@functools.cache
def _stock(base: str, tag: str) -> dict:
    """Bambu's own filaments with a profile for this printer: words -> profile name. The one made for a 0.4 nozzle wins."""
    out: dict = {}
    for f in sorted(os.listdir(os.path.join(base, "filament")), key=lambda f: "0.4 nozzle" in f):
        n = _tagged(tag, f.removesuffix(".json"))
        if n and n.startswith("Bambu ") and "Support" not in n:
            out[_words(n)] = f.removesuffix(".json")
    return out


@functools.cache
def _ids(base: str, tag: str) -> dict:
    from .settings import flatten
    out = {}
    for prof in _stock(base, tag).values():
        try:
            out[flatten(base, "filament", prof).get("filament_id")] = _tagged(tag, prof)
        except OSError:
            continue
    return out


def bambu_profile(tag: str, name: str | None, material: str) -> str | None:
    from .settings import profiles_dir
    base = profiles_dir()
    words = _words(name)
    if not base or not words.startswith("bambu"):
        return None
    got = _stock(base, tag)
    return got.get(words) or (got.get(f"bambu {_words(material)}") or got.get(f"bambu {_words(material)} basic") if words == "bambu" else None)


def kin(material: str, line: str) -> str | None:
    low = line.lower()
    return next((parent for word, m, parent in _KIN if word in low and m == material), None)


def gritty(line: str) -> bool:
    return any(w in line.lower() for w in _GRITTY)


def nozzle_c(f: dict, speed: float, usual: float) -> int:
    """The temperature for a speed. Without speeds from the maker, the usual one, kept inside the maker's range."""
    steps = f["nozzle"]
    if steps[0]["speed"] is None:
        lo, hi = steps[0]["c"]
        return round(min(max(usual, lo), hi))
    s = next((s for s in steps if speed <= s["speed"][1]), steps[-1])
    (a, b), (lo, hi) = s["speed"], s["c"]
    return round(lo + (hi - lo) * min(max((speed - a) / (b - a), 0), 1))


def in_slot(tag: str, slot: dict, spool: dict | None = None) -> str | None:
    """The filament in a printer's slot, in words, from our own spool list first and then from what the printer read."""
    from .settings import profiles_dir
    base = profiles_dir()
    material = slot.get("material") or ""
    if spool and (n := bambu_profile(tag, f"{spool.get('brand')} {spool.get('line') or ''}", material)):
        return n.split(" @")[0]                              # Bambu's own profile is better than the range on its box
    if spool and spool.get("brand") and (spool.get("label") or {}).get("nozzle"):
        return f"{spool['brand']} {spool.get('line') or material}, spool {spool['id']}"
    if spool and spool.get("brand"):
        brand, line = str(spool["brand"]), str(spool.get("line") or "")
        if base and (n := _ids(base, tag).get(spool.get("bambu_id"))):
            return n
        for text in (f"{brand} {line}" if line else "", line, f"{brand} {material}"):
            if text and (find(text, material) or bambu_profile(tag, text, material)):
                return text.strip()
        return f"{brand} {line or material}".strip()
    if base and not spool and (n := _ids(base, tag).get(slot.get("filament_id"))):
        return n
    return None


def same(a: str, b: str) -> bool:
    """Whether two names mean the same filament. Which spool of it doesn't matter."""
    return a.split(", spool ")[0].casefold() == b.split(", spool ")[0].casefold()


def on_printer(name: str, model: str, slots: list[dict]) -> list[dict]:
    """Add `filament` to each slot we can name. Spools a person has not confirmed don't count."""
    from ..spools import store
    from .settings import PRINTERS
    tag = PRINTERS[model]["tag"]
    with store.db() as c:
        sure = {r["slot"]: r["spool_id"] for r in c.execute("SELECT slot, spool_id FROM slots WHERE printer=? AND sure=1", (name,))}
    out = []
    for s in slots:
        ref = sure.get(f"ext:{s['unit']}" if s["unit"] >= 254 else f"{s['unit']}:{s['slot']}")
        out.append({**s, "filament": in_slot(tag, s, store.get(ref) if ref else None) if s.get("loaded") else None})
    return out
