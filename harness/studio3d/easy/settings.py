"""Plain-English goals -> Bambu Studio presets.

Every preset is a SMALL overlay on a stock Bambu profile, so anything not listed here
keeps Bambu's own tuning. Parent names and list lengths were checked against
bambulab/BambuStudio master (profile bundle 02.09.00.89).
"""
from __future__ import annotations

import json
import os
import zipfile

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


# Values from Bambu's own "SUNLU PETG" preset, which it offers for the A1 but not for the H3C.
_SUNLU = {"filament_vendor": ["SUNLU"], "textured_plate_temp": ["60"], "textured_plate_temp_initial_layer": ["60"],
          "nozzle_temperature_range_low": ["230"], "nozzle_temperature_range_high": ["280"]}
BRANDS = {("SUNLU", "PETG"): {"h3c": {**_SUNLU, "filament_flow_ratio": "0.95", "filament_max_volumetric_speed": "12"},
                              "a1": {**_SUNLU, "filament_flow_ratio": "0.94", "filament_max_volumetric_speed": "9"}}}


# What may be changed to fix or improve a print, and how far. Temperatures stay inside each filament's safe range.
TWEAKS = {"walls": (1, 8), "infill_percent": (0, 60), "outer_wall_mm_s": (20, 200), "fan_percent": (0, 100),
          "retraction_mm": (0.2, 1.5), "brim_mm": (0, 10), "nozzle_c": {"PLA": (190, 235), "PETG": (225, 265), "ABS": (240, 280), "ASA": (240, 280), "PLA-CF": (200, 240), "PETG-CF": (240, 270)},
          "bed_c": {"PLA": (45, 65), "PETG": (60, 80), "ABS": (80, 110), "ASA": (85, 110), "PLA-CF": (45, 65), "PETG-CF": (60, 80)}, "slicer_supports": (0, 1)}


def _tweak(tweaks: dict, mat: str, process: dict, filament: dict, n_proc: int, n_fil: int) -> list[str]:
    """Apply TWEAKS on top of a goal. Returns what was changed, in plain words."""
    said = []
    for k, v in tweaks.items():
        if k not in TWEAKS:
            raise ValueError(f"can't change {k!r}; choose from {', '.join(TWEAKS)}")
        lo, hi = TWEAKS[k][mat] if isinstance(TWEAKS[k], dict) else TWEAKS[k]
        if isinstance(v, bool) != (k == "slicer_supports") or not isinstance(v, (int, float)) or not lo <= v <= hi:
            raise ValueError(f"{k} is yes or no" if k == "slicer_supports" else f"{k} must be from {lo:g} to {hi:g} for {mat}")
        n = f"{v:g}" if k == "retraction_mm" else str(round(v))
        if k == "walls":
            process["wall_loops"] = n
            said.append(f"{n} walls")
        elif k == "infill_percent":
            process["sparse_infill_density"] = n + "%"
            said.append(f"{n}% infill")
        elif k == "outer_wall_mm_s":
            process["outer_wall_speed"] = [n] * n_proc
            said.append(f"outer wall at {n} mm/s")
        elif k == "brim_mm":
            process.update(brim_type="outer_only" if v else "no_brim", brim_width=n)
            said.append(f"{n} mm brim" if v else "no brim")
        elif k == "slicer_supports":
            process["enable_support"] = str(int(v))
            said.append("slicer supports " + ("on" if v else "off"))
        elif k == "nozzle_c":
            filament.update(nozzle_temperature=[n] * n_fil, nozzle_temperature_initial_layer=[str(min(round(v) + 5, hi))] * n_fil)
            said.append(f"nozzle at {n}°C")
        elif k == "bed_c":
            filament.update(textured_plate_temp=[n], textured_plate_temp_initial_layer=[n])
            said.append(f"plate at {n}°C")
        elif k == "fan_percent":
            filament.update(fan_max_speed=[n], fan_min_speed=[str(round(v / 2))])
            said.append(f"fan up to {n}%")
        elif k == "retraction_mm":
            filament["filament_retraction_length"] = [n] * n_fil
            said.append(f"{n} mm retraction")
    return said


def build(printer_key: str, material: str, goal: str, brand: str | None = None, tweaks: dict | None = None,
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

    tuned = BRANDS.get(((brand or "").strip().upper(), mat), {})
    fname = f"Easy {'SUNLU ' if tuned else ''}{mat} {p['tag']}"
    filament = {
        "from": "User", "name": fname, "version": BUNDLE_VERSION, "filament_settings_id": [fname],
        "inherits": f"{m['parent'] if isinstance(m['parent'], str) else m['parent'][pk]} @BBL {p['tag']}", "filament_extruder_variant": list(p["filament_variants"]),
    }
    for k, v in {**m[pk], **tuned.get(pk, {})}.items():
        filament[k] = v if isinstance(v, list) else [v] * n_fil

    notes = [g["why"]]
    if tweaks:
        notes.append("Changed for this print: " + ", ".join(_tweak(tweaks, mat, process, filament, n_proc, n_fil)) + ".")
        process["name"] = process["print_settings_id"] = name + " changed"      # never replaces the usual preset on import
        filament["name"], filament["filament_settings_id"] = fname + " changed", [fname + " changed"]
    if brand and not tuned:
        notes.append(f"No special settings for {brand} {mat}, so this uses the general {mat} ones.")
    if m.get("note"):
        notes.append(m["note"])
    if m["dry"]:
        d = m["dry"]
        where = f" Slots {' and '.join(map(str, p['dry_slots']))} can dry it in the printer." if p["dry_slots"] else ""
        notes.append(f"Dry {mat} at {d['temp_c']}°C for {d['hours']} hours first. "
                     f"Damp filament strings whatever the settings.{where}")
    preset = {"material": mat, "process": process, "filament": filament, "layer_mm": g["layer"], "notes": notes}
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


def model_id(printer_key: str) -> str | None:
    """Bambu's short code for the printer model, such as N10."""
    base = profiles_dir()
    if not base:
        return None
    name = printer(printer_key)["machine"].split(" 0.")[0]
    with open(os.path.join(base, "machine", f"{name}.json"), encoding="utf-8") as f:
        return json.load(f).get("model_id")
