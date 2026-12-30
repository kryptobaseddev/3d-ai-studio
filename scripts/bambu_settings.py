"""Rebuild harness/studio3d/data/bambu_settings.json: every setting Bambu Studio has, with its type, unit, limits and choices.

Usage: bambu_settings.py PrintConfig.cpp Preset.cpp H3C-config.json A1-config.json
The first two are from the bambulab/BambuStudio release the app slices with. The others are
Metadata/project_settings.config from a job sliced for each printer, for the defaults stock profiles leave out.
Only facts are read (names, numbers, choices). Bambu's help texts are not copied: the plain ones are ours, in easy/options.py.
"""
import json
import os
import re
import sys

OUT = os.path.join(os.path.dirname(__file__), "..", "harness", "studio3d", "data", "bambu_settings.json")
# Never offered: they run code, name or match presets, or describe hardware rather than how to print.
LOCK = re.compile(r"gcode|post_process|compatible|inherits|_id$|_variant$|_notes|filename|^filament_(type|vendor|colour|printable|"
                  r"extruder|dev_|adhesiveness|metal|soluble|is_support|ids?$)|^default_filament|_coef_|_limit_m|^diameter_limit|HRC|"
                  r"_filament$|coefficients|speed_factor_curve|impact_strength|_safe$|nozzle_diameter_mode|exclude_object|"
                  r"wrapping_detection|^filament_diameter$|temperature_vitrification|^nozzle_temperature_range|timelapse|print_sequence|_map$|ooze_prev")
TYPES = {"Float": "number", "Int": "number", "Percent": "percent", "FloatOrPercent": "number_or_percent", "Bool": "yes_no",
         "Enum": "choice", "FloatsOrPercent": "number_or_percent"}


def names(src, name):
    body = re.search(r"static std::vector<std::string> " + name + r"\s*\{(.*?)\};", src, re.S)[1]
    return re.findall(r'"([^"]+)"', re.sub(r"//.*", "", body))


def definitions(src):
    maps = {m[1]: re.findall(r'\{\s*"([^"]+)"', m[2]) for m in
            re.finditer(r"t_config_enum_values\s+s_keys_map_(\w+)\s*=?\s*\{(.*?)\};", src, re.S)}
    out = {}
    for p in re.split(r"(?:def|auto def|ConfigOptionDef\* def)\s*=\s*this->add(?:_nullable)?\(", src)[1:]:
        m = re.match(r'\s*"([^"]+)"\s*,\s*co(\w+)', p)
        if not m or m[1] in out:
            continue

        def one(field, pat, block=p):
            hit = re.search(r"def->" + field + r"\s*=\s*" + pat, block)
            return hit[1] if hit else None
        enum = re.search(r"ConfigOptionEnum(?:s\w*)?<(\w+)>", p)
        choices = re.findall(r'enum_values\.(?:push_back|emplace_back)\("([^"]*)"\)', p) or (maps.get(enum[1], []) if enum else [])
        t = re.sub(r"s$", "", m[2].replace("Percents", "Percent").replace("Nullable", ""))
        out[m[1]] = {"type": TYPES.get(t), "whole": t == "Int", "label": one("label", r'(?:L\()?"([^"]*)"'), "unit": one("sidetext", r'(?:L\()?(?:u8)?"([^"]*)"'),
                     "min": one("min", r"(-?[\d.]+)"), "max": one("max", r"(-?[\d.]+)"), "choices": choices,
                     "level": {"comSimple": 1, None: 1, "comAdvanced": 2}.get(one("mode", r"(\w+)"), 3)}
    return out


