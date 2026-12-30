"""One dispatcher for the page, the command line and the MCP server."""
from __future__ import annotations

import os
import re
import zipfile
from xml.etree import ElementTree

from . import ams, store, tags


def sync(printer: str) -> dict:
    """Ask the printer link (easy.printer) for a report. This package opens no connection itself."""
    from ..easy import printer as link
    return store.sync(printer, ams.parse_report(link.read(printer, "status")["text"]))


def sync_all() -> dict:
    from ..easy import printer as link
    done, problems = [], []
    for p in link.list_printers():
        try:
            done.append(sync(p["name"]))
        except (RuntimeError, TimeoutError, OSError) as e:
            problems.append({"printer": p["name"], "problem": str(e)})
    return {"refreshed": done, "problems": problems}


def usage_in_file(path: str, plate: int = 1) -> list[dict]:
    """Filament a sliced .gcode.3mf will use: [{filament, material, color, grams}], from the slicer's own numbers."""
    with zipfile.ZipFile(path) as z:
        try:
            info = z.getinfo("Metadata/slice_info.config")
        except KeyError:
            raise ValueError("that file has not been sliced") from None
        if info.file_size > 5_000_000:
            raise ValueError("that file's slice information is too big to be real")
        text = z.read(info)
    if b"<!DOCTYPE" in text or b"<!ENTITY" in text:
        raise ValueError("that file's slice information is not from a slicer")
    for p in ElementTree.fromstring(text).iter("plate"):
        index = next((m.get("value") for m in p.iter("metadata") if m.get("key") == "index"), "1")
        if index == str(plate):
            return [{"filament": int(f.get("id")), "material": f.get("type"), "color": f.get("color"),
                     "grams": float(f.get("used_g") or 0)} for f in p.iter("filament")]
    raise ValueError(f"that file has no sliced plate {plate}")


def use_file(d: dict) -> dict:
    """Charge a finished print. slots: which slot fed each filament in the file, {"1": "32:0"}."""
    use = usage_in_file(d["file"], int(d.get("plate") or 1))
    slots = {str(k): v for k, v in (d.get("slots") or {}).items()}
    missing = [u["filament"] for u in use if str(u["filament"]) not in slots]
    if missing:
        raise ValueError(f"say which slot fed filament {', '.join(map(str, missing))}")
    job = d.get("job") or os.path.basename(d["file"])
    return store.use_slots(d["printer"], job, [{"slot": slots[str(u["filament"])], "grams": u["grams"]} for u in use],
                           float(d.get("done", 1)))


ACTIONS = {
    "list": lambda d: store.overview(d.get("material"), d.get("need_g"), d.get("archived") or False),
    "get": lambda d: store.get(d["spool"]),
    "sync": lambda d: sync(d["printer"]) if d.get("printer") else sync_all(),
    "add": store.add,
    "adopt": lambda d: store.adopt(d["printer"], d["slot"], {k: v for k, v in d.items() if k not in ("printer", "slot")}),
    "update": lambda d: store.update(d["spool"], {k: v for k, v in d.items() if k != "spool"}),
    "place": lambda d: store.place(d["spool"], d["printer"], d["slot"]),
    "take-out": lambda d: store.take_out(d["spool"], d.get("location")),
    "weigh": lambda d: store.weigh(d["spool"], d.get("scale_g"), d.get("left_g")),
    "use": lambda d: store.use(d["spool"], d["grams"], d.get("job"), d.get("note")),
    "use-file": use_file,
    "dried": lambda d: store.dried(d["spool"]),
    "archive": lambda d: store.archive(d["spool"]),
    "restore": lambda d: store.archive(d["spool"], False),
    "tag": lambda d: tags.tag(d["spool"]),
    "address": lambda d: {"address": tags.link_base(d.get("address"))},
}


def run(action: str, d: dict | None = None) -> dict:
    if action not in ACTIONS:
        raise ValueError(f"unknown action {action!r}; choose one of {sorted(ACTIONS)}")
    try:
        return ACTIONS[action](d or {})
    except KeyError as e:
        raise ValueError(f"missing {e.args[0]}") from None


# ---- for a web server: GET /spools, /s/<key>, /api/spools[...]; POST /api/spools/<action>

PAGE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "page.html")
WEB_ACTIONS = set(ACTIONS) - {"use-file"}      # takes a file path, so it stays off the web


def is_page(path: str) -> bool:
    return path == "/spools" or re.fullmatch(r"/s/[0-9a-f]{10}k", path) is not None


def web_get(path: str) -> tuple[bytes, str] | dict:
    m = re.fullmatch(r"/api/spools/qr/([0-9a-f]{10}k)\.svg", path)
    if m:
        return tags.qr_svg(m[1]), "image/svg+xml"
    if path == "/api/spools":
        return {**store.overview(), "address": tags.link_base()}
    raise FileNotFoundError("not found")


def web_post(path: str, d: dict) -> dict:
    action = path.removeprefix("/api/spools/")
    if action not in WEB_ACTIONS:
        raise FileNotFoundError("not found")
    return run(action, d)
