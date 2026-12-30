"""Turn raw printer reports into one plain dictionary. No network here."""
from __future__ import annotations

from .words import explain

STATES = {"IDLE": "Ready", "PREPARE": "Getting ready", "SLICING": "Getting ready", "RUNNING": "Printing",
          "PAUSE": "Paused", "FINISH": "Finished", "FAILED": "Stopped or failed"}
BUSY = {"PREPARE", "SLICING", "RUNNING", "PAUSE"}
SPEEDS = {1: "silent", 2: "standard", 3: "sport", 4: "ludicrous"}
LEVELS = {1: "fatal", 2: "serious", 3: "common", 4: "info"}
# report type number -> (name, slots reported in tray_exist_bits starting at)
UNITS = {1: "AMS", 2: "AMS lite", 3: "AMS 2 Pro", 4: "AMS HT", 5: "AMS lite", 6: "AMS 3H", 7: "AMS"}


def merge(old, new):
    """Some printers send only what changed. Lists of things with ids merge by id; other lists replace."""
    if isinstance(old, dict) and isinstance(new, dict):
        return {**old, **{k: merge(old[k], v) if k in old else v for k, v in new.items()}}
    if isinstance(old, list) and isinstance(new, list) and new and all(isinstance(x, dict) and "id" in x for x in new + old):
        by = {str(x["id"]): x for x in old}
        for x in new:
            k = str(x["id"])
            # an emptied slot is sent as little more than its id
            by[k] = x if "tray_type" in by.get(k, {}) and "tray_type" not in x and set(x) <= {"id", "state"} \
                else merge(by.get(k, {}), x)
        return list(by.values())
    return new


def _num(v, cast=float, default=None):
    try:
        return cast(v)
    except (TypeError, ValueError):
        return default


def _hex(v) -> int | None:
    try:
        return int(str(v), 16)
    except ValueError:
        return None


def _pair(packed) -> list | None:
    """Newer printers pack 'now' and 'target' into one number."""
    v = _num(packed, int)
    return None if v is None else [v & 0xFFFF, (v >> 16) & 0xFFFF]


def _temps(p: dict) -> dict:
    dev = p.get("device") or {}
    out = {}
    ext = dev.get("extruder") or {}
    infos = {i.get("id"): i for i in ext.get("info") or []}
    cur = infos.get((_num(ext.get("state"), int, 0) >> 4) & 0xF)
    out["nozzle"] = _pair(cur.get("temp")) if cur else [_num(p.get("nozzle_temper")), _num(p.get("nozzle_target_temper"))]
    bed = ((dev.get("bed") or {}).get("info") or {}).get("temp")
    out["bed"] = _pair(bed) if bed is not None else [_num(p.get("bed_temper")), _num(p.get("bed_target_temper"))]
    ctc = ((dev.get("ctc") or {}).get("info") or {}).get("temp")
    if ctc is not None:
        out["chamber"] = _pair(ctc)
    elif "chamber_temper" in p:
        out["chamber"] = [_num(p["chamber_temper"]), None]
    return {k: v for k, v in out.items() if v and v[0] is not None}


def _bit(kind: int, unit: int, slot: int) -> int:
    return {4: 16 + unit - 128, 5: 24, 6: 28, 7: 37}.get(kind, unit * 4) + slot


def _active(p: dict) -> tuple[int, int] | None:
    """(unit, slot) feeding the nozzle now."""
    ext = (p.get("device") or {}).get("extruder") or {}
    cur = (_num(ext.get("state"), int, 0) >> 4) & 0xF
    for i in ext.get("info") or []:
        if i.get("id") == cur and _num(i.get("snow"), int) is not None:
            v = int(i["snow"])
            return None if v & 0xFF == 0xFF else ((v >> 8) & 0xFF, v & 0xFF)
    now = _num((p.get("ams") or {}).get("tray_now"), int, 255)
    if now == 255:
        return None
    units = (p.get("ams") or {}).get("ams") or []
    if len(units) == 1 and (_hex(units[0].get("info")) or 0) & 0xF == 6:
        return _num(units[0].get("id"), int, 0), now          # the AMS 3H reports its slot bare
    return (254, 0) if now == 254 else (now, 0) if now >= 128 else divmod(now, 4)


