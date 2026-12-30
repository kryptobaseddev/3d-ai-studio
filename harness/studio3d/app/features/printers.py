"""Live printers: status, camera, everyday controls, what is loaded."""
from __future__ import annotations

from ...bambu.discover import discover
from ...easy import printer
from ..web import Feature, Request, Response


def _live(req: Request) -> dict:
    """Answers at once the first time, then waits for news. The screen asks again after each answer."""
    name = req.query.get("name", "")
    link = printer.link(name)
    seen = link.wait_change(int(req.query.get("after") or -1), 20)
    return {"name": name, "version": seen, **link.summary()}


def _camera(req: Request) -> Response:
    name = req.query.get("name", "")
    return Response(printer.link(name).snapshot(printer._get(name)["model"]), "image/jpeg")


def _filament(req: Request) -> dict:
    d = req.json()
    return printer.set_filament(d["name"], int(d["unit"]), int(d["slot"]), d["material"], d["color"])


def _control(req: Request) -> dict:
    d = req.json()
    return printer.control(d["name"], d["action"], d.get("value"))


FEATURE = Feature("printers", {
    "GET /api/printers": lambda r: {"printers": printer.list_printers(), "materials": sorted(printer.FILAMENT_IDS)},
    "GET /api/printers/live": _live,
    "GET /api/printers/camera": _camera,
    "POST /api/printers/control": _control,
    "POST /api/printers/filament": _filament,
    "POST /api/printers/discover": lambda r: {"printers": discover()},
    "POST /api/printers/remove": lambda r: printer.remove_printer(r.json()["name"]),
})
