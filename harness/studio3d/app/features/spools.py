"""Filament: what you own, where it is, how much is left."""
from __future__ import annotations

import os

from ... import know
from ...spools import api, catalog, store, track
from ..agents import Call
from ..web import Feature, Request, Tool, number, one_of, text, whole, yes


def _spools(req: Request) -> dict:
    if req.method in ("GET", "HEAD"):
        return api.web_get(req.path)
    if req.path == "/api/spools/photo":
        return store.find_photo(req.body)
    return api.web_post(req.path, req.json())


# ---- for agents

SPOOL = {"type": ["string", "integer"], "description": "spool number"}
EVENTS = {"weighed": "weigh", "used": "use", "dried": "dried", "archived": "archive", "restored": "restore"}


def _t_list(call: Call, refresh: bool = False, **d) -> dict:
    note = api.run("sync") if refresh else None
    return {**api.run("list", d), **({"refresh": note} if note else {})}


def _t_save(call: Call, **d) -> dict:
    return api.run("update" if d.get("spool") else "adopt" if d.get("slot") else "add", d)


def _t_catalog(call: Call, brand: str | None = None, line: str | None = None, material: str | None = None, color: str | None = None) -> dict:
    """Types of a brand, and the colors of the ones asked for, so an answer stays small."""
    d, k = catalog.public(), catalog.key
    out = []
    for b in d["brands"]:
        if brand and k(b["brand"]) != k(brand):
            continue
        for x in b["lines"]:
            if (line and k(x["line"]) != k(line)) or (material and not store.same_kind(x["material"], material)):
                continue
            colors = [c for c in x["colors"] if not color or k(color) in k(c["name"])]
            if color and not colors:
                continue
            out.append({"brand": b["brand"], **{f: x[f] for f in ("line", "material", "finish", "print")},
                        "colors": colors if line or color else len(colors)})
    return {"types": out}


def _t_place(call: Call, **d) -> dict:
    return api.run("place" if d.get("slot") else "take-out", d)


def _t_log(call: Call, event: str, **d) -> dict:
    return api.run(EVENTS[event], d)


def _t_done(call: Call, job: str | None = None, file: str | None = None, run: str | None = None, **d) -> dict:
    if (job is None) == (file is None):
        raise ValueError("give either job or file")
    path = os.path.join(call.app.job_dir(job), "print.gcode.3mf") if job else call.file(file)
    if not os.path.isfile(path):
        raise FileNotFoundError("that job has not been sliced")
    return api.run("use-file", {**d, "file": path, "job": run or job or file})