def filaments(p: dict) -> tuple[list[dict], list[dict]]:
    ams = p.get("ams") or {}
    exist, active = _hex(ams.get("tray_exist_bits")), _active(p)
    slots, units = [], []
    many = len(ams.get("ams") or []) > 1
    for n, u in enumerate(ams.get("ams") or [], 1):
        uid = _num(u.get("id"), int, 0)
        info = _hex(u.get("info")) if "info" in u else None
        kind = info & 0xF if info is not None else 1
        zones = u.get("zone_info") or [u]
        units.append({"unit": uid, "name": UNITS.get(kind, "AMS"),
                      "kind": kind, "zones": [{"zone": z.get("zone_id"), "slots": sorted(int(s) + 1 for s in z.get("zone_slots", [])) or None,
                                 "humidity_percent": _num(z.get("humidity_raw"), int), "temp": _num(z.get("temp")),
                                 "drying_minutes_left": _num(z.get("dry_time"), int, 0)} for z in zones]})
        for t in u.get("tray") or []:
            slot = _num(t.get("id"), int, 0)
            there = bool(exist >> _bit(kind, uid, slot) & 1) if exist is not None else bool(t.get("tray_type"))
            slots.append({"unit": uid, "slot": slot, "kind": kind,
                          "label": f"{UNITS.get(kind, 'AMS')} {n} slot {slot + 1}" if many else f"Slot {slot + 1}",
                          "loaded": there, "active": active == (uid, slot), **(_spool(t) if there else {})})
    ext = p.get("vt_tray") or next(iter(p.get("vir_slot") or []), None)
    if ext and ext.get("tray_type"):
        slots.append({"unit": 254, "slot": 0, "kind": 0, "label": "Spool holder", "loaded": True,
                      "active": bool(active and active[0] in (254, 255)), **_spool(ext)})
    return slots, units


def _spool(t: dict) -> dict:
    tagged = set(str(t.get("tag_uid") or "0")) != {"0"}     # only tagged Bambu spools report what is left
    left = _num(t.get("remain"), int, -1)
    full = _num(t.get("tray_weight"), int, 0)               # a real H3C says -1 for "no idea"
    return {"material": t.get("tray_type") or None, "name": t.get("tray_sub_brands") or None,
            "color": "#" + t["tray_color"][:6].lower() if t.get("tray_color") else None,
            "remaining_percent": left if tagged and left >= 0 else None,
            "filament_id": t.get("tray_info_idx") or None, "spool_grams": full if full > 0 else None}
    # spool tag ids stay out: this goes to the page and to agents. spools/ reads them from `.raw`


def print_slot(f: dict) -> tuple[list, list]:
    """How the print command names one filament slot: (flat number, unit and slot)."""
    if f["unit"] == 254:
        return [-1], [{"ams_id": 255, "slot_id": 0}]
    flat = f["unit"] if f["kind"] == 4 else _bit(f["kind"], f["unit"], f["slot"])
    return [flat], [{"ams_id": f["unit"], "slot_id": f["slot"]}]


def developer_mode(p: dict) -> bool | None:
    """False means the printer only obeys Bambu's own apps. None means it has not said."""
    fun = _hex(p.get("fun")) if p.get("fun") else None
    return None if fun is None else not fun & 0x20000000


def storage(p: dict) -> str | None:
    """Where a file we send goes: ok (a USB drive or memory card), built-in, missing or unusable. None means it has not said."""
    if p.get("sdcard") is not True and p.get("fun2") and _hex(p["fun2"]) & 1:       # can print from its own storage
        return "built-in"
    if p.get("sdcard") is False:
        return "missing"
    flag = _num(p.get("home_flag"), int)
    if flag is not None and flag >> 8 & 3 > 1:               # there, but broken or read-only
        return "unusable"
    return "ok" if p.get("sdcard") else None


def hotends(p: dict) -> dict[int, float]:
    """Rack position (0-8) -> nozzle size, on printers with a rack."""
    out = {}
    for n in ((p.get("device") or {}).get("nozzle") or {}).get("info") or []:
        i, d = _num(n.get("id"), int, -1), _num(n.get("diameter"))
        if i >= 16 and d:
            out[i - 16] = d
    return out


