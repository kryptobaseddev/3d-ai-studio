"""Any model file, a plain goal, a print-ready job, and a person's yes before it prints."""
from __future__ import annotations

import json
import mimetypes
import os
import shutil
from urllib.parse import unquote

from ...easy import pipeline, printer, settings, sources
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, number, one_of, text, whole, yes

JOB_FILES = {"print.stl", "print.gcode.3mf", "bambu-settings.zip", "preview.png", "camera.jpg"}


def _home(req: Request) -> dict:
    return {"goals": {k: {"label": g["label"], "about": g["about"]} for k, g in settings.GOALS.items()},
            "brands": sorted({b for b, _ in settings.BRANDS}),
            "materials": sorted(settings.MATERIALS), "models": [p["tag"] for p in settings.PRINTERS.values()],
            "printers": printer.list_printers(), "slicer": pipeline.slicer_status(),
            "can_open_studio": pipeline.can_open(), "can_open_connect": pipeline.can_connect(),
            "downloads": [{"name": d["name"]} for d in sources.recent_downloads(req.app.downloads)]}


def _jobs(req: Request) -> dict:
    return {"jobs": _all_jobs(req.app.out)[:60]}


def _all_jobs(out: str) -> list[dict]:
    jobs = []
    with os.scandir(out) as it:
        for e in it:
            try:
                with open(os.path.join(e.path, "plan.json"), encoding="utf-8") as f:
                    p = json.load(f)
                p.pop("dir", None)
                p["waiting"] = printer.waiting(e.path)
                jobs.append({**p, "made": os.stat(f.name).st_mtime})
            except (OSError, ValueError):
                continue
    return sorted(jobs, key=lambda j: -j["made"])


def _file(req: Request) -> Response:
    parts = req.path.split("/")
    if len(parts) != 4 or parts[3] not in JOB_FILES:
        return Response(b'{"error": "not found"}', "application/json", 404)
    job, name = parts[2], parts[3]
    try:
        with open(os.path.join(req.app.job_dir(job), name), "rb") as f:
            body = f.read()
    except (ValueError, FileNotFoundError):
        return Response(b'{"error": "not found"}', "application/json", 404)
    show = name.endswith((".png", ".jpg")) or "view" in req.query
    return Response(body, mimetypes.guess_type(name)[0] or "application/octet-stream",
                    headers={} if show else {"Content-Disposition": f'attachment; filename="{job}-{name}"'})


def _upload(req: Request) -> dict:
    name = os.path.basename(unquote(req.headers.get("X-File-Name") or "")).lstrip(".")
    if not name.lower().endswith(pipeline.EXTS):
        raise ValueError(f"use one of {', '.join(pipeline.EXTS)}")
    with open(os.path.join(req.app.uploads, name), "wb") as f:
        f.write(req.body)
    return {"upload": name}


def _view(req: Request) -> Response:
    """A model the person added, so they can see it before it is made ready."""
    with open(req.app.upload_path(req.query.get("name", "")), "rb") as f:
        return Response(f.read(), "application/octet-stream")


def _prepare(req: Request) -> dict:
    # the page names a file; only uploads, downloads and finished jobs are ever read
    d = req.json()
    if d.get("upload"):
        path = req.app.upload_path(d["upload"])
    else:
        hit = [x for x in sources.recent_downloads(req.app.downloads) if x["name"] == d.get("download")]
        if not hit:
            raise ValueError("pick a model first")
        path = shutil.copy(hit[0]["path"], req.app.uploads)     # kept, so settings can be changed later
    with req.app.lock:
        return pipeline.prepare(path, d["printer"], d["material"], d["goal"], pull=d.get("pull"),
                                fins=bool(d.get("fins", True)), out=req.app.out, brand=d.get("brand"))


def _request(req: Request) -> dict:
    d = req.json()
    return printer.request_start(d["name"], req.app.job_dir(d["job"]), d.get("slot"))


