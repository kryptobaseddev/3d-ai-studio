"""Every print and filament setting Bambu Studio has: read them, check a change, save a set by name.

A change is {"process": {key: value}, "filament": {key: value}, "fins": {key: value}} on top of a goal (settings.build). Nothing here edits a
Bambu profile, so "back to normal" is always just leaving the change out. The list itself is data/bambu_settings.json,
made by scripts/bambu_settings.py. Settings that run code or describe hardware are not in it and are refused.
"fins" are the snap-off fins' own settings (data/fin_settings.json). They shape the model and never reach the slicer.
"""
from __future__ import annotations

import json
import math
import os
import time
from functools import lru_cache

from .. import rust
from ..rust import either
from . import settings

SLICER = ("process", "filament")
KINDS = (*SLICER, "fins")
DATA = os.path.join(os.path.dirname(__file__), "..", "data", "bambu_settings.json")
FINS = os.path.join(os.path.dirname(DATA), "fin_settings.json")

# The short list, in plain words: (name, what it does). Everything else is still there under "all settings".
EASY = {
    "process": {
        "layer_height": ("Layer height", "Thinner layers look smoother and take longer."),
        "wall_loops": ("Walls", "How many lines make the outside shell. The best way to make a part stronger."),
        "sparse_infill_density": ("Infill", "How full the inside is. Above about 30% it adds little strength."),
        "sparse_infill_pattern": ("Infill pattern", "The shape of the inside. Gyroid is strong in every direction and never crosses itself."),
        "top_shell_layers": ("Top layers", "More layers close the top better and hide the infill."),
        "bottom_shell_layers": ("Bottom layers", "Solid layers at the bottom."),
        "outer_wall_speed": ("Outer wall speed", "Slower gives a cleaner surface."),
        "inner_wall_speed": ("Inner wall speed", "Hidden walls, so they can go faster."),
        "sparse_infill_speed": ("Infill speed", "The easiest place to save time."),
        "top_surface_speed": ("Top surface speed", "Slower gives a smoother top."),
        "initial_layer_speed": ("First layer speed", "Slower sticks to the plate better."),
        "outer_wall_acceleration": ("Outer wall acceleration", "Lower reduces ripples next to corners."),
        "seam_position": ("Seam", "Where each layer starts and stops, which leaves a faint line."),
        "enable_support": ("Slicer supports", "Bambu's own supports. Leave off when snap-off fins hold everything."),
        "support_type": ("Support type", "Tree supports touch less of the part and use less filament."),
        "support_threshold_angle": ("Support angle", "Slopes flatter than this get supports. A bigger number adds more."),
        "support_top_z_distance": ("Gap above supports", "A bigger gap comes off more easily and leaves a rougher underside."),
        "support_interface_top_layers": ("Support roof layers", "A denser top on the support gives a cleaner underside."),
        "support_on_build_plate_only": ("Supports from the plate only", "Never stands a support on the part itself."),
        "brim_type": ("Brim", "A thin edge around the part that helps it stick."),
        "brim_width": ("Brim width", "Wider holds better. Peel it off after."),
        "raft_layers": ("Raft layers", "A base under the part, for parts that will not stick."),
        "ironing_type": ("Ironing", "Smooths flat tops with a hot nozzle. Adds time."),
        "fuzzy_skin": ("Fuzzy skin", "A rough, textured outside that hides layer lines."),
        "spiral_mode": ("Vase", "One continuous thin wall with no top. Only for vases."),
        "only_one_wall_first_layer": ("One wall on the first layer", "A neater bottom."),
        "xy_hole_compensation": ("Hole size fix", "Makes holes bigger (plus) or smaller (minus)."),
        "xy_contour_compensation": ("Outside size fix", "Makes the outside bigger (plus) or smaller (minus)."),
        "elefant_foot_compensation": ("First layer squeeze fix", "Pulls in the bottom edge where it bulges."),
        "wall_generator": ("Wall style", "Arachne varies line width and suits thin details and letters."),
    },
    "filament": {
        "nozzle_temperature": ("Nozzle temperature", "Hotter bonds layers better. Cooler means less stringing."),
        "nozzle_temperature_initial_layer": ("Nozzle temperature, first layer", "A little hotter helps it stick."),
        "textured_plate_temp": ("Plate temperature", "For the textured plate."),
        "textured_plate_temp_initial_layer": ("Plate temperature, first layer", "For the textured plate."),
        "chamber_temperatures": ("Chamber temperature", "A warm chamber stops ABS and ASA from warping. 0 is off."),
        "fan_min_speed": ("Fan, slow layers off", "Part fan when a layer takes long enough to cool by itself."),
        "fan_max_speed": ("Fan, small layers", "Part fan when layers are quick. Less makes PETG stronger, more makes PLA crisper."),
        "overhang_fan_speed": ("Fan on overhangs", "More cooling keeps overhangs from drooping."),
        "additional_cooling_fan_speed": ("Side fan", "The big extra fan. Too much can lift corners."),
        "close_fan_the_first_x_layers": ("Layers with the fan off", "Keeps the first layers warm so they stick."),
        "slow_down_layer_time": ("Shortest layer time", "Slows down small layers so each one can set."),
        "filament_flow_ratio": ("Flow", "How much plastic comes out. Lower it if surfaces look overfilled."),
        "filament_max_volumetric_speed": ("Fastest melt rate", "The real speed limit for a filament. Lower it if walls look thin or dull."),
        "filament_retraction_length": ("Pull-back", "How far filament is pulled back before a move. More means fewer strings, up to a point."),
        "filament_retraction_speed": ("Pull-back speed", "How fast it is pulled back."),
        "filament_z_hop": ("Nozzle lift", "Lifts before moving, so it does not knock the part."),
        "filament_wipe_distance": ("Wipe", "Wipes the nozzle on the part before moving. Fewer strings."),
        "filament_bridge_speed": ("Bridge speed", "Speed when printing across a gap."),
    },
    "fins": {},                                              # they carry their own help, and have a tab of their own
}

