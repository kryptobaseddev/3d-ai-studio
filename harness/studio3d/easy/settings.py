"""Plain-English goals -> Bambu Studio presets.

Every preset is a SMALL overlay on a stock Bambu profile, so anything not listed here
keeps Bambu's own tuning. Parent names and list lengths were checked against
bambulab/BambuStudio master (profile bundle 02.09.00.89).
"""
from __future__ import annotations

import json
import os
import zipfile

from ..rust import either
from . import brands

BUNDLE_VERSION = "02.09.00.89"

PRINTERS = {
    "h3c": {"slug": "bambu-h3c", "tag": "H3C", "machine": "Bambu Lab H3C 0.4 nozzle",
            "bed": (330.0, 320.0, 325.0),
            "process_variants": ["Direct Drive Standard", "Direct Drive High Flow", "Direct Drive TPU285"],
            "filament_variants": ["Direct Drive Standard", "Direct Drive High Flow"],
            "layers": {0.16: "0.16mm Standard", 0.2: "0.20mm Standard", 0.24: "0.24mm Standard"},
            "dry_slots": [6, 8]},
    "a1": {"slug": "bambu-a1", "tag": "A1", "machine": "Bambu Lab A1 0.4 nozzle",
           "bed": (256.0, 256.0, 256.0),
           "process_variants": ["Direct Drive Standard"],
           "filament_variants": ["Direct Drive Standard"],
           "layers": {0.16: "0.16mm Optimal", 0.2: "0.20mm Standard", 0.24: "0.24mm Draft"},
           "dry_slots": []},
}

GOALS = {
    "everyday": {"layer": 0.2, "walls": 3, "infill": "15%", "label": "Everyday",
                 "why": "3 walls and light infill suit most prints.",
               "about": "A good all-rounder. Start here if you are not sure."},
    "strong": {"layer": 0.2, "walls": 5, "infill": "25%", "label": "Strong",
               "why": "Walls carry most of the load, so this adds walls before infill.",
               "about": "Extra walls, for hooks, brackets and things that carry weight."},
    "fast": {"layer": 0.24, "walls": 2, "infill": "10%", "label": "Fast",
             "why": "Thicker layers and less infill mean less to print.",
               "about": "Done sooner, with rougher layers. Good for trying a size."},
    "pretty": {"layer": 0.16, "walls": 3, "infill": "15%", "label": "Good looking", "slow_outer": 100,
               "why": "Thinner layers and a slower outer wall hide the lines.",
               "about": "Finer layers that hide the lines. Takes the longest."},
}

MATERIALS = {
    "PLA": {"parent": "Generic PLA", "dry": None,
            "h3c": {"filament_retraction_length": "0.6"}, "a1": {}},
    "PETG": {"parent": "Generic PETG", "dry": {"temp_c": 65, "hours": 12},
             "h3c": {"nozzle_temperature": "245", "nozzle_temperature_initial_layer": "250",
                     "filament_retraction_length": "0.8", "filament_wipe_distance": "2",
                     "fan_min_speed": ["20"], "fan_max_speed": ["50"]},
             "a1": {"nozzle_temperature": "245", "nozzle_temperature_initial_layer": "250",
                    "fan_min_speed": ["30"], "fan_max_speed": ["50"]}},
}
# PETG strings and sticks to itself when rushed: cap speeds (mm/s) below stock.
_PETG_SPEEDS = {"outer_wall_speed": 100, "inner_wall_speed": 140, "top_surface_speed": 100}


