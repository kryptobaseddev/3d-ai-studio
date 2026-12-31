"""What the app knows about printing: settings that suit a model, which filament for what, and what sticks to what.

The knowledge ships as JSON in docs/knowledge: rules, filaments, pairs, a guide to the settings, makers' temperatures, and where each came from.
The web server keeps it in AKB, with newer versions as they are published and what each person's agent learned, and writes both down for us in
the settings folder. The reasoning is Rust (rust/know), with no Python version: without Rust these answer None and prints get the settings of
their goal, as before. docs/KNOW.md."""
from __future__ import annotations

import contextlib
import functools
import itertools
import json
import os
import sys

from . import journal
from .rust import either

DATA = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "docs", "knowledge")
ALL = "*"                       # in a list of rules turned off: every one


@either
def facts(path: str) -> dict | None:
    """What a binary STL's shape says about printing it: flat undersides, thin details, how much touches the plate."""


@either
def advise(file: str, printer: str, material: str, goal: str, brand: str | None = None, supports: bool = False, braced: bool = False,
           chosen: list | None = None, dropped: list | None = None, skip: list | None = None, own: list | None = None) -> dict | None:
    """Rules that fit this part, a person's `own` first: {used, off, ideas, set, skip, facts}. See rust/know/src/advise.rs."""


@either
def choose(use: str, printer: str | None = None, need_g: float | None = None, material: str | None = None, model: str | None = None) -> dict | None:
    """Filament for a use: the kinds that suit, and the spools of them, loaded first and then in storage."""


@either
def pair(a: str, b: str) -> dict | None:
    """What happens where two plastics touch."""


@either
def guide() -> dict | None:
    """Everything there is to read."""


def _shipped(name: str):
    with open(os.path.join(DATA, name + ".json"), encoding="utf-8") as f:
        return json.load(f)


def _number(version) -> list[int]:
    return [int(x) if x.isdigit() else 0 for x in str(version or "").split(".")]


def _folder() -> str:
    from .profiles import config_dir
    return os.path.join(config_dir(), "knowledge")


@functools.lru_cache(1)
def _kept(path: str, at: int) -> dict:
    """The newer version the web server took in, unless this app came with a newer one still. rust/spools/src/known.rs does the same."""
    with contextlib.suppress(OSError, ValueError, KeyError, TypeError), open(path, encoding="utf-8") as f:
        k = json.load(f)
        if _number(k["version"]) >= _number(_shipped("about")["news"][0]["version"]):
            return k["files"]
    return {}


def stamp() -> int:
    """Changes when the knowledge does, for whoever keeps something made from it."""
    try:
        return os.stat(os.path.join(_folder(), "system.json")).st_mtime_ns
    except OSError:
        return 0


def read(name: str):
    """One part of it: rules, materials, pairs, guide, sources or lines. Don't change what you get."""
    got = _kept(os.path.join(_folder(), "system.json"), stamp()).get(name)
    return _shipped(name) if got is None else got


def own() -> list[dict]:
    """The rules this person or their agent wrote down."""
    home = journal.home.get() or "main"
    with contextlib.suppress(OSError, ValueError, KeyError, TypeError), open(os.path.join(_folder(), "people", home + ".json"), encoding="utf-8") as f:
        return [{**r, "apply": True, "mine": True} for r in json.load(f)["rules"]]
    return []


# What a rule that ships may set. The numbers have limits of their own (options.py), and nothing here can harm a printer or a plate.
MAY_SET = {"process": {"support_type", "support_style", "support_threshold_angle", "wall_generator", "wall_loops", "sparse_infill_density", "sparse_infill_pattern",
                       "top_surface_speed", "outer_wall_speed", "inner_wall_speed", "initial_layer_speed", "ironing_type", "brim_type", "brim_width", "seam_position", "top_shell_layers",
                       "bottom_shell_layers", "enable_support", "detect_thin_wall", "infill_direction", "only_one_wall_top", "slowdown_for_curled_perimeters", "enable_overhang_speed",
                       "top_surface_acceleration", "support_top_z_distance", "support_interface_spacing", "layer_height", "seam_slope_type", "wall_transition_angle"},
           "filament": {"slow_down_layer_time", "slow_down_min_speed", "filament_retraction_length", "filament_z_hop"}}
