"""Saved printers: live status, camera and everyday controls."""
from __future__ import annotations

import json
import os
import time

from ... import notices
from ...bambu.discover import at, find
from ...easy import printer
from ..agents import Call, picture
from ..web import Feature, Request, Response, Tool, one_of, number, text, whole


def _live(req: Request) -> Response:
    """Server-sent events: the printer summary, each time it changes."""
    name = req.query.get("name", "")
    link = printer.link(name)

    def events():
        seen = -1
        while True:
            seen = link.wait_change(seen)
            yield f"data: {json.dumps({'name': name, **printer.summary(name)})}\n\n".encode()
            if not link.online:
                return               # the page reconnects, which reopens the link
    return Response(b"", "text/event-stream", stream=events())


def _video(req: Request) -> Response:
    """Moving picture for an <img>."""
    name = req.query.get("name", "")
    frames = printer.link(name).video(printer._get(name)["model"])
    first = next(frames)             # so a camera that won't start is an error, not a broken picture

    def parts():
        img = first
        try:
            while True:
                yield b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: %d\r\n\r\n" % len(img) + img + b"\r\n"
                img = next(frames)
        finally:
            frames.close()
    return Response(b"", "multipart/x-mixed-replace; boundary=frame", stream=parts())


def _save(req: Request) -> dict:
    """The printer must accept the access code first, or nothing changes."""
    d = req.json()
    name, before = str(d["name"]).strip(), printer.load_config()
    if name in before["printers"]:
        raise ValueError(f"you already have a printer called {name}. Pick another name")
    r = printer.save_printer(name, d["model"], d["host"], d["serial"], d["access_code"])
    try:
        printer.read(name, "status")
    except Exception:
        remove(name)
        raise
    return r


def remove(name: str) -> dict:
    r = printer.remove_printer(name)                  # in Rust, which knows nothing of notices
    notices.removed(name)
    return r


def _report(req: Request) -> Response:
    """What the printer says, for whoever looks into a problem. Serial, codes, network, tags and names are left out."""
    name = req.query.get("name", "")
    model = printer._get(name)["model"]
    return Response(printer.link(name).report().encode(), "application/json", headers={"Content-Disposition": f'attachment; filename="{model}-report.json"'})


def _allow(req: Request) -> dict:
    """A person lets this app start prints on a printer. Every print still needs their yes."""
    d = req.json()
    return printer.allow(d["name"], d.get("on") is True)


def _read(req: Request) -> dict:
    d = req.json()
    if d["what"] == "camera":
        job = os.path.join(req.app.out, "camera")
        os.makedirs(job, exist_ok=True)
        printer.read(d["name"], "camera", os.path.join(job, "camera.jpg"))
        return {"image": "/files/camera/camera.jpg"}
    return printer.read(d["name"], d["what"])


def _plate(req: Request) -> dict:
    """A person asks Claude to look at the plate. This sends one picture to Anthropic, so it is only ever a button."""
    from ...maker import look
    name = req.json()["name"]
    return look.plate(printer.link(name).snapshot(printer._get(name)["model"]))


def _stop(req: Request) -> dict:
    d = req.json()
    return printer.stop(d["name"], d["action"])


def _control(req: Request) -> dict:
    d = req.json()
    return printer.control(d["name"], d["action"], d.get("value"))


def _hands_on(req: Request) -> dict:
    """Heating, fans and moving. A person's button only: not a private route, not an MCP tool."""
    d = req.json()
    return printer.hands_on(d["name"], d["action"], d.get("value"))


def _filament(req: Request) -> dict:
    d = req.json()
    return printer.set_filament(d["name"], int(d["unit"]), int(d["slot"]), d["material"], d["color"])


def _cut_off(req: Request) -> dict:
    """Prints that were being sent when the app stopped. The page links to a print only when it is this person's."""
    return {"prints": [{**x, "job": x["job"] if x["job"] and os.path.isfile(os.path.join(req.app.out, os.path.basename(x["job"]), "plan.json")) else None}
                       for x in printer.cut_off()]}


def _seen_cut_off(req: Request) -> dict:
    printer.seen_cut_off(str(req.json()["printer"]))
    return {"seen": True}


def _discover(req: Request) -> dict:
    """Everything found on the network, or the one printer at an address. Never needs the access code."""
    host = req.json().get("host")
    hint = (req.headers.get("X-Forwarded-Host") or "").rsplit(":", 1)[0]       # how the person's browser reaches us, useful in Docker
    known = printer.saved_serials()
    return {"printers": [{**p, "saved": p["serial"] in known} for p in ([at(host)] if host else find((hint,)))]}


