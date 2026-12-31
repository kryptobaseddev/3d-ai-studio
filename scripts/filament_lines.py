"""Make docs/knowledge/lines.json: what SUNLU and ELEGOO say about printing each of their filaments.

    git clone --depth 1 https://github.com/OpenFilamentCollective/open-filament-database /tmp/ofd
    python scripts/filament_lines.py /tmp/ofd

Ranges come from that database (MIT, SimplyPrint ApS and contributors). MAKER holds what the maker's own page or label says, and wins.
filament_checked.json holds numbers read from each maker's own sheet or page and opened twice (2026-12-31). It wins over both, but
the label on the spool stays (SUNLU PETG). To put only those in: python scripts/filament_lines.py
Bambu Lab's own filaments are not here: Bambu Studio has an exact profile for each.
"""
import glob
import json
import os
import sys

OUT = os.path.join(os.path.dirname(__file__), "..", "docs", "knowledge", "lines.json")
CHECKED = os.path.join(os.path.dirname(__file__), "filament_checked.json")
WIKI = "https://www.sunlu.com/wiki/"
GEN, LOOK, FAST = WIKI + "general-filament", WIKI + "esthetic-filament", WIKI + "high-speed-filament"


def by_speed(*steps):
    return [{"speed": list(s), "c": list(c)} for s, c in steps]


SLOW, QUICK = (50, 100), (100, 200)
MAKER = {   # (brand, line): nozzle range or by speed, bed, drying (C, hours or None), where it says so
    ("SUNLU", "PLA"): ((185, 230), (50, 60), (50, None), GEN),
    ("SUNLU", "PLA+"): ((205, 245), (50, 60), (50, None), GEN),
    ("SUNLU", "PLA+ 2.0"): ((205, 245), (50, 60), (50, None), GEN),
    ("SUNLU", "PLA Classic"): ((200, 260), (50, 60), (50, None), GEN),
    ("SUNLU", "PETG"): (by_speed((SLOW, (230, 240)), (QUICK, (240, 260))), (60, 70), (65, 6), "the label on the spool; drying from " + GEN),
    ("SUNLU", "PETG 2.0"): (by_speed((SLOW, (230, 240)), (QUICK, (240, 270))), (70, 80), (50, None), GEN),
    ("SUNLU", "ABS"): ((250, 290), (80, 100), (80, 4), GEN),
    ("SUNLU", "Transparent Clear PLA"): ((185, 230), (50, 60), (50, None), LOOK),
    ("SUNLU", "PLA Matte"): ((200, 260), (50, 60), (50, None), LOOK),
    ("SUNLU", "PLA Galaxy"): ((200, 230), (50, 60), (50, None), LOOK),
    ("SUNLU", "PLA Twinkling"): ((200, 240), (50, 60), (50, None), LOOK),
    ("SUNLU", "PLA Wood"): ((190, 220), (40, 50), (50, None), LOOK),
    ("SUNLU", "Silk PLA+"): ((210, 230), (50, 60), (50, None), LOOK),
    ("SUNLU", "Silk 2.0"): (by_speed((SLOW, (205, 215)), (QUICK, (215, 235))), (50, 60), (55, None), LOOK),
    ("SUNLU", "PLA Rainbow"): (by_speed((SLOW, (185, 195)), (QUICK, (195, 225))), (50, 60), (50, None), LOOK),
    ("SUNLU", "Silk PLA+ Rainbow"): (by_speed((SLOW, (205, 215)), (QUICK, (215, 235))), (50, 60), (50, None), LOOK),
    ("SUNLU", "PLA Transparent Rainbow"): (by_speed((SLOW, (195, 205)), (QUICK, (205, 220))), (50, 60), (50, None), LOOK),
    ("SUNLU", "High Speed PLA"): ((210, 230), (50, 60), (50, None), FAST),
    ("SUNLU", "High Speed PLA+"): ((205, 245), (50, 60), (50, None), FAST),
    ("SUNLU", "High Speed Matte PETG"): ((240, 260), (70, 80), (65, None), FAST),
}


def main(src: str) -> None:
    out = []
    for folder, brand in (("sunlu", "SUNLU"), ("elegoo", "ELEGOO")):
        for f in sorted(glob.glob(os.path.join(src, "data", folder, "*", "*", "filament.json"))):
            material = os.path.basename(os.path.dirname(os.path.dirname(f)))
            if material not in ("PLA", "PETG", "ABS", "ASA"):
                continue
            with open(f, encoding="utf-8") as fp:
                d = json.load(fp)
            low = d["name"].lower()
            if any(w in low.split() or low.endswith("-" + w) for w in ("cf", "carbon")) or "carbon" in low:
                material += "-CF"
            elif "-gf" in low or "pc-abs" in low:
                continue                                       # we have no settings for these materials
            nozzle, bed, dry, where = MAKER.pop((brand, d["name"]), (None, None, None, "https://github.com/OpenFilamentCollective/open-filament-database"))
            lo, hi = d.get("min_print_temperature"), d.get("max_print_temperature")
            nozzle = nozzle or ((lo, hi) if lo and hi else None)
            bed = bed or ((d["min_bed_temperature"], d["max_bed_temperature"]) if d.get("max_bed_temperature") else None)
            if not nozzle:
                print("no temperature:", brand, d["name"])
                continue
            out.append({"brand": brand, "line": d["name"], "material": material,
                        "nozzle": nozzle if isinstance(nozzle, list) else [{"speed": None, "c": list(nozzle)}],
                        "bed_c": list(bed) if bed else None, "dry": {"temp_c": dry[0], "hours": dry[1]} if dry else None, "source": where})
    if MAKER:
        raise SystemExit(f"not in the database under these names: {sorted(MAKER)}")
    write(out)


def write(out: list) -> None:
    with open(CHECKED, encoding="utf-8") as fp:
        for new in json.load(fp):
            old = next((x for x in out if (x["brand"], x["line"]) == (new["brand"], new["line"])), None)
            if old:
                old.update(new)
            elif "nozzle" in new:
                last = max((i for i, x in enumerate(out) if x["brand"] == new["brand"]), default=-1)
                out.insert(last + 1, {"bed_c": None, "dry": None, **new})
    with open(OUT, "w", encoding="utf-8") as fp:
        fp.write("[\n" + ",\n".join(json.dumps(x, ensure_ascii=False) for x in out) + "\n]\n")
    print(len(out), "lines")


if len(sys.argv) > 1:
    main(sys.argv[1])
else:
    with open(OUT, encoding="utf-8") as now:
        write(json.load(now))