FEATURE = Feature("spools", {"* /api/spools": _spools, "* /api/spools/*": _spools}, start=track.watch, tools=[
    Tool("spools_list", "The person's filament: every spool, grams left, where it is, and what is in each printer slot. need_g finds "
         "spools with enough for a print. refresh asks the printers first. `stock` counts each filament: in_printer, open and sealed (unopened) spools, and grams. The app "
         "follows swaps by itself: `guess` true means it worked out which spool is in, so confirm with spools_place when it matters. A slot with "
         "`spool: null` holds a spool nobody has named; ask which one it is (`maybe` lists likely ones), never guess. `owed` are grams that come off "
         "once it has a name, `unclaimed` prints whose spool had already left (spools_claim), and `out_at` a spool that just came out, so ask where it is kept. "
         "`questions` are finished prints whose use nobody has counted: ask the person, then spools_answer.", _t_list,
         {"material": text(), "need_g": number(), "refresh": yes(), "archived": yes("the finished ones instead")}, kind="read"),
    Tool("filament_advice", know.ADVICE, lambda call, **d: know.filament_advice(**d),
         {"use": one_of(know.USES), "mix": know.MIX, "printer": text("a saved printer's name, to know what is loaded in it"),
          "need_g": number("grams the print takes"), "material": text("what they have in mind now")}, kind="read"),
    Tool("filament_catalog", "What SUNLU, ELEGOO and Bambu Lab sell: types with their usual temperatures, and named colors with hex values. "
         "Give a line or a color to see the colors themselves.", _t_catalog, {"brand": text(), "line": text(), "material": text(), "color": text("part of a color name")}, kind="read"),
    Tool("filament_find_code", "Which filament a barcode or product number on a box stands for. `sure` false: only the product part of the number matched, so ask before using it. Empty `found`: ask what it is, then pass the code "
         "to spools_save and it is remembered.", lambda call, code: api.run("find", {"code": code}), {"code": text()}, ("code",), "read"),
    Tool("spools_places", "The person's own storage places (shelf, dry box). `new` alone adds one, `name` with `new` renames, `name` alone removes it and "
         "leaves its spools without a place, so only when they ask. Put a spool in one with spools_save `location`.",
         lambda call, name=None, new=None: api.run("place-names", {"name": name, "new": new}), {"name": text(), "new": text()}, needs="filament"),
    Tool("spools_get", "One spool with its history.", lambda call, spool: api.run("get", {"spool": spool}), {"spool": SPOOL}, ("spool",), "read"),
    Tool("spools_save", "Add spools (no `spool`) or change one. all: true changes every identical spool too, except its amount, place and notes. `count` adds several identical ones. To add the spool already sitting in "
         "a slot, pass printer and slot; material and color come from the printer. Leave brand out if unknown. With brand, line and name as "
         "filament_catalog gives them, or a code from the box, the rest is filled in; an unknown code is remembered for this filament.", _t_save,
         {"spool": {**SPOOL, "description": "to change an existing one"}, "material": text(), "color": text("#RRGGBB"),
          "more_colors": {"type": "array", "items": text(), "description": "other colors on a mixed-color spool"},
          "finish": one_of(catalog.FINISHES, "clear is see-through; split is two or more colors side by side; gradient changes along the spool"),
          "brand": text(), "line": text("the type on the box, like PLA Matte or Silk PLA+"), "name": text("color name on the box"),
          "code": text("barcode or product number on the box"),
          "label": {"type": "object", "description": "printing advice on the box, which beats the catalog: {nozzle: [{speed: [50, 100] mm/s or null, "
                    "c: [230, 240]}], bed_c: [60, 70], dry: {temp_c, hours}}. Leave out what it does not say."}, "net_g": number("filament on a full spool, default 1000"),
          "left_g": number("filament left when adding"), "empty_g": number("weight of the bare spool"), "location": text(), "spot": text("exact spot in that place, only if they want one"), "all": yes(),
          "notes": text(), "count": whole(), "printer": text(), "slot": text("as spools_list names it, like 0:1")}, needs="filament"),
    Tool("spools_place", "Record which spool is in a printer slot, or that it was taken out (no slot). A note only: it changes nothing "
         "on the printer. Pass on any `warning`.", _t_place,
         {"spool": SPOOL, "printer": text(), "slot": text(), "location": text("where it went when taken out")}, ("spool",), needs="filament"),
    Tool("spools_log", "Record what happened to a spool: weighed (scale_g with the spool on the scale, or left_g), used (grams; pass job so "
         "it is counted once), dried, archived (finished), restored.", _t_log,
         {"spool": SPOOL, "event": one_of(EVENTS), "scale_g": number(), "left_g": number(), "grams": number(), "job": text()},
         ("spool", "event"), needs="filament"),
    Tool("spools_print_done", "Subtract a print from the right spools, using the grams in its sliced file. The app does this by itself for prints it "
         "started. Give a `job` from prints_list, or a sliced .gcode.3mf `file`. slots says which slot fed each filament number. "
         "done is the share printed (0-1) if it stopped early. Safe to repeat for the same `run`.", _t_done,
         {"job": text(), "file": text(), "printer": text(), "slots": {"type": "object", "additionalProperties": text(), "description": 'e.g. {"1": "32:0"}'},
          "run": text("unique name for this print run; needed if the same job is printed twice"), "plate": whole(), "done": number()},
         ("printer", "slots"), needs="filament"),
    Tool("spools_answer", "Answer one of the `questions` from spools_list with the grams the person says each spool used. Without grams it is skipped.",
         lambda call, **d: api.run("print-used", d),
         {"print": whole(), "grams": {"type": "object", "additionalProperties": number(), "description": '{"spool number": grams}'}}, ("print",), needs="filament"),
    Tool("spools_count", "How many unopened spools there are of the same filament as `spool`. The app adds or takes away spools to match, so \"I have five more\" is one call. "
         "location moves all the unopened ones there.", lambda call, **d: api.run("count", d), {"spool": SPOOL, "sealed": whole("unopened ones there are now, in all"), "location": text()}, ("spool",), needs="filament"),
    Tool("spools_claim", "Which spool a print in `unclaimed` used, as the person says. Without spool it is forgotten.", lambda call, **d: api.run("claim", d),
         {"owed": whole("its id"), "spool": SPOOL}, ("owed",), needs="filament"),
    Tool("spools_tag", "What to write on an NFC sticker for a spool, so a phone opens its page.", lambda call, spool: api.run("tag", {"spool": spool}),
         {"spool": SPOOL}, ("spool",), "read"),
])