def group(kind, k):
    def has(*w):
        return any(x in k for x in w)
    if kind == "filament":
        return ("Temperature" if has("temp") else "Cooling" if has("fan", "cooling", "slow_down", "slowdown") else
                "Filament changes" if has("change", "tower", "flush", "ramming", "prime", "_ec", "when_cut", "purge", "_nc") else
                "Pulling back (retraction)" if has("retract", "wipe", "z_hop") else "Seam" if has("scarf") else
                "Overhangs and bridges" if has("overhang", "bridge") else
                "Flow" if has("flow", "volumetric", "pressure", "shrink", "diameter") else "Other")
    return ("Speed" if has("speed", "acceleration", "accel", "jerk", "slowdown") and not has("tower", "ironing", "wipe", "fuzzy") else
            "Color changes" if has("tower", "flush", "mmu", "mixed_color", "color_pen", "interlocking", "standby") else
            "Special looks" if has("ironing", "fuzzy", "spiral") else
            "Supports" if has("support", "raft") else "First layer and brim" if has("brim", "skirt", "initial_layer", "first_layer", "elefant", "draft") else
            "Seam" if has("seam", "scarf") else
            "Strength" if has("wall_loops", "infill", "shell", "surface_pattern", "surface_density", "conformal", "alternate_extra") else "Quality")


def label(kind, k, d):
    s = d["label"] or ""
    if k.startswith("filament_") and k[9:] in ("retraction_length",):
        s = ""
    tail = {"_speed": "speed", "_acceleration": "acceleration", "_jerk": "jerk", "_line_width": "line width"}
    for t, word in tail.items():
        if k.endswith(t) and word not in s.lower():
            s = k.replace("_", " ")
    if group(kind, k) in ("Cooling", "Filament changes", "Color changes", "Temperature") or s.lower() in ("", "enable", "type", "style", "default", "width", "extruder change", "hotend change", "10%", "25%", "50%", "75%", "100%"):
        s = k.replace("_", " ")
    s = s.replace("overhang 1 4", "overhang 10%").replace("overhang 2 4", "overhang 25%").replace("overhang 3 4", "overhang 50%") \
        .replace("overhang 4 4", "overhang 75%").replace("overhang totally", "overhang 100%").replace("elefant", "elephant")
    if k.startswith("filament_"):
        s = re.sub(r"^filament ", "", s)
    for a, b in ((" nc", " (hotend change)"), (" when ec", " (extruder change)"), ("eng plate", "engineering plate"), ("hot plate", "smooth PEI plate"),
                 ("effect plate", "effects plate"), (" temp ", " temperature "), ("first x layers", "first layers"), ("first x layer ", "first layers "), ("accel_to_decel", "acceleration to braking")):
        s = (s + " ").replace(a + " " if a[0] == " " else a, b + " " if a[0] == " " else b).strip()
    return s[:1].upper() + s[1:]


def main(config, preset, *effective):
    src, pre = (open(p, encoding="utf-8").read() for p in (config, preset))
    eff = [json.load(open(p, encoding="utf-8")) for p in effective]
    defs, out = definitions(src), {}
    for kind, var in (("process", "s_Preset_print_options"), ("filament", "s_Preset_filament_options")):
        out[kind] = {}
        for k in names(pre, var):
            base = k[9:] if k not in defs and k.startswith("filament_") else k      # a filament's own answer to a printer setting
            d = defs.get(base)
            if not d or not d["type"] or LOCK.search(k):
                continue
            stock = [e.get(k) for e in eff]
            e = {"label": label(kind, k, d), "group": group(kind, k), "type": d["type"], "level": d["level"], "unit": d["unit"]}
            for side in ("min", "max"):
                if d[side] is not None:
                    e[side] = float(d[side])
            if d["whole"]:
                e["whole"] = True
            if d["choices"] and d["type"] == "choice":
                e["choices"] = d["choices"]
            if base != k:
                e["printer_key"] = base
            e["stock"] = {"h3c": stock[0], "a1": stock[1]}
            out[kind][k] = {a: b for a, b in e.items() if b is not None}
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("{\n" + ",\n".join(f' "{kind}": {{\n' + ",\n".join(f"  {json.dumps(k)}: {json.dumps(v, ensure_ascii=False)}" for k, v in d.items()) + "\n }"
                                   for kind, d in out.items()) + "\n}\n")
    print({k: len(v) for k, v in out.items()})


if __name__ == "__main__":
    main(*sys.argv[1:])
