"""Saved printers, everyday controls, and the guarded way to start a print.

Reading is always allowed. STARTING a print needs all of: allow_start in the config, a ticket for one
exact sliced file and filament slot, and a yes to that ticket: a person's on the page, or an outside agent's that a
person switched prints on for (app/auth.py). The app's own chat can only request a ticket.
"""
from __future__ import annotations

import contextlib
import hashlib
import json
import os
import re
import secrets
import sys
import threading
import time

from ..bambu.link import NEEDS_DEV, Identity, Link, PrinterError, RustLink, connect, said
from ..bambu.state import SPEEDS, STATES, describe_filaments, print_slot
from . import brands, colors
from .. import journal, keep, native, rust
from ..profiles import config_dir
from ..rust import either
from .about import read as about

PLACE = {"h3c": "USB drive (FAT32 or exFAT) into the port on the left of the printer's screen", "a1": "memory card into the printer"}
NO_ROOM = {"missing": "the printer has nowhere to save the file. Put a {0}, then try again",
           "unusable": "the printer can't write to its storage. Put a different {0}, then try again"}
STARTS = {"a1": "file:///sdcard/", "h3c": "ftp:///"}      # where each model looks for a file we sent
TICKET_TTL = 30 * 60
NEAR = 110                              # colors.far: closer than this looks like the color that was meant


def _cfg_path() -> str:
    return os.path.join(config_dir(), "bambu.json")