# ---- for agents

def _t_list(call: Call) -> dict:
    from ...maker import shop
    r = shop.my_printers(None)
    return r if r["printers"] else {**r, "add_one_at": call.page("/printers")}


def _t_status(call: Call, printer: str, wait_s: float = 0) -> dict:
    link = _printer.link(printer)
    first, end = _seen(link.summary()), time.time() + min(wait_s, 40)
    version = link.version
    while (left := end - time.time()) > 0 and _seen(link.summary()) == first and link.online:
        version = link.wait_change(version, left)
    s = _printer.summary(printer)
    s.pop("rtsp", None)
    return {"printer": printer, "model": _printer._get(printer)["model"], **s}


def _seen(s: dict) -> tuple:
    return s["state"], s["job"], s["layer"], [p["code"] for p in s["problems"]]


def _t_camera(call: Call, printer: str) -> list:
    job = os.path.join(call.app.out, "camera")
    os.makedirs(job, exist_ok=True)
    return [picture(_printer.read(printer, "camera", os.path.join(job, "agent.jpg"))["path"])]


def _t_control(call: Call, printer: str, action: str, value: str | None = None) -> dict:
    return _printer.control(printer, action, value)


def _t_slot(call: Call, printer: str, unit: int, slot: int, material: str, color: str) -> dict:
    return _printer.set_filament(printer, unit, slot, material, color)


def _t_find(call: Call, address: str | None = None) -> dict:
    known = _printer.saved_serials()
    return {"printers": [{**p, "saved": p["serial"] in known} for p in ([at(address)] if address else find())], "add_one_at": call.page("/printers")}


_printer = printer          # `printer` is also what the tools call their input


FEATURE = Feature("printers", {
    "GET /api/printers": lambda r: {"printers": printer.list_printers(), "materials": sorted(printer.FILAMENT_IDS)},
    "GET /api/printers/now": lambda r: {"printers": printer.now()},
    "POST /api/printer/remove": lambda r: remove(r.json()["name"]),
    "GET /api/printer/live": _live,
    "GET /api/printer/camera.mjpg": _video,
    "GET /api/printer/report": _report,
    "POST /api/printer/save": _save,
    "POST /api/printer/allow": _allow,
    "POST /api/printer/read": _read,
    "POST /api/printer/plate": _plate,
    "POST /api/printer/stop": _stop,
    "POST /api/printer/control": _control,
    "POST /api/printer/hands-on": _hands_on,
    "POST /api/printer/filament": _filament,
    "POST /api/printer/discover": _discover,
    "GET /api/printer/cut-off": _cut_off,
    "POST /api/printer/cut-off": _seen_cut_off,
}, start=lambda app: printer.recover(), tools=[
    Tool("printers_list", "The person's saved printers and what each is doing now. They add printers and type access codes themselves, on the app's Printers page.",
         _t_list, kind="read"),
    Tool("printer_status", "Everything one printer reports: state, progress, minutes left, layer, temperatures, problems with "
         "help, speed, light, and the filament in every slot. To watch a print, pass `wait_s`: it answers early when the "
         "state, layer or problems change.", _t_status,
         {"printer": text(), "wait_s": number("up to 40", minimum=0, maximum=40)}, ("printer",), "read"),
    Tool("printer_camera", "A picture from the printer's camera, taken now. Look at it to check on a print or see what went wrong.",
         _t_camera, {"printer": text()}, ("printer",), "read", needs="prints"),
    Tool("printer_control", "Pause, resume or cancel the print, leave out a model that failed, change speed or light, or dry filament. Pause freely if a print is "
         "clearly failing. The rest only when the person asked. Done only if the result says the printer confirmed it.", _t_control,
         {"printer": text(), "action": one_of(printer.CONTROLS),
          "value": text(". ".join(f"{k}: {v}" for k, v in printer.CONTROLS.items() if v))},
         ("printer", "action"), "careful", needs="prints"),
    Tool("printer_set_slot", "Tell a printer which generic filament and color is in a slot. Only when the person said what is in it.",
         _t_slot, {"printer": text(), "unit": whole("from printer_status filaments"), "slot": whole(),
                   "material": one_of(sorted(printer.FILAMENT_IDS)), "color": text("#rrggbb")},
         ("printer", "unit", "slot", "material", "color"), needs="filament"),
    Tool("printers_find", "Look for Bambu printers on the network, or at one address. Takes several seconds. The person adds one on the app's Printers page.",
         _t_find, {"address": text("IP address, if it is known")}, kind="read", needs="admin"),
])
