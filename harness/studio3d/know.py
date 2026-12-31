"""What the app knows about printing: settings that suit a model, which filament for what, and what sticks to what.

The knowledge is JSON in data/know: rules, filaments, pairs, a guide to the settings, and where each came from. The reasoning is Rust
(rust/know), with no Python version: without Rust these answer None and prints get the settings of their goal, as before. docs/KNOW.md."""
from __future__ import annotations

import json
import os
import sys

from .rust import either

DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "know")
ALL = "*"                       # in a list of rules turned off: every one


@either
def facts(path: str) -> dict | None:
    """What a binary STL's shape says about printing it: flat undersides, thin details, how much touches the plate."""


@either
def advise(file: str, printer: str, material: str, goal: str, brand: str | None = None, supports: bool = False, braced: bool = False,
           chosen: list | None = None, dropped: list | None = None, skip: list | None = None) -> dict | None:
    """Rules that fit this part: {used, off, ideas, set, skip, facts}. See rust/know/src/advise.rs."""


@either
def choose(use: str, printer: str | None = None, need_g: float | None = None, material: str | None = None, model: str | None = None) -> dict | None:
    """Filament for a use: the kinds that suit, and the spools of them, loaded first and then in storage."""


@either
def pair(a: str, b: str) -> dict | None:
    """What happens where two plastics touch."""


@either
def guide() -> dict | None:
    """Everything there is to read."""


def read(name: str):
    with open(os.path.join(DATA, name + ".json"), encoding="utf-8") as f:
        return json.load(f)


def tune(preset: dict, file: str, printer: str, goal: str, brand: str | None, changes: dict | None, skip: list | None = None, braced: bool = False) -> dict | None:
    """Fit a preset from settings.build to one part, in place. What a person or a design chose is left alone.
    Returns what was done and why, for the plan."""
    from .easy import options, settings
    asked = {k for kind in options.SLICER for k in (changes or {}).get(kind) or {}}
    kept = {k for kind in options.SLICER for k in (preset.get("changed") or {}).get(kind) or {}}
    try:
        got = advise(file, printer, preset["material"], goal, brand, str(preset["process"].get("enable_support")) == "1", braced,
                     sorted(asked), sorted(asked - kept), skip)
    except Exception as e:                                        # noqa: BLE001  advice is a help: a print is made without it, too
        print(f"no settings were fitted to the model: {type(e).__name__}: {e}", file=sys.stderr)
        return None
    if not got or not settings.profiles_dir():                    # without Bambu Studio's own list no single setting can be changed
        return None
    if got["set"]:
        done = settings.build(printer, preset["material"], goal, brand, got["set"])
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