def load_config() -> dict:
    try:
        with open(_cfg_path(), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {"printers": {}}


def _write(cfg: dict) -> None:
    keep.write_json(_cfg_path(), cfg, 0o600, indent=2)


@either
def save_printer(name: str, model: str, host: str, serial: str, access_code: str, allow_start: bool = False) -> dict:
    if not all(str(v).strip() for v in (name, model, host, serial, access_code)):
        raise ValueError("fill in every printer field")
    cfg = load_config()
    cfg["printers"][name.strip()] = {"model": model.lower().strip(), "host": host.strip(), "serial": serial.strip(),
                                     "access_code": access_code.strip(), "allow_start": bool(allow_start)}
    _write(cfg)
    return {"saved": name}


@either
def remove_printer(name: str) -> dict:
    _get(name)
    cfg = load_config()
    del cfg["printers"][name]
    _write(cfg)
    with _lock:
        old = _links.pop(name, None)
    if old:
        old[1].close()
    return {"removed": name}


@either
def list_printers() -> list[dict]:
    """Never includes the access code."""
    return [{"name": n, "model": p["model"], "allow_start": p.get("allow_start", False)}
            for n, p in load_config()["printers"].items()]


@either
def allow(name: str, on: bool) -> dict:
    """A person lets this app start prints on a printer. Every print still needs their yes."""
    _get(name)
    cfg = load_config()
    cfg["printers"][name]["allow_start"] = on is True
    _write(cfg)
    return {"allow_start": on is True}


def saved_serials() -> set[str]:
    return {p["serial"] for p in load_config()["printers"].values()}


def _get(name: str) -> dict:
    ps = load_config()["printers"]
    if name not in ps:
        raise ValueError(f"no printer called {name!r}; saved printers: {sorted(ps) or 'none yet'}")
    return ps[name]


# ---- talking to the printer

_links: dict[str, tuple] = {}
_lock = threading.Lock()                       # for the tables; never held while waiting on a printer
_tried: dict[str, float] = {}                   # when now() last tried a printer that is out of reach
_opening: dict[str, threading.Lock] = {}       # so one switched-off printer never holds up another


def link(name: str) -> Link:
    """The live connection, opened once and shared while this program runs."""
    if rust.on():
        with said():
            return RustLink.of(native.module().link(json.dumps(rust.places()), name))
    p = _get(name)
    key = (p["host"], p["serial"], p["access_code"])
    with _lock:
        mine = _opening.setdefault(name, threading.Lock())
    with mine:
        with _lock:
            old = _links.get(name)
            if old and old[0] == key and old[1].online:
                return old[1]
            _links.pop(name, None)
        if old:
            old[1].close()
        new = connect(*key, Identity(p["serial"], p.get("pins"), lambda pins: _save_pins(name, p["serial"], pins)),
                      ports={int(k): v for k, v in p.get("ports", {}).items()})
        with _lock:
            _links[name] = (key, new)
        return new


@either
def now() -> list[dict]:
    """Every saved printer at a glance. Never waits: one that isn't connected is tried in the background."""
    out = []
    for name in load_config()["printers"]:
        with _lock:
            held = _links.get(name)
            up = held is not None and held[1].online
            if not up and time.time() - _tried.get(name, 0) > 15:
                _tried[name] = time.time()
                threading.Thread(target=_try_link, args=(name,), daemon=True).start()
        s = held[1].summary() if up else {}
        out.append({"name": name, "online": up, "busy": bool(s.get("busy")), "state": s.get("state", ""), "state_text": s.get("state_text", ""),
                    "job": s.get("job"), "progress_percent": s.get("progress_percent"), "minutes_left": s.get("minutes_left"),
                    "problems": len(s.get("problems", ()))})
    return out


def facts() -> list[dict]:
    """Model, state and firmware of each saved printer, for a problem report: fixed words and one strict pattern, never a name.
    Nothing is asked of a printer: the firmware is there only when its own reports name it, as they do while a newer one is waiting."""
    saved, out = load_config()["printers"], []
    for p in now():
        firmware = None
        if p["online"]:
            with contextlib.suppress(Exception):          # a printer that says something odd is no reason to have no report
                firmware = next(v["cur_ver"] for v in link(p["name"]).raw["upgrade_state"]["new_ver_list"] if v["name"] == "ota")
        out.append({"model": saved.get(p["name"], {}).get("model"), "state": STATES.get(p["state"], "connected") if p["online"] else "not connected",
                    "firmware": firmware if re.fullmatch(r"\d{2}(\.\d{2}){3}", str(firmware), re.A) else None})
    return out


def _try_link(name: str) -> None:
    try:
        link(name)
    except Exception:            # noqa: BLE001  (off or out of reach; the printer's own page says why)
        pass


@either
def close_all() -> None:
    with _lock:
        for _, l in _links.values():
            l.close()
        _links.clear()


def _save_pins(name: str, serial: str, pins: dict) -> None:
    with _lock:
        cfg = load_config()
        if cfg["printers"].get(name, {}).get("serial") == serial:
            cfg["printers"][name]["pins"] = pins
            _write(cfg)


@either
def summary(name: str) -> dict:
    """The tidy report, with the brand and line of each filament we know (`filament`)."""
    s = link(name).summary()
    if s["storage"] in NO_ROOM:
        s["storage_help"] = _no_room(s["storage"], _get(name)["model"])
    try:
        s["filaments"] = brands.on_printer(name, _get(name)["model"], s["filaments"])
    except Exception as e:                                    # a broken spool list must not hide the printer
        journal.note("filament.unread", printer=name, error=e)
        print(f"spools: {type(e).__name__}: {e}", file=sys.stderr)
    return s


@either
def read(name: str, what: str, save_path: str | None = None) -> dict:
    """`text` is for people, the rest for screens and agents."""
    if what == "status":
        return {"name": name, "model": _get(name)["model"], **summary(name)}
    if what == "filaments":
        s = summary(name)
        return {"filaments": s["filaments"], "units": s["filament_units"], "text": describe_filaments(s)}
    if what == "camera":
        img = link(name).snapshot(_get(name)["model"])
        path = os.path.abspath(save_path or os.path.join("output", "easy", "camera", "camera.jpg"))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(img)
        return {"path": path, "text": f"Picture saved to {path}"}
    raise ValueError("can read: camera, filaments, status")


def stop(name: str, action: str) -> dict:
    if action not in ("pause", "cancel"):
        raise ValueError("choose pause or cancel")
    return control(name, action)


# what control() takes, with what each one's value is. The agents' tool is made from this, so a new control only goes here
CONTROLS = {"pause": "", "resume": "", "cancel": "", "skip": "the numbers of the `models` in printer_status to stop printing for good, such as 26,40",
            "speed": "/".join(SPEEDS.values()), "light": "on/off",
            "dry": "PETG (H3C drying bay, 65 C for 12 h)/stop"}


@either
def control(name: str, action: str, value=None) -> dict:
    """Everyday controls. Heating, moving and raw G-code are left out on purpose: they can hurt
    someone or damage the machine, and nobody is standing in front of it."""
    l = link(name)
    s = l.summary()
    if action == "pause":
        if s["state"] != "RUNNING":
            raise PrinterError(f"nothing to pause; the printer is: {s['state_text'].lower()}")
        l.command("print", "pause", {"param": ""})
    elif action == "resume":
        if s["state"] != "PAUSE":
            raise PrinterError(f"nothing to resume; the printer is: {s['state_text'].lower()}")
        if s["problems"]:
            raise PrinterError("the printer reports a problem; look at it and resume from its own screen")
        l.command("print", "resume", {"param": ""})
    elif action == "cancel":
        if not s["busy"]:
            raise PrinterError("nothing is printing")
        l.command("print", "stop", {"param": ""})
    elif action == "speed":
        levels = {v: k for k, v in SPEEDS.items()}
        if value not in levels:
            raise ValueError(f"speed is one of {list(levels)}")
        if s["state"] != "RUNNING":
            raise PrinterError("speed can only be changed during a print")
        l.command("print", "print_speed", {"param": str(levels[value])})
    elif action == "light":
        if value not in ("on", "off"):
            raise ValueError("light is on or off")
        l.command("system", "ledctrl", {"led_node": "chamber_light", "led_mode": value, "led_on_time": 500,
                                        "led_off_time": 500, "loop_times": 0, "interval_time": 0})
    elif action == "dry":
        _dry(l, s, value)
    else:
        raise ValueError("choose pause, resume, cancel, skip, speed, light or dry")
    return {"done": action, "value": value, "text": "The printer confirmed it."}


def _dry(l: Link, s: dict, value) -> None:
    """PETG drying in the AMS 3H's two-slot bay: 65 C for 12 hours. That heat softens PLA."""
    if value not in ("PETG", "stop"):
        raise ValueError("dry takes PETG, or stop")
    unit = next((u for u in s["filament_units"] if u["kind"] == 6), None)
    bay = next((z for z in unit["zones"] if len(z["slots"] or []) == 2), None) if unit else None
    if not bay:
        raise PrinterError("this printer has no drying bay we know how to use")
    on = value == "PETG"
    if on:
        held = [f for f in s["filaments"] if f["unit"] == unit["unit"] and f["slot"] + 1 in bay["slots"] and f["loaded"]]
        if not held:
            raise PrinterError(f"put the PETG in slot {bay['slots'][0]} or {bay['slots'][1]} first")
        wrong = [f for f in held if (f["material"] or "").upper() != "PETG"]
        if wrong:
            raise PrinterError(f"{wrong[0]['label']} holds {wrong[0]['material'] or 'an unknown filament'}, "
                               "which this heat could ruin. Take it out first")
    l.command("print", "ams_filament_drying", {
        "ams_id": unit["unit"], "mode": 1 if on else 0, "filament": "PETG" if on else "", "temp": 65 if on else 0,
        "duration": 12 if on else 0, "cooling_temp": 75 if on else 0, "humidity": 0, "rotate_tray": False,
        "close_power_conflict": False, **({"zone_id": bay["zone"] or 0} if on else {})})


NOZZLE_MAX, BED_MAX = 300, {"a1": 100, "h3c": 120}
FANS = {"part": 1, "side": 2, "chamber": 3}
HEAT_MINUTES = 15


@either
def hands_on(name: str, action: str, value=None) -> dict:
    """Heating, fans and moving, for a person at the page. Only while nothing prints, within the machine's limits,
    and heat goes off again by itself. Never give this to an agent without the person's say."""
    _not_held()
    l = link(name)
    s, model = l.summary(), _get(name)["model"]
    if s["busy"]:
        raise PrinterError("wait until the print is over")
    if s["problems"] and action not in ("nozzle", "bed", "fan"):
        raise PrinterError("the printer reports a problem; look at it first")
    fun = int(str(l.raw.get("fun") or "0"), 16)              # which newer commands this printer knows
    extruder = (l.raw.get("device") or {}).get("extruder")
    said = "The printer confirmed it."
    if action in ("nozzle", "bed"):
        most = NOZZLE_MAX if action == "nozzle" else BED_MAX.get(model, 100)
        if isinstance(value, bool) or not isinstance(value, (int, float)) or not 0 <= value <= most:
            raise ValueError(f"{action} takes 0 (off) to {most} °C")
        _heat(l, action, int(value), fun, extruder)
        if value:
            said = f"Heating to {int(value)} °C. It goes off by itself after {HEAT_MINUTES} minutes if nothing is printing."
            _cool_later(name, action)
        else:
            _cooled(name, action)
    elif action == "fan":
        fan, percent = (value or {}).get("fan"), (value or {}).get("percent")
        if fan not in FANS or isinstance(percent, bool) or not isinstance(percent, (int, float)) or not 0 <= percent <= 100:
            raise ValueError(f"fan takes one of {sorted(FANS)} and a percent")
        if fan != "part" and model.startswith("a1"):
            raise ValueError("this printer has only the part fan")
        if (l.raw.get("device") or {}).get("airduct"):
            l.command("print", "set_fan", {"fan_index": FANS[fan], "speed": round(percent / 10) * 10})
        else:
            _gcode(l, f"M106 P{FANS[fan]} S{round(percent * 2.55)}")
    elif action == "home":
        l.command("print", "back_to_center", timeout=60) if fun >> 32 & 1 else _gcode(l, "G28", 60)
    elif action == "move":
        axis, mm = (value or {}).get("axis"), (value or {}).get("mm")
        if axis not in ("X", "Y", "Z") or mm not in (-10, -1, 1, 10):
            raise ValueError("move takes axis X, Y or Z, and 1 or 10 mm either way")
        way = -mm if model.startswith("a1") and axis != "X" else mm      # on an A1 the bed or the arm moves instead
        if fun >> 38 & 1:
            l.command("print", "xyz_ctrl", {"axis": axis, "dir": 1 if way > 0 else -1, "mode": int(abs(way) >= 10)})
        else:
            _gcode(l, f"M211 S\nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91\nG1 {axis}{way:.1f} F{900 if axis == 'Z' else 3000}\nM1002 pop_ref_mode\nM211 R")
    elif action == "load":
        f = next((f for f in s["filaments"] if [f["unit"], f["slot"]] == list(value or []) and f["loaded"]), None)
        if not f or f["unit"] == 254:
            raise PrinterError("that slot is empty")
        flat = f["unit"] * 4 + f["slot"] if f["unit"] < 16 else 0
        l.command("print", "ams_change_filament", {"curr_temp": 210, "tar_temp": 210, "ams_id": f["unit"], "target": flat or f["unit"],
                                                   "slot_id": f["slot"]}, timeout=30)
        said = f"Loading {f['label'].lower()}. This takes a minute or two."
    elif action == "unload":
        f = next((f for f in s["filaments"] if f["active"]), None)
        if not f or f["unit"] == 254:
            raise PrinterError("no filament from the AMS is in the nozzle")
        l.command("print", "ams_change_filament", {"curr_temp": 210, "tar_temp": 210, "ams_id": f["unit"], "target": 255, "slot_id": 255}, timeout=30)
        said = "Taking the filament out of the nozzle. This takes a minute or two."
    elif action == "calibrate":
        l.command("print", "calibration", {"option": 1 << 1 | 1 << 2}, timeout=30)       # bed level and vibration
        said = "Calibrating the bed and vibration. Keep the plate on and empty."
    else:
        raise ValueError("choose nozzle, bed, fan, home, move, load, unload or calibrate")
    return {"done": action, "text": said}


def _gcode(l: Link, line: str, timeout: float = 10) -> None:
    """Only lines written in this file. Never pass on one from a person or an agent."""
    l.command("print", "gcode_line", {"param": line + "\n"}, timeout=timeout)


def _heat(l: Link, part: str, temp: int, fun: int, extruder: dict | None) -> None:
    if part == "bed":
        l.command("print", "set_bed_temp", {"temp": temp}) if fun >> 39 & 1 else _gcode(l, f"M140 S{temp}")
    elif extruder:
        l.command("print", "set_nozzle_temp", {"extruder_index": int(extruder.get("state") or 0) >> 4 & 0xF, "target_temp": temp})
    else:
        _gcode(l, f"M104 S{temp}")


_cooling: dict[tuple, threading.Timer] = {}


# When heat must go off is also kept in a file, so a restart in between never leaves it on
_COOL = "cooling.json"


def _cool_later(name: str, part: str, seconds: float = HEAT_MINUTES * 60, tries: int = 30) -> None:
    def off():
        try:
            l = link(name)
            if not l.summary()["busy"]:
                _heat(l, part, 0, int(str(l.raw.get("fun") or "0"), 16), (l.raw.get("device") or {}).get("extruder"))
        except ValueError:
            pass                                             # no longer a saved printer
        except PrinterError:
            if tries > 1 and _cooling.get((name, part)) is t:        # out of reach just now, or switched off
                _cool_later(name, part, 60, tries - 1)
                return
        if _cooling.get((name, part)) is t:
            _cooled(name, part)
    t = threading.Timer(seconds, off)
    t.daemon = True
    if old := _cooling.pop((name, part), None):
        old.cancel()
    _cooling[(name, part)] = t
    _cool_note(name, part, time.time() + seconds)
    t.start()


def _cooled(name: str, part: str) -> None:
    if old := _cooling.pop((name, part), None):
        old.cancel()
    _cool_note(name, part, None)


def _cool_note(name: str, part: str, at: float | None) -> None:
    with _cool_lock:
        mine = _notes(_COOL).get(name)
        mine = {k: v for k, v in (mine if isinstance(mine, dict) else {}).items() if k != part}
        _note(_COOL, name, {**mine, **({part: at} if at else {})} or None)


_cool_lock, _noting = threading.Lock(), threading.Lock()


def _notes(file: str) -> dict:
    try:
        with open(os.path.join(config_dir(), file), encoding="utf-8") as f:
            d = json.load(f)
        return d if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def _note(file: str, key: str, value) -> None:
    """Remember something small across a restart, or forget it with None."""
    with _noting:
        d = _notes(file)
        if value is None and key not in d:
            return
        d.pop(key, None)
        if value is not None:
            d[key] = value
        keep.write_json(os.path.join(config_dir(), file), d, 0o600)


FILAMENT_IDS = {"PLA": ("GFL99", 190, 240), "PETG": ("GFG99", 220, 270)}   # Bambu's "Generic" entries


@either
def set_filament(name: str, unit: int, slot: int, material: str, color: str) -> dict:
    """Tell the printer what is loaded in a slot."""
    m = material.upper()
    if m not in FILAMENT_IDS:
        raise ValueError(f"material is one of {sorted(FILAMENT_IDS)}")
    if not re.fullmatch(r"#?[0-9a-fA-F]{6}", color):
        raise ValueError("color looks like #1a2b3c")
    l = link(name)
    s = l.summary()
    f = next((f for f in s["filaments"] if (f["unit"], f["slot"]) == (unit, slot) and f["loaded"]), None)
    if not f:
        raise PrinterError("that slot is empty")
    if f["kind"] not in (1, 2, 3, 6):
        raise PrinterError("set this slot on the printer's screen; changing it from here is not proven for this unit")
    if s["busy"]:
        raise PrinterError("wait until the print is over")
    idx, lo, hi = FILAMENT_IDS[m]
    l.command("print", "ams_filament_setting", {"ams_id": unit, "tray_id": slot, "slot_id": slot, "tray_info_idx": idx,
              "tray_color": color.lstrip("#").upper() + "FF", "nozzle_temp_min": lo, "nozzle_temp_max": hi, "tray_type": m})
    return {"set": f["label"], "text": f"{f['label']} is now {m}."}


# ---- starting a print: a ticket, a person's yes, then one attempt

def _sha(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def _ticket(job_dir: str) -> dict:
    try:
        with open(os.path.join(job_dir, "ticket.json"), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        raise PermissionError("ask for the print first") from None


def _save_ticket(job_dir: str, t: dict) -> None:
    keep.write_json(os.path.join(job_dir, "ticket.json"), t)


def _pick_slot(filaments: list[dict], material: str, want: list | None) -> dict:
    fits = [f for f in filaments if f["loaded"] and (f.get("material") or "").upper() == material.upper()]
    if want is not None:
        fits = [f for f in fits if [f["unit"], f["slot"]] == [int(x) for x in want]]
        if not fits:
            raise PrinterError(f"that slot does not hold {material}")
    if not fits:
        raise PrinterError(f"no {material} is loaded")
    if len(fits) > 1:
        raise PrinterError(f"more than one {material} is loaded; choose a slot: " + "; ".join(
            f"{f['label']} {f['color'] or ''} [{f['unit']},{f['slot']}]" for f in fits))
    return fits[0]


def _no_room(storage: str, model: str) -> str:
    return NO_ROOM[storage].format(PLACE.get(model, "USB drive or memory card into the printer"))


def _ready(l: Link, model: str) -> dict:
    s = l.summary()
    if s["busy"]:
        raise PrinterError(f"the printer is busy: {s['state_text'].lower()}")
    if s["problems"]:
        raise PrinterError("the printer reports a problem; clear it on its screen first")
    if s["developer_mode"] is False:
        raise PrinterError(NEEDS_DEV)
    if s["storage"] in NO_ROOM:
        raise PrinterError(_no_room(s["storage"], model))
    if s["nozzle_mm"] not in (None, 0.4):
        raise PrinterError(f"this job is for a 0.4 mm nozzle, and the printer has {s['nozzle_mm']} mm")
    return s


def _choose(s: dict, material: str, want: list | None) -> dict:
    f = _pick_slot(s["filaments"], material, want)
    size = s["hotends"].get(f["slot"], 0.4) if f["kind"] == 6 else 0.4      # each AMS 3H slot has its own hotend
    if size != 0.4:
        raise PrinterError(f"{f['label']} feeds a {size} mm nozzle, and this job is for 0.4 mm")
    return f


def _slot_size(s: dict, f: dict) -> float:
    return s["hotends"].get(f["slot"], 0.4) if f["kind"] == 6 else 0.4


@either
def match(s: dict, plan: dict, slots: dict | None = None) -> list[dict]:
    """A loaded slot for each color of a print: the one asked for, or else the nearest color of the same material. Never one slot twice."""
    slots, taken, out = {int(k): [int(x) for x in v] for k, v in (slots or {}).items()}, [], {}
    todo = sorted(plan["colors"], key=lambda c: (c["filament"] not in slots, not c.get("slot")))         # what a person chose goes first
    if extra := set(slots) - {c["filament"] for c in todo}:
        raise ValueError(f"this print has no color {min(extra)}")
    for c in todo:
        fits = [f for f in s["filaments"] if f["loaded"] and (f.get("material") or "").upper() == c["material"] and _slot_size(s, f) == 0.4]
        free = [f for f in fits if [f["unit"], f["slot"]] not in taken]
        want = slots.get(c["filament"])
        if want is not None:
            f = next((f for f in free if [f["unit"], f["slot"]] == want), None)
            if not f:
                raise PrinterError("two colors can't come from one slot" if want in taken else f"that slot does not hold {c['material']} for a 0.4 mm nozzle")
        else:
            kept = next((f for f in free if [f["unit"], f["slot"]] == c.get("slot")), None)
            f = kept or min(free, key=lambda f: colors.far(f.get("color"), c["color"]), default=None)
            if not f:
                raise PrinterError(f"this print needs {len(todo)} slots with {c['material']}, and only {len(fits)} {'is' if len(fits) == 1 else 'are'} loaded")
        taken.append([f["unit"], f["slot"]])
        out[c["filament"]] = f
    if len({f["unit"] == 254 for f in out.values()}) > 1:
        raise PrinterError("the spool holder and the AMS can't be used in one print")
    return [{"filament": c["filament"], "wants": c["color"], "slot": [f["unit"], f["slot"]], **{k: f.get(k) for k in ("label", "material", "color")},
             "near": colors.far(f.get("color"), c["color"]) < NEAR} for c in plan["colors"] for f in [out[c["filament"]]]]


# ---- standing still while the app is replaced

_held, _sending, _sent = False, 0, 0.0


@either
def hold(on: bool) -> None:
    """While on, nothing new is started: the app is about to be replaced by a newer one."""
    global _held
    with _lock:
        _held = on


def _not_held() -> None:
    if _held:
        raise PrinterError("the app is being updated; try again in a minute")


@contextlib.contextmanager
def _sends():
    global _sending, _sent
    with _lock:
        _not_held()
        _sending += 1
    try:
        yield
    finally:
        with _lock:
            _sending, _sent = _sending - 1, time.time()


@either
def unfinished() -> str | None:
    """What would go wrong if the app stopped now, in words that follow "Waiting for". Not a print that runs: the printer does
    that by itself, and spools/track.py picks it up again. Nor heat: `recover` still switches it off in time."""
    with _lock:
        if _sending or time.time() - _sent < 60:                    # the printer takes a moment to say that it prints
            return "a print that is being sent"
    return None


@either
def request_start(name: str, job_dir: str, slot: list | None = None, slots: dict | None = None) -> dict:
    """`slot` for a print in one color; `slots`, {filament number: [unit, slot]}, for one with several."""
    _not_held()
    p = _get(name)
    if p["model"] not in STARTS:
        raise PermissionError(f"starting prints on the {p['model'].upper()} is not supported; use 'Open in Bambu Studio'")
    if not p.get("allow_start"):
        raise PermissionError("starting prints from this app is off for this printer. The switch is on the Printers screen")
    sliced = os.path.join(job_dir, "print.gcode.3mf")
    if not os.path.exists(sliced):
        raise FileNotFoundError("this job has not been sliced yet")
    with open(os.path.join(job_dir, "plan.json"), encoding="utf-8") as f:
        plan = json.load(f)
    if plan["printer"].lower() != p["model"]:
        raise PermissionError(f"this job was made for the {plan['printer']}, not {name} ({p['model'].upper()})")
    if plan.get("colors"):
        return _request_colors(name, job_dir, plan, sliced, match(_ready(link(name), p["model"]), plan, slots))
    f = _choose(_ready(link(name), p["model"]), plan["material"], slot)
    now = next((x.get("filament") for x in summary(name)["filaments"] if (x["unit"], x["slot"]) == (f["unit"], f["slot"])), None)
    made = plan.get("tuned_for")
    warning = f"This was made for {made}, but {f['label'].lower()} holds {now}. Get it ready again to match." if now and made and not brands.same(now, made) else None
    t = {"warning": warning, "id": secrets.token_hex(8), "printer": name, "sha256": _sha(sliced), "made": time.time(), "approved": False,
         "material": plan["material"], "slot": [f["unit"], f["slot"]],
         "filament": {k: f.get(k) for k in ("label", "material", "color")}}
    _save_ticket(job_dir, t)
    return {"ticket": t["id"], "printer": name, "filament": t["filament"], **({"warning": warning} if warning else {}),
            "status": "waiting for a person to approve it on the local page"}


def _request_colors(name: str, job_dir: str, plan: dict, sliced: str, chosen: list[dict]) -> dict:
    holds = {(x["unit"], x["slot"]): x.get("filament") for x in summary(name)["filaments"]}
    warnings = []
    for c, m in zip(plan["colors"], chosen, strict=True):
        now = holds.get(tuple(m["slot"]))
        if not m["near"]:
            warnings.append(f"{m['label']} is not the color you designed. Load the right one, choose another slot, or print it like this.")
        if now and c.get("tuned_for") and not brands.same(now, c["tuned_for"]):
            warnings.append(f"One color was made for {c['tuned_for']}, but {m['label'].lower()} holds {now}. Get it ready again to match.")
    t = {"warning": " ".join(warnings) or None, "id": secrets.token_hex(8), "printer": name, "sha256": _sha(sliced), "made": time.time(), "approved": False,
         "material": plan["material"], "slot": chosen[0]["slot"], "filament": {k: chosen[0][k] for k in ("label", "material", "color")},
         "filaments": chosen, "filaments_in_file": plan["filaments_in_file"]}
    _save_ticket(job_dir, t)
    return {"ticket": t["id"], "printer": name, "filament": t["filament"], "filaments": chosen, **({"warning": t["warning"]} if warnings else {}),
            "status": "waiting for a person to approve it on the local page"}


@either
def waiting(job_dir: str) -> dict | None:
    """A print someone (often an agent) asked for, that a person has not answered yet."""
    try:
        t = _ticket(job_dir)
    except (PermissionError, ValueError):
        return None
    if t["approved"] or time.time() - t["made"] > TICKET_TTL:
        return None
    return {"ticket": t["id"], "printer": t["printer"], "filament": t.get("filament"), **({"filaments": t["filaments"]} if t.get("filaments") else {}), **({"warning": t["warning"]} if t.get("warning") else {})}


@either
def refuse(job_dir: str) -> None:
    try:
        os.remove(os.path.join(job_dir, "ticket.json"))
    except FileNotFoundError:
        pass


@either
def approve(job_dir: str, ticket_id: str) -> dict:
    """Called by the page's button, and for an agent the person lets start prints."""
    t = _ticket(job_dir)
    if not secrets.compare_digest(t["id"], ticket_id) or time.time() - t["made"] > TICKET_TTL:
        raise PermissionError("that request is out of date; ask again")
    t["approved"] = True
    _save_ticket(job_dir, t)
    return {"approved": True}


@either
def start(job_dir: str) -> dict:
    with _sends():
        return _start(job_dir)


def _start(job_dir: str) -> dict:
    t = _ticket(job_dir)
    sliced = os.path.join(job_dir, "print.gcode.3mf")
    if not t["approved"]:
        raise PermissionError("a person has not approved this print yet")
    if time.time() - t["made"] > TICKET_TTL:
        raise PermissionError("the approval has expired; ask again")
    if _sha(sliced) != t["sha256"]:
        raise PermissionError("the print file changed after it was approved; ask again")
    p = _get(t["printer"])
    if not p.get("allow_start"):
        raise PermissionError("starting prints from here is off for this printer")
    l = link(t["printer"])
    _save_ticket(job_dir, {**t, "approved": False})       # one approval, one attempt; if sending fails they can press again
    s = _ready(l, p["model"])
    if t.get("filaments"):                                # still true since the approval?
        colored = [(m, _choose(s, m["material"], m["slot"])) for m in t["filaments"]]
        for m, f in colored:
            if f.get("color") != m["color"]:
                raise PrinterError(f"{f['label'].lower()} holds another color now; ask again")
    else:
        colored = [({"filament": 1}, _choose(s, t["material"], t["slot"]))]
    title = about(job_dir)["name"]
    going = {"printer": t["printer"], "job": os.path.basename(os.path.abspath(job_dir)), "title": title, "at": time.time()}
    try:
        return _send_and_start(job_dir, t, p, l, s, colored, title, going)
    except Exception as e:
        journal.note("prints.unsent", printer=t["printer"], error=e)
        raise
    finally:                                              # the person gets an answer. Only a restart leaves the note behind
        _note(_SENDING, t["printer"], None)


def _send_and_start(job_dir: str, t: dict, p: dict, l: Link, s: dict, colored: list, title: str, going: dict) -> dict:
    sliced = os.path.join(job_dir, "print.gcode.3mf")
    _note(_SENDING, t["printer"], {**going, "step": "file"})
    remote = f"{os.path.basename(os.path.abspath(job_dir))}-{t['sha256'][:8]}.gcode.3mf"
    built_in = s["storage"] == "built-in"
    (l.keep(sliced, remote) if built_in else l.upload(sliced, "/" + remote))
    try:
        os.remove(os.path.join(job_dir, "ticket.json"))
    except FileNotFoundError:                             # said no meanwhile, or pressed twice
        raise PermissionError("that request was canceled or already used; nothing was started") from None
    flat, pairs = [-1] * t.get("filaments_in_file", 1), [{"ams_id": 255, "slot_id": 255} for _ in range(t.get("filaments_in_file", 1))]
    for m, f in colored:                                  # one place for each filament in the file, also those it doesn't use
        [flat[m["filament"] - 1]], [pairs[m["filament"] - 1]] = print_slot(f)
    _count(t["printer"], title, sliced, colored)
    _note(_SENDING, t["printer"], {**going, "step": "start"})
    task = str(int(time.time()) % 2_000_000_000)          # a fresh number, or the printer may see a repeat of the last job
    try:
        l.command("print", "project_file", {
            "param": "Metadata/plate_1.gcode", "url": ("brtc://emmc/" if built_in else STARTS[p["model"]]) + remote, "file": remote, "md5": "",
            "project_id": task, "profile_id": "0", "task_id": task, "subtask_id": task, "subtask_name": title,
            "bed_type": "auto", "bed_leveling": True, "auto_bed_leveling": 1, "flow_cali": False, "extrude_cali_flag": 2,
            "vibration_cali": True, "layer_inspect": False, "timelapse": False,
            "use_ams": any(f["unit"] != 254 for _, f in colored), "ams_mapping": flat, "ams_mapping2": pairs}, timeout=30)
    except PrinterError as e:
        if "did not confirm" not in str(e):                # a clear no. Without an answer it may well be printing
            _count(t["printer"], None, sliced, colored)
        raise
    return {"started": title, "text": f"{t['printer']} accepted the print, using {' and '.join(f['label'] for _, f in colored)}. Watch the first layer."}


def _count(name: str, title: str | None, sliced: str, colored: list) -> None:
    """Tell the filament records what this print will use, before it starts, so a restart in between can't lose it. None takes it back."""
    try:
        from ..spools import api, track
        if title is None:
            track.expect(name, "", [])             # replaces what was expected; no print is ever called nothing
            return
        fed = {m["filament"]: track.slot_key(f) for m, f in colored}
        track.expect(name, title, [{"slot": fed.get(u["filament"], track.slot_key(colored[0][1])), "grams": u["grams"]} for u in api.usage_in_file(sliced)])
    except Exception as e:                  # counting filament must not stop a print
        journal.note("filament.uncounted", printer=name, error=e)
        print(f"filament use will not be counted: {e}", file=sys.stderr)


# ---- after a restart

_SENDING = "sending.json"            # {printer: {job, title, at, step}} while a file is on its way
_left: dict[str, dict] = {}          # the ones a restart cut off. Nothing is ever sent again by itself


@either
def recover() -> None:
    """Called once when the app itself starts, never by the command line or an agent's own process: heat still goes off, and a print that was being sent is not forgotten."""
    _left.clear()
    _left.update({k: v for k, v in _notes(_SENDING).items() if isinstance(v, dict)})
    for name, parts in _notes(_COOL).items():
        for part, at in (parts if isinstance(parts, dict) else {}).items():
            if part in ("nozzle", "bed") and isinstance(at, (int, float)):
                _cool_later(name, part, max(1.0, min(at - time.time(), HEAT_MINUTES * 60)))


@either
def cut_off() -> list[dict]:
    """Prints a restart interrupted while they were sent. `started` is "no", or "unclear" when the printer may have got the command."""
    out = []
    for name, x in list(_left.items()):
        with _lock:
            held = _links.get(name)
        s = held[1].summary() if held and held[1].online else {}
        if x.get("step") == "start" and s.get("busy") and s.get("job") == x.get("title"):
            seen_cut_off(name)                                # it did start, and shows as printing
            continue
        out.append({"printer": name, "job": x.get("job"), "title": x.get("title"), "at": x.get("at"), "started": "unclear" if x.get("step") == "start" else "no"})
    return out


@either
def seen_cut_off(name: str) -> None:
    if _left.pop(name, None):
        _note(_SENDING, name, None)