_FLOWS = (0.8, 1.2)
# Tighter than Bambu Studio's own limits, for a 0.4 mm nozzle. Values outside these only ever ruin a print.
LIMITS = {
    "initial_layer_print_height": (0.1, 0.28), "wall_loops": (0, 20), "top_shell_layers": (0, 20), "bottom_shell_layers": (0, 20),
    "print_flow_ratio": _FLOWS, "initial_layer_flow_ratio": _FLOWS, "top_solid_infill_flow_ratio": _FLOWS, "bridge_flow": (0.5, 1.5),
    "raft_layers": (0, 10), "support_top_z_distance": (0, 0.6), "support_bottom_z_distance": (0, 0.6), "brim_width": (0, 30),
    "xy_hole_compensation": (-0.5, 0.5), "xy_contour_compensation": (-0.5, 0.5), "elefant_foot_compensation": (0, 0.5),
    "infill_wall_overlap": (0, 50), "resolution": (0.001, 0.1), "slice_closing_radius": (0, 0.2), "top_shell_thickness": (0, 10), "bottom_shell_thickness": (0, 10),
    "filament_flow_ratio": _FLOWS, "filament_retraction_length": (0, 2), "filament_retraction_speed": (10, 60),
    "filament_deretraction_speed": (0, 60), "filament_z_hop": (0, 1), "filament_wipe_distance": (0, 5), "pressure_advance": (0, 0.2),
    "filament_shrink": (95, 105), "slow_down_min_speed": (5, 100), "slow_down_layer_time": (0, 60), "filament_retract_restart_extra": (-0.5, 0.5),
}
_CHAMBER = {"PLA": 35, "PLA-CF": 35, "PETG": 45, "PETG-CF": 45}


@lru_cache(1)
def catalog() -> dict:
    with open(DATA, encoding="utf-8") as f, open(FINS, encoding="utf-8") as g:
        fins = {k: {"group": "Fins", "level": 1, **e} for k, e in json.load(g).items()}
        return {**json.load(f), "fins": fins}


@lru_cache(64)
def _flat(base: str, kind: str, name: str) -> str:
    return json.dumps(settings.flatten(base, kind, name))


