"""Saved printers: live status, camera and everyday controls."""
from __future__ import annotations

import json
import os

from ...bambu.discover import at, find
from ...easy import printer
from ..web import Feature, Request, Response


def _live(req: Request) -> Response:
    """Server-sent events: the printer summary, each time it changes."""
    name = req.query.get("name", "")
    link = printer.link(name)

    def events():
        seen = -1
        while True:
            seen = link.wait_change(seen)
            yield f"data: {json.dumps({'name': name, **link.summary()})}\n\n".encode()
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
        printer.remove_printer(name)
        raise
    return r


def _allow(req: Request) -> dict:
    """A person lets this app start prints on a printer. Every print still needs their yes."""
    d = req.json()
    printer._get(d["name"])
    cfg = printer.load_config()
    cfg["printers"][d["name"]]["allow_start"] = d.get("on") is True
    printer._write(cfg)
    return {"allow_start": d.get("on") is True}


def _read(req: Request) -> dict:
    d = req.json()
    if d["what"] == "camera":
        job = os.path.join(req.app.out, "camera")
        os.makedirs(job, exist_ok=True)
        printer.read(d["name"], "camera", os.path.join(job, "camera.jpg"))
        return {"image": "/files/camera/camera.jpg"}
    return printer.read(d["name"], d["what"])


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


def _discover(req: Request) -> dict:
    """Everything found on the network, or the one printer at an address. Never needs the access code."""
    host = req.json().get("host")
    hint = (req.headers.get("X-Forwarded-Host") or "").rsplit(":", 1)[0]       # how the person's browser reaches us, useful in Docker
    known = printer.saved_serials()
    return {"printers": [{**p, "saved": p["serial"] in known} for p in ([at(host)] if host else find((hint,)))]}


FEATURE = Feature("printers", {
    "GET /api/printers": lambda r: {"printers": printer.list_printers(), "materials": sorted(printer.FILAMENT_IDS)},
    "POST /api/printer/remove": lambda r: printer.remove_printer(r.json()["name"]),
    "GET /api/printer/live": _live,
    "GET /api/printer/camera.mjpg": _video,
    "POST /api/printer/save": _save,
    "POST /api/printer/allow": _allow,
    "POST /api/printer/read": _read,
    "POST /api/printer/stop": _stop,
    "POST /api/printer/control": _control,
    "POST /api/printer/hands-on": _hands_on,
    "POST /api/printer/filament": _filament,
    "POST /api/printer/discover": _discover,
})
