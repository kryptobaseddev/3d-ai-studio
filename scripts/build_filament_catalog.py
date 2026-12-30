"""Rebuild harness/studio3d/spools/catalog/{sunlu,elegoo,bambu-lab}.json from two open databases (both MIT).

    git clone --depth 1 https://github.com/SimplyPrint/open-filament-database /tmp/ofd
    git clone --depth 1 https://github.com/Donkie/SpoolmanDB /tmp/sdb
    python3 -I scripts/build_filament_catalog.py /tmp/ofd /tmp/sdb

The first has the barcodes; the second fills in colors it lacks. Corrections never go in the built files:
put them in catalog/fixes.json, which has the same shape, wins, and is left alone here.
--facts FILE also writes each line's temperatures and drying, as the makers give them.
"""
from __future__ import annotations

import argparse
import collections
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "harness", "studio3d", "spools", "catalog")
BRANDS = {"sunlu": ("SUNLU", "sunlu", "sunlu", 189), "elegoo": ("ELEGOO", "elegoo", "elegoo", 153),
          "bambu-lab": ("Bambu Lab", "bambu_lab", "bambulab", 250)}       # file: name, folder, SpoolmanDB file, usual empty spool
SKIP = {"PEEK", "PCL"}                                                     # not for these printers

# SpoolmanDB's (pattern, material) -> our line, where it adds colors or a whole line
EXTRA = {
    "sunlu": {("Lite {color_name}", "PLA"): "PLA Lite", ("Anti-string {color_name}", "PLA"): "Anti-string PLA",
              ("Lightweight {color_name}", "PLA"): "Lightweight PLA", ("{color_name}", "ABS-GF"): "ABS-GF",
              ("Silk 2.0 {color_name}", "PLA+"): "Silk 2.0", ("High Speed Matte - {color_name}", "PETG"): "High Speed Matte PETG"},
    "elegoo": {("Translucent {color_name}", "PLA"): "PLA Translucent", ("PRO {color_name}", "PETG"): "PETG PRO"},
    "bambu-lab": {("Palette {color_name}", "PLA"): "PLA Palette", ("Lite {color_name}", "PLA"): "PLA Lite", ("Aero {color_name}", "PLA"): "PLA Aero"},
}
WORDS = {"black": "#1C1C1C", "white": "#F5F5F5", "red": "#D32F2F", "blue": "#1E63C8", "green": "#2E9E4F", "purple": "#7B3FA0",
         "gold": "#C9A227", "orange": "#F07C1B", "yellow": "#F2D21B", "pink": "#F08CB4", "silver": "#B8BCC2", "copper": "#B4693A"}


