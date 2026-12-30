"""What SUNLU, ELEGOO and Bambu Lab sell: lines, named colours, spool weights and the codes on the box. See README.md."""
from __future__ import annotations

import io
import json
import os
import re
from functools import lru_cache

from ...profiles import config_dir
from ..rust import either

HERE = os.path.dirname(os.path.abspath(__file__))
FILES = ("sunlu.json", "elegoo.json", "bambu-lab.json", "fixes.json")
FINISHES = ("standard", "matte", "silk", "metallic", "sparkle", "marble", "wood", "glow", "clear", "split", "gradient")
MAX_PHOTO = 25_000_000


def key(s) -> str:
    return re.sub(r"[^a-z0-9+]", "", str(s or "").lower().replace("grey", "gray"))


def code_key(s) -> str:
    """How a code is compared: a 12-digit UPC is the same as the 13-digit EAN with a 0 in front."""
    s = re.sub(r"[^A-Z0-9]", "", str(s or "").upper())
    return s.lstrip("0") if s.isdigit() else s


def _mine() -> str:
    return os.path.join(config_dir(), "filament-catalog.json")


def _stamp(p: str) -> float:
    try:
        return os.path.getmtime(p)
    except OSError:
        return 0


def brands() -> dict[str, dict]:
    """{brand key: {brand, lines: {line key: {line, material, finish, empty_g, colors: {colour key: {...}}}}}}"""
    mine = _mine()
    return _load(tuple((p, _stamp(p)) for p in [*(os.path.join(HERE, f) for f in FILES), mine]))


@lru_cache(maxsize=2)
def _load(files) -> dict:
    out: dict = {}
    for path, stamp in files:
        if not stamp:
            continue
        with open(path, encoding="utf-8") as f:
            try:
                d = json.load(f)
            except ValueError as e:
                raise ValueError(f"the filament catalog file {os.path.basename(path)} is not valid JSON: {e}") from None
        for b in d if isinstance(d, list) else [d]:
            B = out.setdefault(key(b["brand"]), {"brand": b["brand"], "lines": {}})
            for x in b["lines"]:
                L = B["lines"].setdefault(key(x["line"]), {"material": re.split(r"[ +]", x["line"])[0].upper(), "finish": "standard", "empty_g": None, "colors": {}})
                L.update({k: v for k, v in x.items() if k != "colors"})
                for c in x.get("colors", []):
                    if c.get("drop"):
                        L["colors"].pop(key(c["name"]), None)
                        continue
                    C = L["colors"].setdefault(key(c["name"]), {"hex": ["#808080"], "codes": {}})
                    C.update({**c, "codes": {**C["codes"], **c.get("codes", {})}})
    return out


def facts(brand, line, material) -> dict | None:
    """Temperatures and drying for a line. easy.brands owns those numbers."""
    try:
        from ...easy.brands import facts as f
    except ImportError:
        return None
    return f(brand, line, material) or None


@either
def public() -> dict:
    """The whole catalog for the form."""
    return {"finishes": FINISHES, "brands": [{"brand": B["brand"], "lines": [
        {"line": L["line"], "material": L["material"], "finish": L["finish"], "empty_g": L["empty_g"],
         "print": facts(B["brand"], L["line"], L["material"]),
         "colors": [{"name": c["name"], "hex": c["hex"], "finish": c.get("finish", L["finish"]), "old": bool(c.get("old"))} for c in L["colors"].values()]}
        for L in B["lines"].values()]} for B in brands().values()]}


def _entry(B, L, c, grams=1000) -> dict:
    return {"brand": B["brand"], "line": L["line"], "material": L["material"], "name": c["name"], "color": c["hex"][0],
            "more_colors": c["hex"][1:], "finish": c.get("finish", L["finish"]), "net_g": grams, "empty_g": L["empty_g"]}


def line(brand, name) -> dict | None:
    return (brands().get(key(brand)) or {"lines": {}})["lines"].get(key(name))


def named(brand, line_name, color_name) -> dict | None:
    B, L = brands().get(key(brand)), line(brand, line_name)
    c = L and L["colors"].get(key(color_name))
    return _entry(B, L, c) if c else None