class Setup:
    """One printer, material and goal, with Bambu's stock values under it."""

    def __init__(self, printer: str, material: str = "PLA", goal: str = "everyday", brand: str | None = None):
        base = settings.profiles_dir()
        if base and rust.on():                              # it needs only to know which
            vars(self).update(printer=printer, material=material, goal=goal, brand=brand)
            return
        if not base:
            raise FileNotFoundError("Changing single settings needs Bambu Studio on the computer that runs this app.")
        self.printer, self.material = settings.printer(printer), material.upper()
        self.usual = settings.build(printer, material, goal, brand)
        self.machine = json.loads(_flat(base, "machine", self.printer["machine"]))
        self.stock = {k: json.loads(_flat(base, k, self.usual[k]["inherits"])) for k in SLICER}

    def value(self, kind: str, key: str, layer: str = "usual"):
        """What a setting is now ('usual': with our tuning) or as Bambu ships it ('stock')."""
        if kind == "fins":
            from .fins import gap_for
            return gap_for(self.usual["layer_mm"], self.material) if key == "fin_gap" and layer == "usual" else catalog()[kind][key]["stock"]
        v = self.usual[kind].get(key) if layer == "usual" else None
        if v is None:
            v = self.stock[kind].get(key)
        if v is None:
            v = catalog()[kind][key].get("stock", {}).get(self.printer["tag"].lower())
        v = v[0] if isinstance(v, list) and v else v
        if v == "nil":                                      # the filament leaves this to the printer
            m = self.machine.get(catalog()[kind][key].get("printer_key", key))
            v = m[0] if isinstance(m, list) and m else m if m else None
        return None if v in ([], "") else v

    def limits(self, kind: str, key: str) -> tuple[float, float]:
        e, tag, stock = catalog()[kind][key], self.printer["tag"], _num(self.value(kind, key, "stock"))
        if kind == "fins":
            return e["min"], e["max"]

        def most(name):
            return float(self.machine[name][0])
        if key == "layer_height":
            return most("min_layer_height"), most("max_layer_height")
        if key.startswith("nozzle_temperature"):
            f = self.stock["filament"]
            return float(f["nozzle_temperature_range_low"][0]), float(f["nozzle_temperature_range_high"][0])
        if "plate_temp" in key:
            return (max(stock - 15, 0), min(stock + 15, 120 if tag == "H3C" else 100)) if stock else (0, 0)
        if key == "chamber_temperatures":
            return 0, _CHAMBER.get(self.material, 65) if str(self.machine.get("support_chamber_temp_control")) == "1" else 0
        if key == "filament_max_volumetric_speed":
            return 0.5, round(stock * 1.5, 1)
        if key in LIMITS:
            return LIMITS[key]
        if key.endswith("line_width") and "tower" not in key:
            return 0.3, 0.8
        lo, hi, unit = e.get("min"), e.get("max"), e.get("unit") or ""
        if "mm/s²" in unit:
            lo, hi = 0 if stock == 0 else 100, most("machine_max_acceleration_extruding")
        elif "mm/s" in unit and "mm³" not in unit:
            lo, hi = 0 if stock == 0 or "overhang" in key else 1, most("machine_max_speed_x")
            if not key.startswith("travel"):
                hi = min(hi, 600)                           # moving can be faster than printing
        if hi is None or unit == "layers":
            hi = {"%": 200, "°": 360, "layers": 1000, "°C": 300}.get(unit, 400)
        return (lo if lo is not None else -hi), max(hi, stock or 0)


def _num(v) -> float | None:
    try:
        return float(str(v).rstrip("%"))
    except ValueError:
        return None


def _find(kind: str, key: str) -> dict:
    if kind not in KINDS:
        raise ValueError(f"settings are {' or '.join(KINDS)}, not {kind!r}")
    e = catalog()[kind].get(key)
    if not e:
        other = next((k for k in KINDS if key in catalog()[k]), None)
        raise ValueError(f"{key!r} is a {other} setting" if other else f"there is no changeable setting called {key!r}")
    return e


def name_of(kind: str, key: str) -> str:
    return EASY[kind][key][0] if key in EASY[kind] else catalog()[kind][key]["label"]


def _choices(s: Setup, kind: str, key: str) -> list[str]:
    c, now = catalog()[kind][key].get("choices", []), s.value(kind, key, "stock")
    return c if now is None or now in c else [*c, now]


def _clean(s: Setup, kind: str, key: str, v) -> str:
    """One value in Bambu's own spelling, or a ValueError a person can read."""
    e, name = _find(kind, key), name_of(kind, key)
    if e["type"] == "yes_no":
        if v in (True, 1, "1", "true", "yes", "on"):
            return "1"
        if v in (False, 0, "0", "false", "no", "off"):
            return "0"
        raise ValueError(f"{name} is yes or no")
    if e["type"] == "choice":
        if v not in _choices(s, kind, key):
            raise ValueError(f"{name} is one of: {', '.join(_choices(s, kind, key))}")
        return v
    n = None if isinstance(v, bool) else _num(v)
    if n is None or not math.isfinite(n):
        raise ValueError(f"{name} must be a number")
    share = str(v).strip().endswith("%")
    if share and e["type"] == "number":
        raise ValueError(f"{name} is in {e.get('unit') or 'plain numbers'}, not a percentage")
    if share and e["type"] == "number_or_percent":
        lo, hi = 0, 200
    else:
        lo, hi = s.limits(kind, key)
    if not lo <= n <= hi:
        unit = "%" if share or e["type"] == "percent" else f" {e['unit']}" if e.get("unit") and "or" not in e["unit"] else ""
        if lo == hi:
            raise ValueError(f"{name} can't be changed for {s.material} on the {s.printer['tag']}")
        raise ValueError(f"{name} must be from {lo:g} to {hi:g}{unit} for {s.material} on the {s.printer['tag']}")
    if e.get("whole") and n != int(n):
        raise ValueError(f"{name} must be a whole number")
    out = f"{n:.6g}"
    return out + "%" if share or (e["type"] == "percent" and str(s.value(kind, key, "stock") or "%").endswith("%")) else out