HOT = {"PLA": (170, 265), "PETG": (210, 285), "ABS": (220, 300), "ASA": (220, 300)}           # nozzle, by family


def check(files: dict) -> None:
    """Is knowledge that came in by itself fit to use? Raises ValueError with what is wrong. The web server asks before it takes anything."""
    from .easy import options, settings
    for x in files["lines"]:
        lo, hi = HOT.get(x["material"].partition("-")[0], (150, 350))
        if any(not lo <= s["c"][0] <= s["c"][1] <= hi for s in x["nozzle"]):
            raise ValueError(f"{x['brand']} {x['line']}: the nozzle temperature is out of bounds")
        if x.get("bed_c") and not 0 <= x["bed_c"][0] <= x["bed_c"][1] <= 120:
            raise ValueError(f"{x['brand']} {x['line']}: the plate temperature is out of bounds")
    for r in files["rules"]:
        if not isinstance(r["when"], dict) or not isinstance(r["leave"], list):
            raise ValueError(f"{r['id']}: not a rule this version can read")
        for kind, d in r["set"].items():
            if odd := set(d) - MAY_SET.get(kind, set()):
                raise ValueError(f"{r['id']}: may not set {', '.join(sorted(odd))}")
    if settings.profiles_dir():
        for printer, mat, goal in itertools.product(settings.PRINTERS, settings.MATERIALS, settings.GOALS):
            s = options.Setup(printer, mat, goal)
            for r in files["rules"]:
                if mat in r["when"].get("material", [mat]) and goal in r["when"].get("goal", [goal]):
                    options.check(s, r["set"])


def check_own(rule: dict) -> dict:
    """Can one person's rule be used where it applies? Answers what it would set, in words."""
    from .easy import options, settings
    when, printers = rule.get("when") or {}, [k for k in settings.PRINTERS if not (rule.get("when") or {}).get("printer") or k.upper() in rule["when"]["printer"]]
    named = sorted((m for m in settings.MATERIALS if m.lower() in ((when.get("brand") or {}).get("has") or "")), key=len)      # "sunlu petg" is about PETG
    mats, goals = when.get("material") or named[-1:] or sorted(settings.MATERIALS), when.get("goal") or sorted(settings.GOALS)
    if not printers or set(mats) - set(settings.MATERIALS) or set(goals) - set(settings.GOALS):
        raise ValueError(f"printers are {', '.join(k.upper() for k in settings.PRINTERS)}; materials {', '.join(sorted(settings.MATERIALS))}; goals {', '.join(sorted(settings.GOALS))}")
    if set(rule["set"]) - set(options.SLICER) or not any(rule["set"].values()):
        raise ValueError(f"set is {{{' or '.join(options.SLICER)}: {{setting: value}}}}")
    if not settings.profiles_dir():
        raise ValueError("this needs Bambu Studio's list of settings, which isn't installed here")
    for printer, mat, goal in itertools.product(printers, mats, goals):
        options.check(options.Setup(printer, mat, goal), rule["set"])
    return {"material": mats if when.get("material") or named else None, "says": [f"{options.name_of(kind, k)} {str(v).lower() if isinstance(v, bool) else v}{_unit(options.catalog()[kind][k])}" for kind, d in rule["set"].items() for k, v in d.items()]}


def _unit(e: dict) -> str:
    u = e.get("unit") or ""
    return "" if not u or "or" in u else f" {u}"