def load(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def key(s: str) -> str:
    return re.sub(r"[^a-z0-9]", "", s.lower().replace("grey", "gray"))


def finish(line: str, traits: dict, hexes: int = 1) -> str:
    n = line.lower()
    has = lambda *w: any(traits.get(x) for x in w)
    if has("gradual_color_change") or re.search("rainbow|gradient", n):
        return "gradient"
    if has("coextruded") or re.search("(dual|tri|four)[- ]color", n):
        return "split"
    for f, words, marks in (("glow", "glow", ("glow",)), ("marble", "marble", ("imitates_marble",)),
                            ("sparkle", "sparkle|galaxy|twinkling", ("glitter",)), ("metallic", "metal", ("contains_bronze",)),
                            ("wood", "wood", ("contains_wood", "imitates_wood")), ("silk", "silk", ("silk",)), ("matte", "matte", ("matte",)),
                            ("clear", "translucent|transparent", ("translucent", "transparent"))):
        if re.search(words, n) or has(*marks):
            return f
    return "standard"


def material(family: str, line: str, traits: dict) -> str:
    """As the printer names it."""
    if (m := re.match(r"Support for (PLA|ABS|PA)", line)):
        return m[1]
    base = "PA" if family == "PA12" or line.startswith("PAHT") else family
    fibre = "CF" if traits.get("contains_carbon_fiber") or "CF" in line else "GF" if traits.get("contains_glass_fiber") or line.endswith("GF") else ""
    return f"{base}-{fibre}" if fibre else base


def hexes(v, name: str, fin: str) -> list[str]:
    v = ["#" + str(h).lstrip("#").upper()[:6] for h in (v if isinstance(v, list) else [v])]
    v = [h for h in v if re.fullmatch("#[0-9A-F]{6}", h)] or ["#808080"]
    if fin == "split" and len(v) == 1:            # the database gives one average color; the name says which ones
        said = [WORDS[w] for w in re.findall("[a-z]+", name.lower()) if w in WORDS]
        v = said if len(said) > 1 else v
    return v[:6]


def build(brand: str, ofd: str, sdb: str):
    label, folder, sfile, empty = BRANDS[brand]
    root, lines, facts = os.path.join(ofd, "data", folder), {}, []
    for fam in sorted(os.listdir(root)):
        if fam in SKIP or not os.path.isdir(os.path.join(root, fam)):
            continue
        for d in sorted(os.listdir(os.path.join(root, fam))):
            p = os.path.join(root, fam, d)
            if not os.path.isdir(p):
                continue
            f, colors, weights, seen = load(p + "/filament.json"), [], collections.Counter(), collections.Counter()
            for v in sorted(os.listdir(p)):
                if not os.path.isdir(os.path.join(p, v)):
                    continue
                c, codes, sold = load(f"{p}/{v}/variant.json"), {}, []
                t = {**(f.get("traits") or {}), **(c.get("traits") or {})}
                sizes = [s for s in load(f"{p}/{v}/sizes.json") if abs(s["diameter"] - 1.75) < .01]
                if not sizes:
                    continue                      # only sold as 2.85 mm
                for s in sizes:
                    sold.append(not s.get("discontinued"))
                    for k in ("gtin", "ean", "barcode_identifier", "article_number"):
                        if s.get(k):
                            codes.setdefault(str(s[k]).strip(), int(s["filament_weight"]))
                    if s.get("empty_spool_weight") and s["filament_weight"] == 1000 and not s.get("spool_refill"):
                        weights[s["empty_spool_weight"]] += 1
                fin = finish(f["name"], t)
                seen.update(k for k in t if t[k])
                colors.append({"name": c["name"], "hex": hexes(c["color_hex"], c["name"], fin), "finish": fin,
                               **({"codes": codes} if codes else {}),
                               **({"old": True} if c.get("discontinued") or f.get("discontinued") or not any(sold) else {})})
            t = {k: True for k, n in seen.items() if n == len(colors)}
            lines[f["name"]] = {"line": f["name"], "material": material(fam, f["name"], t), "finish": finish(f["name"], t),
                                "empty_g": weights.most_common(1)[0][0] if weights.total() > 2 else empty, "colors": colors}
            span = lambda a, b: [f[a], f[b]] if f.get(a) and f.get(b) else None
            facts.append({"brand": label, "line": f["name"], "material": material(fam, f["name"], t), "nozzle_c": span("min_print_temperature", "max_print_temperature"),
                          "bed_c": span("min_bed_temperature", "max_bed_temperature"), "speed_mm_s": span("min_print_speed", "max_print_speed"),
                          "max_flow_mm3_s": f.get("max_volumetric_speed"), "density": f.get("density"), "fan": span("min_fan_speed", "max_fan_speed"),
                          "dry": {"temp_c": f["dry_temperature"], "hours": f.get("dry_time")} if f.get("dry_temperature") else None,
                          "source": f.get("data_sheet_url") or "Open Filament Database"})
    for x in load(os.path.join(sdb, "filaments", sfile + ".json"))["filaments"]:
        name = EXTRA[brand].get((x["name"], x["material"]))
        if not name:
            continue
        t = {"translucent": x.get("translucent"), "matte": x.get("finish") == "matte"}
        fin = finish(name, t)
        w = next((w.get("spool_weight") for w in x.get("weights", []) if w.get("weight") == 1000), None)
        L = lines.setdefault(name, {"line": name, "material": x["material"].rstrip("+"), "finish": fin, "empty_g": w or empty, "colors": []})
        have = {key(c["name"]) for c in L["colors"]}
        for c in x["colors"]:
            if key(c["name"]) not in have:
                f2 = finish(name, {**t, "translucent": c.get("translucent", x.get("translucent"))})
                L["colors"].append({"name": c["name"], "hex": hexes(c.get("hexes") or c["hex"], c["name"], f2), "finish": f2})
        r, b = x.get("extruder_temp_range"), x.get("bed_temp_range")
        if not any(q["line"] == name for q in facts):
            facts.append({"brand": label, "line": name, "material": L["material"], "nozzle_c": r or [x.get("extruder_temp")] * 2,
                          "bed_c": b or [x.get("bed_temp")] * 2, "density": x.get("density"), "source": "SpoolmanDB"})
    out = [L for L in lines.values() if L["colors"]]
    for L in out:
        for c in L["colors"]:                     # American spelling; searching finds both
            c["name"] = re.sub(r"\bGrey\b", "Gray", c["name"])
        L["colors"].sort(key=lambda c: (c.get("old", False), c["name"].lower()))
        for c in L["colors"]:
            if c["finish"] == L["finish"]:
                del c["finish"]
    kept = {L["line"] for L in out}
    return label, sorted(out, key=lambda L: (L["material"], L["line"].lower())), [f for f in facts if f["line"] in kept]


def write(path: str, label: str, lines: list):
    """One color to a row, so a change shows as one changed row."""
    dump = lambda x: json.dumps(x, ensure_ascii=False)
    with open(path, "w", encoding="utf-8") as f:
        f.write(f'{{"brand": {dump(label)}, "lines": [\n')
        f.write(",\n".join(dump({k: v for k, v in L.items() if k != "colors"})[:-1] + ', "colors": [\n  ' + ",\n  ".join(map(dump, L["colors"])) + "]}" for L in lines))
        f.write("\n]}\n")


if __name__ == "__main__":
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("ofd"), a.add_argument("sdb"), a.add_argument("--facts")
    a = a.parse_args()
    every = []
    for b in BRANDS:
        label, lines, facts = build(b, a.ofd, a.sdb)
        write(os.path.join(OUT, b + ".json"), label, lines)
        every += facts
        n = [c for L in lines for c in L["colors"]]
        print(f"{label}: {len(lines)} lines, {len(n)} colors, {sum('codes' in c for c in n)} with codes")
    if a.facts:
        with open(a.facts, "w", encoding="utf-8") as f:
            f.write("[\n" + ",\n".join(json.dumps(x, ensure_ascii=False) for x in every) + "\n]\n")