@either
def check(s: Setup, changes: dict | None) -> dict:
    """{changes, said, warnings}: values ready for the slicer, what changed in words, and what to watch for."""
    clean, said = {k: {} for k in KINDS}, []
    for kind, part in (changes or {}).items():
        if kind not in KINDS or not isinstance(part, dict):
            raise ValueError(f"changes look like {{'process': {{…}}, 'filament': {{…}}, 'fins': {{…}}}}, not {kind!r}")
        for key, v in part.items():
            new = _clean(s, kind, key, v)
            old = s.value(kind, key)
            if old is not None and (new == str(old) or (_num(new) is not None and _num(new) == _num(old) and new.endswith("%") == str(old).endswith("%"))):
                continue                                    # already so
            clean[kind][key] = new
            said.append(f"{name_of(kind, key)}: {_say(kind, key, old)} to {_say(kind, key, new)}")
    return {"changes": clean, "said": said, "warnings": _warnings(s, clean)}


def _say(kind: str, key: str, v) -> str:
    e = catalog()[kind][key]
    if v is None:
        return "automatic"
    if e["type"] == "yes_no":
        return "on" if str(v) == "1" else "off"
    unit = e.get("unit") or ""
    return str(v) if e["type"] == "choice" or str(v).endswith("%") or not unit or " or " in unit else f"{v}{'' if unit in ('%', '°') else ' '}{unit}"


def _warnings(s: Setup, c: dict) -> list[str]:
    def now(kind, key):
        return c[kind].get(key, s.value(kind, key))

    def n(kind, key):
        return _num(now(kind, key)) or 0
    p, f, out = c["process"], c["filament"], []
    height, melt = n("process", "layer_height"), n("filament", "filament_max_volumetric_speed")
    for key in ("outer_wall_speed", "inner_wall_speed", "sparse_infill_speed", "top_surface_speed"):
        width = n("process", {"sparse_infill_speed": "sparse_infill_line_width"}.get(key, key.replace("speed", "line_width"))) or 0.42
        if key in p and n("process", key) * height * width > melt * 1.02:
            out.append(f"{name_of('process', key)} will stay near {melt / height / width:.0f} mm/s, because this filament can't melt faster.")
    if now("process", "spiral_mode") == "1" and (n("process", "wall_loops") != 1 or n("process", "sparse_infill_density") or n("process", "top_shell_layers")):
        out.append("Vase needs 1 wall, 0% infill and 0 top layers.")
    if n("process", "wall_loops") < 2 and "wall_loops" in p and now("process", "spiral_mode") != "1":
        out.append("One wall is weak and may show the infill.")
    if n("process", "sparse_infill_density") > 50 and "sparse_infill_density" in p:
        out.append("Infill above 50% mostly adds time. More walls make a stronger part.")
    if s.material.startswith("PETG") and "fan_max_speed" in f and n("filament", "fan_max_speed") > 70:
        out.append("That much fan makes PETG layers hold together less well.")
    if s.material in ("ABS", "ASA") and "fan_max_speed" in f and n("filament", "fan_max_speed") > 60:
        out.append(f"That much fan can make {s.material} crack.")
    if n("filament", "filament_retraction_length") > 1.2 and "filament_retraction_length" in f:
        out.append("Pulling back more than 1.2 mm can clog this kind of nozzle.")
    if "support_top_z_distance" in p and n("process", "support_top_z_distance") < height * 0.75:
        out.append("Supports this close may weld to the part.")
    fin = c["fins"]
    if "fin_gap" in fin and s.material.startswith("PETG") and n("fins", "fin_gap") < 0.3:
        out.append("PETG fins this close may weld to the part.")
    if now("fins", "fin_braces") != "1" and any(k.startswith("fin_brace_") for k in fin):
        out.append("Turn on Braces for tall parts, or the other brace settings do nothing.")
    if now("fins", "fin_teeth") != "1" and "fin_grip" in fin:
        out.append("Grip needs Teeth.")
    if "slow_down_layer_time" in f and n("filament", "slow_down_layer_time") < 4:
        out.append("Tiny layers may not have time to set.")
    return out