# Bambu's own settings, untouched: (parent on the H3C, parent on the A1), and what to know first.
for _m, _parents, _dry, _note in (
        ("ABS", ("Bambu ABS", "Generic ABS"), {"temp_c": 80, "hours": 8}, "ABS smells and warps. Keep the door shut and the room aired."),
        ("ASA", ("Bambu ASA", "Generic ASA"), {"temp_c": 80, "hours": 8}, "ASA smells and warps. Keep the door shut and the room aired."),
        ("PLA-CF", ("Generic PLA-CF",) * 2, None, "Carbon fiber wears out a plain steel nozzle. Use a hardened one."),
        ("PETG-CF", ("Generic PETG-CF",) * 2, {"temp_c": 65, "hours": 12}, "Carbon fiber wears out a plain steel nozzle. Use a hardened one.")):
    MATERIALS[_m] = {"parent": dict(zip(("h3c", "a1"), _parents)), "dry": _dry, "h3c": {}, "a1": {}, "note": _note}


def printer(key: str) -> dict:
    k = (key or "").lower().replace("bambu", "").replace("lab", "").strip(" -_")
    if k not in PRINTERS:
        raise ValueError(f"unknown printer {key!r}; choose one of {sorted(PRINTERS)}")
    return PRINTERS[k]


PLATE = "Textured PEI Plate"   # the stock plate, and default_bed_type, on both the H3C and the A1


# How fast SUNLU PETG flows, and its 60 C plate, from Bambu's own preset for it, which it offers for the A1 but not for the H3C.
_FLOW = {("SUNLU", "PETG"): {"h3c": {"filament_flow_ratio": "0.95", "filament_max_volumetric_speed": "12"},
                             "a1": {"filament_flow_ratio": "0.94", "filament_max_volumetric_speed": "9"}}}
_STOCK_FLOW = {"PLA": 12, "PETG": {"h3c": 12, "a1": 8}}       # mm3/s of Bambu's generic profiles


def _match_maker(f: dict, pk: str, mat: str, layer: float, process: dict, filament: dict, n_fil: int, changes: dict | None) -> str:
    """Put a maker's numbers into the filament, at the speed this print really reaches. Returns what to tell the person."""
    flow = _FLOW.get((f["brand"], f["line"]), {}).get(pk, {})
    for k, v in flow.items():
        filament[k] = [v] * n_fil
    most = _STOCK_FLOW.get(mat, 12)
    most = float(flow.get("filament_max_volumetric_speed") or (most[pk] if isinstance(most, dict) else most))
    if other := brands.kin(mat, f["line"]):
        most = 7.5 if "Silk" in other else 18
    ask = (changes or {}).get("process", {}).get("inner_wall_speed") or process.get("inner_wall_speed") or 300
    ask = float(ask[0] if isinstance(ask, list) else ask)
    speed = min(ask, most / (0.45 * layer))                  # a wide, thick line can't go faster than the filament melts
    usual = {"PLA": 220, "PETG": 245, "ABS": 270, "ASA": 260, "PLA-CF": 220, "PETG-CF": 255}[mat]
    c = brands.nozzle_c(f, speed, usual)
    lo, hi = min(s["c"][0] for s in f["nozzle"]), max(s["c"][1] for s in f["nozzle"])
    filament.update(filament_vendor=[f["brand"]], nozzle_temperature=[str(c)] * n_fil,
                    nozzle_temperature_initial_layer=[str(min(c + 5, hi))] * n_fil,
                    nozzle_temperature_range_low=[str(lo)], nozzle_temperature_range_high=[str(hi)])
    said = f"Set for {f['brand']} {f['line']}: nozzle {c}°C"
    if f["bed_c"]:
        usual_bed = 60 if (f["brand"], f["line"]) in _FLOW else {"PLA": 55, "PLA-CF": 55, "PETG": 70, "PETG-CF": 70}.get(mat, 95)
        bed = str(min(max(usual_bed, f["bed_c"][0]), f["bed_c"][1]))
        filament.update(textured_plate_temp=[bed], textured_plate_temp_initial_layer=[bed])
        said += f", plate {bed}°C"
    return said + (f", for walls at about {speed:.0f} mm/s." if f["nozzle"][0]["speed"] else ".")