def _approve(req: Request) -> dict:
    d = req.json()
    job = req.app.job_dir(d["job"])
    printer.approve(job, d["ticket"])
    return printer.start(job)


def _refuse(req: Request) -> dict:
    printer.refuse(req.app.job_dir(req.json()["job"]))
    return {"refused": True}


# ---- for agents

BRIEF = ("job", "printer", "material", "goal", "tweaks", "size_mm", "slice", "issues", "warnings", "waiting", "made")


def _t_overview(call: Call) -> dict:
    from ...find import thingiverse
    from ...maker import asks, keys, shop
    jobs = _all_jobs(call.app.out)
    return {
        "printers": shop.my_printers(None)["printers"],
        "recent_prints": [{k: j.get(k) for k in ("job", "printer", "material", "goal")} for j in jobs[:5]],
        "waiting_for_the_person": {"prints": [{"job": j["job"], **j["waiting"]} for j in jobs if j["waiting"]],
                                   "questions": asks.pending(os.path.join(call.app.out, "_maker")), "answer_at": call.page("/")},
        "connected": {**{k: v["connected"] for k, v in keys.status().items()}, "thingiverse": thingiverse.connected()},
        "can_slice": pipeline.slicer_status()["ready"],
        "can_open": [n for n, on in (("studio", pipeline.can_open()), ("connect", pipeline.can_connect())) if on],
        "choices": {"goal": {k: g["about"] for k, g in settings.GOALS.items()},
                    "brands_with_own_settings": sorted({f"{b} {m}" for b, m in settings.BRANDS}),
                    "tweaks": settings.TWEAKS,
                    "plate_mm": {k: p["bed"] for k, p in settings.PRINTERS.items()}}}


def _t_prepare(call: Call, printer: str, material: str, file: str | None = None, project: str | None = None, goal: str = "everyday",
               brand: str | None = None, pull: list | None = None, fins: bool = True, tweaks: dict | None = None, name: str | None = None) -> list:
    if (file is None) == (project is None):
        raise ValueError("give either file or project")
    if project:
        from .maker import project_model
        file, name = project_model(call, project), name or project
    else:
        file = call.file(file)
    with call.app.lock:
        plan = pipeline.prepare(file, printer, material, goal, pull=pull, fins=fins, out=call.app.out, brand=brand, tweaks=tweaks, name=name)
    return _show(call, plan)


def _show(call: Call, plan: dict) -> list:
    d = call.app.job_dir(plan["job"])
    files = {k: v for k, v in plan["files"].items() if k != "preview" and os.path.isfile(os.path.join(d, v))}
    out = {k: v for k, v in plan.items() if k not in ("dir", "files")}
    out["links"] = {k: call.link(os.path.join(d, v), f"{plan['job']}-{v}") for k, v in files.items()}
    out["page"] = call.page(f"/prints/{plan['job']}")
    seen = os.path.join(d, "preview.png")
    return [words(out), *([picture(seen)] if os.path.isfile(seen) else [])]


def _t_jobs(call: Call, search: str = "", limit: int = 20) -> dict:
    hits = [j for j in _all_jobs(call.app.out) if all(w in j["job"].replace("-", " ") for w in search.lower().replace("-", " ").split())]
    return {"jobs": [{k: j.get(k) for k in BRIEF} for j in hits[:limit]], "more": max(0, len(hits) - limit)}


def _t_job(call: Call, job: str) -> list:
    d = call.app.job_dir(job)
    with open(os.path.join(d, "plan.json"), encoding="utf-8") as f:
        return _show(call, {**json.load(f), "waiting": printer.waiting(d)})


def _t_request(call: Call, job: str, printer: str, unit: int | None = None, slot: int | None = None) -> dict:
    if (unit is None) != (slot is None):
        raise ValueError("give unit and slot together")
    r = _printer.request_start(printer, call.app.job_dir(job), None if slot is None else [unit, slot])
    return {"filament": r["filament"], "status": "Waiting. The person presses Print in the app; nothing starts until they do.",
            "press_at": call.page(f"/prints/{job}")}


