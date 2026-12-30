"""The build plate: arranging, painting and cutting models before a print. The work is in studio3d/plate."""
from __future__ import annotations

from ... import plate
from ...easy import settings
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, one_of, text


def _file(req: Request) -> Response:
    with open(plate.file_of(req.app.out, req.query.get("key", ""), req.query.get("end", "")), "rb") as f:
        return Response(f.read(), "application/octet-stream", headers={"Cache-Control": "private, max-age=31536000, immutable"})


def _start(req: Request) -> dict:
    d = req.json()
    return plate.start(req.app.out, d.get("source"), d.get("printer") or "h3c", d.get("name"))


def _change(req: Request) -> dict:
    d = req.json()
    return plate.change(req.app.out, d["id"], d["ops"], d.get("rev"))


def _save(req: Request) -> dict:
    d = req.json()
    return {"rev": plate.put(req.app.out, d["id"], d["rev"], d["plate"])["rev"]}


def _ready(req: Request) -> dict:
    d = req.json()
    return {"job": plate.ready(req.app, d["id"], d.get("goal") or "everyday")["job"]}


def _delete(req: Request) -> dict:
    plate.delete(req.app.out, req.json()["id"])
    return {"deleted": True}


def _show(call: Call, p: dict) -> list:
    return [words({**plate.read(call.app.out, p["id"]), "page": call.page(f"/plate/{p['id']}")}), picture(plate.picture(call.app.out, p["id"]))]


def _t_change(call: Call, ops: list, id: str | None = None, source: str | None = None, printer: str = "h3c") -> list:
    if bool(id) == bool(source):
        raise ValueError("give the plate's id, or a source to start a new plate from")
    p = plate.start(call.app.out, source, printer) if source else {"id": id}
    if ops:
        plate.change(call.app.out, p["id"], ops)
    return _show(call, p)


def _t_ready(call: Call, id: str, goal: str = "everyday") -> dict:
    got = plate.ready(call.app, id, goal)
    return {**{k: v for k, v in got.items() if k not in ("dir", "files")}, "page": call.page(f"/prints/{got['job']}")}


OPS = """Each change is {"do": ..., ...}. `object` is an id or name from plate_get; leave it out when there is only one.
add {source, count}: source is print:JOB, design:NAME or file:UPLOAD
move {object, x, y}: its middle, in mm from the plate's front left corner
turn {object, axis: x|y|z, degrees}; lay {object, side: best|top|bottom|front|back|left|right}: that side goes down; mirror {object, axis}
size {object, percent | longest_mm | mm: [x, y, z] with null to keep one}
copy {object, count}; fill {object}: as many as fit; remove {object}; rename {object, name}; arrange {gap}
color {object, part, color}: a whole part. paint {object, part, color, where}: where is {"all": true}, {"side": "top"}, {"from_mm": 2, "to_mm": 4} above the plate, or {"at": [x, y, z], "radius": 5}; color "none" takes paint off
cut {object, axis, at, keep: both|low|high, pegs}: `at` is mm from its low, left or front side
split {object}: loose pieces become objects; join {objects: [...]}: they become parts of one
A color is a loaded slot [unit, slot], "#rrggbb", or its number on the plate."""

FEATURE = Feature("plates", {
    "GET /api/plates": lambda r: {"plates": plate.every(r.app.out)},
    "GET /api/plates/one": lambda r: plate.shown(r.app.out, r.query.get("id", "")),
    "GET /api/plates/file": _file,
    "POST /api/plates/start": _start,
    "POST /api/plates/paint": lambda r: {"key": plate.keep_paint(r.app.out, r.body.decode("ascii", "replace"))},
    "POST /api/plates/save": _save,
    "POST /api/plates/change": _change,
    "POST /api/plates/upload": lambda r: {"upload": plate.as_upload(r.app.out, (d := r.json())["id"], d["object"])},
    "POST /api/plates/ready": _ready,
    "POST /api/plates/delete": _delete,
}, tools=[
    Tool("plate_list", "The person's build plates, newest first: models arranged, painted and sized before printing.",
         lambda call: {"plates": plate.every(call.app.out)[:40]}, kind="read"),
    Tool("plate_get", "One build plate: what stands on it, where, how big, its colors and what is wrong, with a picture.",
         lambda call, id: _show(call, {"id": id}), {"id": text()}, ("id",), "read"),
    Tool("plate_change", "Change a build plate, or start one from a model with `source`. All changes happen, or none. Returns the plate with a picture: "
         "look at it before you reply.\n" + OPS, _t_change,
         {"id": text("the plate to change"), "source": text("start a new plate from print:JOB, design:NAME or file:UPLOAD instead"), "printer": one_of(sorted(settings.PRINTERS), "for a new plate"),
          "ops": {"type": "array", "maxItems": 100, "items": {"type": "object"}}}, ("ops",)),
    Tool("plate_ready", "Slice a build plate in its colors and put it in My prints. Never prints; use print_request for that.", _t_ready,
         {"id": text(), "goal": one_of(settings.GOALS)}, ("id",)),
])