@either
def build(printer_key: str, material: str, goal: str, brand: str | None = None,
          changes: dict | None = None) -> dict:
    """Return {process, filament, layer_mm, notes}: two importable Bambu presets. `changes` are single settings, see options.py."""
    p = printer(printer_key)
    pk = p["tag"].lower()
    mat = material.upper()
    if mat not in MATERIALS:
        raise ValueError(f"no tuned settings for {material!r} yet; choose one of {sorted(MATERIALS)}")
    if goal not in GOALS:
        raise ValueError(f"unknown goal {goal!r}; choose one of {sorted(GOALS)}")
    g, m = GOALS[goal], MATERIALS[mat]
    n_proc, n_fil = len(p["process_variants"]), len(p["filament_variants"])

    name = f"Easy {g['label']} {mat} {p['tag']}"
    process = {
        "from": "User", "name": name, "version": BUNDLE_VERSION, "print_settings_id": name,
        "inherits": f"{p['layers'][g['layer']]} @BBL {p['tag']}",
        "print_extruder_variant": list(p["process_variants"]), "print_extruder_id": ["1"] * n_proc,
        "wall_loops": str(g["walls"]), "sparse_infill_density": g["infill"],
        # grid infill crosses itself on every layer and the nozzle can catch on it
        "sparse_infill_pattern": "gyroid", "reduce_crossing_wall": "1",
    }
    speeds = dict(_PETG_SPEEDS) if mat.startswith("PETG") else {}
    if g.get("slow_outer"):
        speeds["outer_wall_speed"] = min(g["slow_outer"], speeds.get("outer_wall_speed", 10**6))
    for k, v in speeds.items():
        process[k] = [str(v)] * n_proc

    maker = brands.find(brand, mat)
    exact = None if maker else brands.bambu_profile(p["tag"], brand, mat)     # Bambu's own: its profile, untouched
    parent = m["parent"] if isinstance(m["parent"], str) else m["parent"][pk]
    parent = f"{(maker and brands.kin(mat, maker['line'])) or parent} @BBL {p['tag']}"
    known = f"{maker['brand']} {maker['line']}" if maker else exact.split(" @")[0] if exact else ""
    fname = f"Easy {known or mat} {p['tag']}"
    filament = {
        "from": "User", "name": fname, "version": BUNDLE_VERSION, "filament_settings_id": [fname],
        "inherits": exact or parent, "filament_extruder_variant": list(p["filament_variants"]),
    }
    for k, v in ({} if exact else m[pk]).items():
        filament[k] = v if isinstance(v, list) else [v] * n_fil

    notes = [g["why"]]
    if maker:
        notes.append(_match_maker(maker, pk, mat, g["layer"], process, filament, n_fil, changes))
        if brands.gritty(maker["line"]):
            notes.append("The particles in this filament can wear out or clog a small nozzle. Use a hardened one, 0.4 mm or wider.")
    elif exact:
        notes.append(f"Uses Bambu's own settings for {known}.")
    elif brand:
        notes.append(f"No special settings for {brand} {mat}, so this uses the general {mat} ones.")
    if m.get("note"):
        notes.append(m["note"])
    d = m["dry"]
    if d and maker and maker["dry"] and maker["dry"]["hours"]:
        d = maker["dry"]
    if d:
        where = f" Slots {' and '.join(map(str, p['dry_slots']))} can dry it in the printer." if p["dry_slots"] else ""
        notes.append(f"Dry {mat} at {d['temp_c']}°C for {d['hours']} hours first. "
                     f"Damp filament strings whatever the settings.{where}")
    preset = {"material": mat, "process": process, "filament": filament, "layer_mm": g["layer"], "notes": notes, "known": known or None}
    if changes and any(changes.values()):
        from . import options
        got = options.apply(options.Setup(printer_key, mat, goal, brand), preset, changes)
        if got["said"]:
            preset["changed"] = got["changes"]
            notes += ["Your settings: " + "; ".join(got["said"]) + ".", *got["warnings"]]
            for part, key in ((process, "print_settings_id"), (filament, "filament_settings_id")):
                part["name"] = part["name"].removesuffix(" changed") + " changed"
                part[key] = [part["name"]] if part is filament else part["name"]
    return preset


