"""Turn a Bambu printer's report into a list of slots.

Facts used here, from public notes on the printer's messages (OpenBambuAPI, and the H3C and
A1 sample reports in the MIT-licensed ha-bambulab project):
- a slot with no Bambu tag reports an all-zero tray_uuid, and its `remain` means nothing;
- both tags on one Bambu spool share a tray_uuid but have different tag_uid values;
- the H3C's nine-slot AMS 3H is unit 32, and a spool that bypasses slot k is virtual slot 255-k;
- bit 0 of a tray's `state` means a spool is there.
"""
from __future__ import annotations

import json
import re

RACK_SLOTS = 9


def parse_report(text: str) -> dict:
    """The raw report inside what easy.printer.read(name, "status") returns."""
    try:
        d = json.loads(text)
    except ValueError:
        raise RuntimeError("the printer sent something unreadable") from None
    if not isinstance(d, dict):
        raise RuntimeError("the printer sent something unreadable")
    if d.get("connected") is False or d.get("status") == "error":
        raise RuntimeError(str(d.get("error") or "the printer is not connected")[:300])
    raw = d.get("raw") or d.get("print") or d
    if not isinstance(raw, dict):
        raise RuntimeError("the printer sent something unreadable")
    return raw


def _int(v, default=None):
    try:
        return int(v)
    except (TypeError, ValueError):
        return default


def _num(v):
    try:
        f = float(v)
    except (TypeError, ValueError):
        return None
    return f if 0 <= f < 1e5 else None


def _color(v) -> str | None:
    """RRGGBBAA -> #RRGGBB. Fully transparent is how the printer says "not set"."""
    v = str(v or "").lstrip("#").upper()
    if not re.fullmatch(r"[0-9A-F]{6}([0-9A-F]{2})?", v) or v[6:] == "00":
        return None
    return "#" + v[:6]


def _tray(t: dict) -> dict:
    uuid = str(t.get("tray_uuid") or "").upper()
    uuid = uuid if uuid.strip("0") else None
    material = str(t.get("tray_type") or "").strip() or None
    state = _int(t.get("state"))
    present = bool(state & 1) if state is not None else material is not None
    out = {"present": present, "material": material, "color": _color(t.get("tray_color")),
           "bambu_id": str(t.get("tray_info_idx") or "") or None,
           "name": str(t.get("tray_sub_brands") or "").strip() or None, "uuid": uuid,
           "more_colors": [c for c in map(_color, (t.get("cols") or [])[1:6]) if c], "left_g": None, "net_g": None}
    if uuid:
        out["net_g"] = _num(t.get("tray_weight")) or None
        pct = _num(t.get("remain"))
        out["left_g"] = _num(t.get("remain_g"))
        if out["left_g"] is None and pct is not None and pct <= 100 and out["net_g"]:
            out["left_g"] = round(pct * out["net_g"] / 100, 1)
    return out


def slots(report: dict) -> list[dict]:
    """Every slot, filled or empty. Raises if the report says nothing about an AMS or spool."""
    ams = report.get("ams")
    ams = ams if isinstance(ams, dict) else {}
    units = [u for u in ams.get("ams") or [] if isinstance(u, dict) and _int(u.get("id")) is not None]
    vir = report.get("vir_slot")
    vir = [v for v in (vir if isinstance(vir, list) else []) if isinstance(v, dict)]
    if not vir and isinstance(report.get("vt_tray"), dict):
        vir = [report["vt_tray"]]
    if not units and not vir:
        raise RuntimeError("the printer has not said anything about its filament yet; try again in a moment")
    bits = _int_hex(ams.get("tray_exist_bits"))

    out, rack = [], None
    for u in sorted(units, key=lambda u: _int(u["id"])):
        uid = _int(u["id"])
        trays = {_int(t.get("id")): t for t in u.get("tray") or [] if isinstance(t, dict)}
        zones = [z for z in u.get("zone_info") or [] if isinstance(z, dict)]
        is_rack = bool(zones) and any((k or 0) > 3 for k in trays)
        count = RACK_SLOTS if is_rack else 1 if uid >= 128 else 4
        prefix = "Slot " if len(units) == 1 else f"AMS {chr(65 + uid) if uid < 26 else uid} slot "
        for i in range(count):
            s = _tray(trays.get(i, {}))
            if count == 4 and uid < 8 and bits is not None:
                s["present"] = bool(bits >> (uid * 4 + i) & 1)
            zone = next((z for z in zones if i in [_int(x) for x in z.get("zone_slots") or []]), u)
            s.update(slot=f"{uid}:{i}", label=f"{prefix}{i + 1}",
                     humidity=_int(zone.get("humidity_raw")),
                     # on the AMS 3H only the two-slot zone has a heater
                     can_dry=len(zone.get("zone_slots") or []) == 2 if is_rack else None)
            out.append(s)
        if is_rack:
            rack = uid
    by_key = {s["slot"]: s for s in out}

    for v in vir:
        vid, t = _int(v.get("id")), _tray(v)
        # an external holder has no sensor: the printer only knows what someone told it
        if vid is None or not t["material"]:
            continue
        k = 255 - vid
        bay = by_key.get(f"{rack}:{k}") if rack is not None else None
        if bay is not None and not bay["present"]:
            bay.update(t, present=True)
            continue
        label = f"External holder {k + 1}" if len(vir) > 1 else "External holder"
        out.append({**t, "present": True, "slot": f"ext:{vid}", "label": label, "humidity": None, "can_dry": None})
    for s in out:
        if not s["present"]:     # an emptied slot can keep the last spool's details
            s.update(material=None, color=None, bambu_id=None, name=None, uuid=None, more_colors=[], left_g=None, net_g=None)
    return out


def _int_hex(v):
    try:
        return int(str(v), 16) if v is not None else None
    except ValueError:
        return None


def signature(slot: dict) -> str:
    """What we can see of the spool in a slot. If this changes, it may be another spool."""
    return "|".join(str(slot.get(k) or "") for k in ("uuid", "bambu_id", "material", "color"))