def tune(preset: dict, file: str, printer: str, goal: str, brand: str | None, changes: dict | None, skip: list | None = None, braced: bool = False) -> dict | None:
    """Fit a preset from settings.build to one part, in place. What a person or a design chose is left alone.
    Returns what was done and why, for the plan."""
    from .easy import options, settings
    asked = {k for kind in options.SLICER for k in (changes or {}).get(kind) or {}}
    kept = {k for kind in options.SLICER for k in (preset.get("changed") or {}).get(kind) or {}}
    fit = lambda mine: advise(file, printer, preset["material"], goal, brand, str(preset["process"].get("enable_support")) == "1", braced,        # noqa: E731
                              sorted(asked), sorted(asked - kept), skip, mine)
    for mine in (own(), []):                                      # again without their own, should one of those no longer fit
        try:
            got = fit(mine)
            if not got or not settings.profiles_dir():            # without Bambu Studio's own list no single setting can be changed
                return None
            done = settings.build(printer, preset["material"], goal, brand, got["set"]) if got["set"] else {}
            break
        except Exception as e:                                    # noqa: BLE001  advice is a help: a print is made without it, too
            print(f"no settings were fitted to the model: {type(e).__name__}: {e}", file=sys.stderr)
    else:
        return None
    for kind, d in got["set"].items():
        preset[kind].update({k: done[kind][k] for k in d if k in done[kind]})
    return got


def pages() -> list[tuple[str, str]]:
    """The knowledge as short texts with a title, for searching (kb.py)."""
    named = {k: v["name"] for k, v in read("sources").items()}
    said = lambda x: f" Sources: {'; '.join(named[s] for s in x['sources'])}." if x.get("sources") else ""        # noqa: E731
    know, out = read("materials"), []
    for m in know["materials"]:
        good = ", ".join(know["traits"][t] for t, n in m["traits"].items() if n >= 2)
        out.append((f"Filament: {m['id']}", f"{m['good_for']} {m['watch_out']} Goes soft at about {m['softens_c']} °C. Good at: {good}. "
                    f"{'Works in an AMS.' if m['ams'] else 'Not for the AMS.'}{' Needs a hardened nozzle.' if m['hard_nozzle'] else ''} {m['door'] or ''}{said(m)}"))
    out += [(f"Filament kind: {k['match']}", k["say"]) for k in know["kinds"]]
    for p in read("pairs"):
        out.append((f"{p['a']} and {p['b']} together in one print", f"{p['say']} To join them: {p['join']} {p.get('how', '')} {p.get('measured', '')}{said(p)}"))
    for g in read("guide"):
        keys = f" Settings: {', '.join(g['keys'])}." if g["keys"] else ""
        out.append((f"{g['group']}: {g['name']}", f"{g['do']} {g['why']}{keys}{said(g)}"))
    return out


def brief(advice: dict | None) -> dict:
    """What an agent needs of a plan's advice."""
    if not advice:
        return {}
    few = lambda rows, *more: [{k: x[k] for k in ("id", "name", "say", "why", "set", *more)} for x in rows]        # noqa: E731
    d = {"picked_for_this_model": few(advice["used"]), "turned_off": [x["id"] for x in advice["off"]], "ideas_to_offer": few(advice["ideas"], "sure")}
    return {"advice": {k: v for k, v in d.items() if v}}


ADVICE = ("Which filament for what, or what happens when two meet in one print. With `use`: the kinds that suit, and the person's own spools of them, "
          "loaded ones first and then what is in storage. With `mix`: whether two kinds stick, how to join them, and whether one can be the other's support. "
          "With neither: the uses there are.")
USES = [u["id"] for u in read("materials")["uses"]]
MIX = {"type": "array", "items": {"type": "string"}, "minItems": 2, "maxItems": 2, "description": "two kinds, like PLA and PETG"}


def filament_advice(use: str | None = None, mix: list | None = None, printer: str | None = None, need_g: float | None = None, material: str | None = None) -> dict:
    """For both kinds of agent."""
    if mix:
        if len(mix) != 2:
            raise ValueError("mix takes two filaments")
        got = pair(*mix)
    elif use:
        from .easy import printer as saved
        model = next((p["model"] for p in saved.list_printers() if p["name"] == printer), None)
        got = choose(use, printer, need_g, material, model)
    else:
        return {"uses": {u["id"]: u["label"] for u in read("materials")["uses"]}}
    if got is None:
        raise ValueError("filament advice needs the app's Rust part, which is off or not built here")
    return got