def _t_withdraw(call: Call, job: str) -> dict:
    d = call.app.job_dir(job)
    was = printer.waiting(d)
    printer.refuse(d)
    return {"withdrawn": bool(was)}


def _t_open(call: Call, job: str, app: str = "studio") -> dict:
    r = (pipeline.open_in_connect if app == "connect" else pipeline.open_in_studio)(call.app.job_dir(job))
    r.pop("path", None)
    return r


_printer = printer          # `printer` is also what the tools call their input


FEATURE = Feature("printing", {
    "GET /api/home": _home,
    "GET /api/jobs": _jobs,
    "GET /files/*": _file,
    "POST /api/upload": _upload,
    "GET /api/upload": _view,
    "POST /api/prepare": _prepare,
    "POST /api/open": lambda r: pipeline.open_in_studio(r.app.job_dir(r.json()["job"])),
    "POST /api/open-connect": lambda r: pipeline.open_in_connect(r.app.job_dir(r.json()["job"])),
    "POST /api/print/request": _request,
    "POST /api/print/approve": _approve,
    "POST /api/print/refuse": _refuse,
}, tools=[
    Tool("overview", "Start here: printers and what they are doing, recent print jobs, what waits for the person's yes, connected "
         "services, and every choice print_prepare takes.", _t_overview, kind="read"),
    Tool("print_prepare", "Get a model ready to print: turns it the strongest low-support way up, adds snap-off support fins, picks "
         "tuned settings and slices it with Bambu Studio if that is installed. Never prints. Give `file`, or the `project` "
         "of a model you built. If the part carries load, ask which way it is pulled and pass `pull`. Tell the person about "
         "`notes`, `issues` and `warnings`.", _t_prepare,
         {"file": text("a model's file name in the app"), "project": text("a model project, instead of file"),
          "printer": one_of(sorted(settings.PRINTERS)), "material": one_of(sorted(settings.MATERIALS)),
          "goal": one_of(settings.GOALS), "brand": text("filament brand, if known, e.g. SUNLU"),
          "pull": {"type": "array", "items": number(), "minItems": 3, "maxItems": 3, "description": "main force direction on the model as given"},
          "fins": yes("false leaves out the snap-off supports"),
          "tweaks": {"type": "object", "additionalProperties": False, "description": "settings to change on top of the goal, to fix a "
                     "fault or when asked. One or two at a time. `overview` lists the limits",
                     "properties": {k: yes() if k == "slicer_supports" else number() for k in settings.TWEAKS}},
          "name": text("name for the job")}, ("printer", "material")),
    Tool("prints_list", "Recent print jobs with their settings, newest first.", _t_jobs,
         {"search": text("words in the job's name"), "limit": whole(minimum=1, maximum=60)}, kind="read"),
    Tool("print_get", "One print job in full, with a picture, what the slicer said, and links to its files.", _t_job,
         {"job": text()}, ("job",), "read"),
    Tool("print_request", "Ask to start a sliced job on a printer. The person then sees a Print button in the app, and nothing starts "
         "until they press it. Needs Developer Mode on the printer and prints switched on for it in the app. Otherwise use print_open.",
         _t_request, {"job": text(), "printer": text(), "unit": whole("with slot, when more than one slot fits"), "slot": whole()},
         ("job", "printer")),
    Tool("print_withdraw", "Take back a print request the person has not answered yet.", _t_withdraw, {"job": text()}, ("job",)),
    Tool("print_open", "Open a job on the computer running the app, in Bambu Studio or Bambu Connect, where the person checks it "
         "and presses Print. Works without Developer Mode.", _t_open,
         {"job": text(), "app": one_of(("studio", "connect"))}, ("job",)),
])