def nearest(brand, line_name, color: str | None, limit: float = 12) -> dict | None:
    """The named colour a printer means by a hex value. Only a near-exact one: it must not be a guess."""
    B, L = brands().get(key(brand)), line(brand, line_name)
    if not L or not L["colors"] or not color:
        return None
    c = min(L["colors"].values(), key=lambda c: (distance(c["hex"][0], color), c.get("old", False)))
    return _entry(B, L, c) if distance(c["hex"][0], color) <= limit else None


def distance(a: str, b: str) -> float:
    a, b = ([int(x[i:i + 2], 16) for i in (1, 3, 5)] for x in (a, b))
    return sum((x - y) ** 2 for x, y in zip(a, b)) ** .5


def by_code(code: str) -> list[dict]:
    """Filaments that carry this code. More than one when the maker reused it."""
    k = code_key(code)
    if len(k) < 4:
        return []
    hits = list(_codes(tuple((p, _stamp(p)) for p in [*(os.path.join(HERE, f) for f in FILES), _mine()])).get(k, []))
    return hits or _studio(k)


def stem(code) -> str | None:
    """SUNLU spools carry a number like 02860311Z. It looks like four digits for the product and then the batch, so the
    first four can suggest a filament. Nobody has confirmed that, so what it finds is always shown as "probably"."""
    m = re.fullmatch(r"(\d{4})\d{4,6}Z", code_key(code))
    return m[1] if m else None


def by_stem(s: str) -> list[dict]:
    return [_entry(B, L, c) for B in brands().values() for L in B["lines"].values() for c in L["colors"].values() if s in c.get("stems", ())]


@lru_cache(maxsize=2)
def _codes(_files) -> dict[str, list[dict]]:
    out: dict = {}
    for B in brands().values():
        for L in B["lines"].values():
            for c in L["colors"].values():
                for code, grams in c["codes"].items():
                    out.setdefault(code_key(code), []).append(_entry(B, L, c, grams))
    return out


def _studio(k: str) -> list[dict]:
    """Bambu's five-digit color codes, read from Bambu Studio where it is installed."""
    from ...easy.settings import profiles_dir
    base = profiles_dir()
    if not base or not re.fullmatch(r"\d{5}", k):
        return []
    try:
        with open(os.path.join(base, "filament", "filaments_color_codes.json"), encoding="utf-8") as f:
            d = json.load(f)
    except (OSError, ValueError):
        return []
    for x in d.get("data", []) if isinstance(d, dict) else d:
        if x.get("fila_color_code") == k and x.get("fila_color"):
            name, typ = (x.get("fila_color_name") or {}).get("en"), x.get("fila_type") or ""
            L = line("Bambu Lab", typ)
            cols = ["#" + c.lstrip("#")[:6].upper() for c in x["fila_color"]]
            return [{"brand": "Bambu Lab", "line": typ, "material": L["material"] if L else typ.split()[0], "name": name, "color": cols[0],
                     "more_colors": cols[1:6], "finish": L["finish"] if L else "standard", "net_g": 1000, "empty_g": 250, "bambu_id": x.get("fila_id")}]
    return []


def read_photo(data: bytes) -> list[str]:
    """Every barcode or QR code in a photo, shop barcodes first."""
    import zxingcpp
    from PIL import Image, ImageOps
    if len(data) > MAX_PHOTO:
        raise ValueError("that photo is too big")
    try:
        from pillow_heif import register_heif_opener
        register_heif_opener()
    except ImportError:
        pass
    try:
        with Image.open(io.BytesIO(data)) as im:
            im.draft("L", (2600, 2600))
            im.thumbnail((2600, 2600))
            im = ImageOps.exif_transpose(im).convert("L")
    except Exception:       # noqa: BLE001  Pillow raises many kinds for a file that is no picture
        raise ValueError("that file is not a photo the app can read") from None
    found = {b.text.strip(): "EAN" in str(b.format) or "UPC" in str(b.format) for b in zxingcpp.read_barcodes(im) if b.text.strip()}
    return sorted(found, key=lambda t: not found[t])