def write_bundle(presets: list[dict], path: str) -> str:
    """Write a zip that Bambu Studio's File > Import > Import Configs accepts."""
    seen = {}
    for pr in presets:
        for part in (pr["process"], pr["filament"]):
            seen[part["name"]] = part
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, d in sorted(seen.items()):
            z.writestr(f"{name}.json", json.dumps(d, indent=4))
    return path


# ---- full profiles for headless slicing (the CLI does not resolve "inherits") ----

def profiles_dir() -> str | None:
    for d in (os.environ.get("STUDIO3D_BBL_PROFILES"),
              "/Applications/BambuStudio.app/Contents/Resources/profiles/BBL"):
        if d and os.path.isdir(d):
            return d
    return None


def flatten(base: str, kind: str, name: str, overlay: dict | None = None, _depth: int = 0) -> dict:
    """Resolve a stock profile's inherits/include chain and apply an overlay."""
    if _depth > 12:
        raise ValueError(f"profile inheritance loop at {name!r}")
    with open(os.path.join(base, kind, f"{name}.json"), encoding="utf-8") as f:
        d = json.load(f)
    out = flatten(base, kind, d["inherits"], None, _depth + 1) if d.get("inherits") else {}
    for inc in d.get("include", []):
        out.update(flatten(base, kind, inc, None, _depth + 1))
    out.update(d)
    if overlay:
        out.update({k: v for k, v in overlay.items() if k not in ("inherits", "from", "version")})
    out.pop("inherits", None)
    out.pop("include", None)
    return out


@either
def write_slicer_profiles(printer_key: str, preset: dict, out_dir: str, base: str | None = None) -> dict:
    """Write full machine/process/filament JSON for `BambuStudio --load-settings`."""
    base = base or profiles_dir()
    if not base:
        raise FileNotFoundError("Bambu Studio's profiles were not found; install Bambu Studio "
                                "or set STUDIO3D_BBL_PROFILES")
    p = printer(printer_key)
    docs = {"machine": flatten(base, "machine", p["machine"]),
            "process": flatten(base, "process", preset["process"]["inherits"], preset["process"]),
            "filament": flatten(base, "filament", preset["filament"]["inherits"], preset["filament"])}
    # Without this the CLI assumes the Cool Plate: PETG is refused and PLA gets a 35 C bed.
    docs["process"]["curr_bed_type"] = PLATE
    paths = {}
    for kind, d in docs.items():
        d["from"] = "system"
        d["type"] = kind
        paths[kind] = os.path.join(out_dir, f"{kind}.json")
        with open(paths[kind], "w", encoding="utf-8") as f:
            json.dump(d, f)
    return paths


@either
def write_filaments(printer_key: str, presets: list[dict], colors: list[str], out_dir: str) -> list[str]:
    """One full filament file for each color, in the order of the colors."""
    paths = []
    for i, (preset, color) in enumerate(zip(presets, colors, strict=True), 1):
        d = flatten(profiles_dir(), "filament", preset["filament"]["inherits"], preset["filament"])
        d.update({"from": "system", "type": "filament", "filament_colour": [color]})
        paths.append(os.path.join(out_dir, f"filament-{i}.json"))
        with open(paths[-1], "w", encoding="utf-8") as f:
            json.dump(d, f)
    return paths


@either
def model_id(printer_key: str) -> str | None:
    """Bambu's short code for the printer model, such as N10."""
    base = profiles_dir()
    if not base:
        return None
    name = printer(printer_key)["machine"].split(" 0.")[0]
    with open(os.path.join(base, "machine", f"{name}.json"), encoding="utf-8") as f:
        return json.load(f).get("model_id")