def problems(p: dict, serial: str | None = None) -> list[dict]:
    out = []
    for h in p.get("hms") or []:
        a, c = _num(h.get("attr"), int), _num(h.get("code"), int)
        if a is None or c is None:
            continue
        code = f"{a >> 16:04X}_{a & 0xFFFF:04X}_{c >> 16:04X}_{c & 0xFFFF:04X}"
        out.append({"code": code, "level": LEVELS.get(c >> 16, "unknown"),
                    "help": f"https://wiki.bambulab.com/en/x1/troubleshooting/hmscode/{code}"})
    e = _num(p.get("print_error"), int, 0)
    if e:
        out.append({"code": f"{e >> 16:04X}-{e & 0xFFFF:04X}", "level": "print error",
                    "help": "Read the message on the printer's screen."})
    for x in out:
        if said := explain(x["code"], serial):
            x["help"] = said
    return sorted(out, key=lambda x: x["level"] != "print error")       # what stopped the print goes first


def summary(p: dict, serial: str | None = None) -> dict:
    """The one shape the page and agents see."""
    raw = str(p.get("gcode_state") or "").upper()
    busy = raw in BUSY
    slots, units = filaments(p)
    cam = (p.get("ipcam") or {}).get("rtsp_url")
    light = next((x.get("mode") for x in p.get("lights_report") or [] if x.get("node") == "chamber_light"), None)
    probs = problems(p, serial)
    layer, total = _num(p.get("layer_num"), int), _num(p.get("total_layer_num"), int)
    s = {"state": raw or "UNKNOWN", "state_text": STATES.get(raw, "Unknown"), "busy": busy,
         "job": (p.get("subtask_name") or p.get("gcode_file") or None) if raw not in ("", "IDLE") else None,
         "progress_percent": _num(p.get("mc_percent"), int) if busy and raw != "PREPARE" else None,   # it jumps while heating
         "minutes_left": _num(p.get("mc_remaining_time"), int) if busy else None,
         "layer": layer if busy and raw != "PREPARE" and not (layer and total and layer > total) else None,   # else the last job's
         "layers": total if busy else None,
         "temps": _temps(p), "speed": SPEEDS.get(_num(p.get("spd_lvl"), int)), "light": light,
         "nozzle_mm": _num(p.get("nozzle_diameter")), "wifi": p.get("wifi_signal"),
         "developer_mode": developer_mode(p), "hotends": hotends(p),
         "plate_check": (p.get("xcam") or {}).get("buildplate_marker_detector"),
         "storage": storage(p),
         "rtsp": cam if cam and cam != "disable" else None,
         "filaments": slots, "filament_units": units, "problems": probs}
    s["text"] = describe(s)
    return s


def describe(s: dict) -> str:
    lines = [s["state_text"] + (f": {s['job']}" if s["job"] else "")]
    if s["busy"] and s["progress_percent"] is not None:
        left = s["minutes_left"]
        lines.append(f"{s['progress_percent']}% done" + (f", about {left // 60}h {left % 60}m left" if left else "")
                     + (f", layer {s['layer']} of {s['layers']}" if s["layers"] and s["layer"] is not None else ""))
    for k, (now, want) in s["temps"].items():
        lines.append(f"{k.capitalize()} {now:.0f}°C" + (f" (heading to {want:.0f}°C)" if want else ""))
    for x in s["problems"]:
        lines.append(f"Problem {x['code']} ({x['level']}): {x['help']}")
    return "\n".join(lines)


def describe_filaments(s: dict) -> str:
    out = []
    for f in s["filaments"]:
        what = " ".join(x for x in (f.get("name") or f.get("material") or "unknown filament", f.get("color")) if x)
        left = f.get("remaining_percent")
        out.append(f"{f['label']}: " + (what + (f", {left}% left" if left is not None else "") if f["loaded"] else "empty")
                   + ((" (in use)" if s["busy"] else " (last used)") if f["active"] else ""))
    for u in s["filament_units"]:
        for z in u["zones"]:
            where = "slots " + ", ".join(map(str, z["slots"])) if z["slots"] else u["name"]
            if z["humidity_percent"] is not None:
                out.append(f"Humidity in {where}: {z['humidity_percent']}%")
            if z["drying_minutes_left"]:
                out.append(f"Drying {where}: {z['drying_minutes_left']} minutes left")
    return "\n".join(out) or "No filament reported."