@either
def listing(s: Setup, changes: dict | None = None, every: bool = False, search: str = "", kind: str | None = None) -> list[dict]:
    """Settings with their value now, the usual value, Bambu's, and how far they may go."""
    if kind is not None and kind not in KINDS:
        raise ValueError(f"settings are {' or '.join(KINDS)}, not {kind!r}")
    c = check(s, changes)["changes"]
    words = search.lower().split()
    rows = []
    for k in KINDS if kind is None else (kind,):
        keys = catalog()[k] if every or words or k == kind == "fins" else EASY[k]
        for key in keys:
            e, easy = _find(k, key), EASY[k].get(key)
            name = name_of(k, key)
            if words and not all(w in f"{name} {e['label']} {key} {e['group']} {easy[1] if easy else ''}".lower().replace("_", " ") for w in words):
                continue
            usual = s.value(k, key)
            r = {"kind": k, "key": key, "name": name, "group": e["group"], "type": e["type"], "value": c[k].get(key, usual), "usual": usual,
                 "bambu": s.value(k, key, "stock"), "changed": key in c[k], "easy": bool(easy), "expert": e["level"] == 3}
            if easy or e.get("help"):
                r["help"] = easy[1] if easy else e["help"]
            if name != e["label"]:
                r["bambu_name"] = e["label"]
            if e.get("unit"):
                r["unit"] = e["unit"]
            if e["type"] == "choice":
                r["choices"] = _choices(s, k, key)
            elif e["type"] != "yes_no":
                r["min"], r["max"] = s.limits(k, key)
                if r["min"] == r["max"]:
                    continue                                # not a thing on this printer or for this filament
                r["whole"] = bool(e.get("whole"))
            rows.append(r)
    return rows


def apply(s: Setup, preset: dict, changes: dict) -> dict:
    """Put checked changes into a preset from settings.build. Returns check()'s answer."""
    got = check(s, changes)
    preset["fins"] = got["changes"]["fins"]
    for kind in SLICER:
        n = len(s.printer[f"{kind}_variants"])
        for key, v in got["changes"][kind].items():
            stock = s.stock[kind].get(key, catalog()[kind][key].get("stock", {}).get(s.printer["tag"].lower()))
            preset[kind][key] = [v] * (n if len(stock) == n else 1) if isinstance(stock, list) and stock else v
    if "layer_height" in got["changes"]["process"]:
        preset["layer_mm"] = float(got["changes"]["process"]["layer_height"])
    return got


# ---- sets saved by name

def _path() -> str:
    from ..profiles import config_dir
    return os.path.join(config_dir(), "print-settings.json")


@either
def saved() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {}


def _write(d: dict) -> None:
    os.makedirs(os.path.dirname(_path()), exist_ok=True)
    with open(_path() + ".new", "w", encoding="utf-8") as f:
        json.dump(d, f, indent=1)
    os.replace(_path() + ".new", _path())


@either
def save(name: str, printer: str, material: str, goal: str, changes: dict, brand: str | None = None) -> dict:
    """Save or replace a set. The five versions before are kept for undo."""
    name = " ".join(str(name).split())[:60]
    if not name:
        raise ValueError("give these settings a name")
    s = Setup(printer, material, goal, brand)
    got = check(s, changes)
    d = saved()
    old = d.get(name)
    now = {"printer": s.printer["tag"], "material": s.material, "goal": goal, "brand": brand or None, "changes": got["changes"], "saved": time.time()}
    d[name] = {**now, "before": ([{k: v for k, v in old.items() if k != "before"}] + old["before"])[:5] if old else []}
    _write(d)
    return {"name": name, **now, "said": got["said"], "warnings": got["warnings"], "can_undo": bool(old)}


@either
def undo(name: str) -> dict:
    d = saved()
    if not d.get(name, {}).get("before"):
        raise ValueError(f"there is no earlier version of {name!r}")
    first, *rest = d[name]["before"]
    d[name] = {**first, "before": rest}
    _write(d)
    return {"name": name, **first, "can_undo": bool(rest)}


@either
def forget(name: str) -> None:
    d = saved()
    if d.pop(name, None) is None:
        raise ValueError(f"no saved settings called {name!r}")
    _write(d)


@either
def recall(name: str) -> dict:
    d = saved().get(name)
    if not d:
        raise ValueError(f"no saved settings called {name!r}")
    return {k: v for k, v in d.items() if k != "before"}
