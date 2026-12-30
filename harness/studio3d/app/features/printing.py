"""Any model file, a plain goal, and a print-ready job. Also the saved printers."""
from __future__ import annotations

import json
import mimetypes
import os
from urllib.parse import unquote

from ...easy import pipeline, printer, settings, sources
from ..web import Feature, Request, Response

JOB_FILES = {"print.stl", "print.gcode.3mf", "bambu-settings.zip", "preview.png", "camera.jpg"}


def _home(req: Request) -> dict:
    return {"goals": {k: {"label": g["label"], "why": g["why"]} for k, g in settings.GOALS.items()},
            "materials": sorted(settings.MATERIALS), "models": [p["tag"] for p in settings.PRINTERS.values()],
            "printers": printer.list_printers(), "slicer": pipeline.slicer_status(),
            "can_open_studio": pipeline.can_open(),
            "downloads": [{"name": d["name"]} for d in sources.recent_downloads(req.app.downloads)]}


def _jobs(req: Request) -> dict:
    jobs = []
    with os.scandir(req.app.out) as it:
        for e in it:
            try:
                with open(os.path.join(e.path, "plan.json"), encoding="utf-8") as f:
                    p = json.load(f)
                p.pop("dir", None)
                jobs.append({**p, "made": os.stat(f.name).st_mtime})
            except (OSError, ValueError):
                continue
    return {"jobs": sorted(jobs, key=lambda j: -j["made"])[:60]}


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


def _prepare(req: Request) -> dict:
    # the page names a file; only uploads, downloads and finished jobs are ever read
    d = req.json()
    if d.get("upload"):
        path = req.app.upload_path(d["upload"])
    else:
        hit = [x for x in sources.recent_downloads(req.app.downloads) if x["name"] == d.get("download")]
        if not hit:
            raise ValueError("pick a model first")
        path = hit[0]["path"]
    with req.app.lock:
        return pipeline.prepare(path, d["printer"], d["material"], d["goal"], pull=d.get("pull"),
                                fins=bool(d.get("fins", True)), out=req.app.out, brand=d.get("brand"))


def _save(req: Request) -> dict:
    d = req.json()
    return printer.save_printer(d["name"], d["model"], d["host"], d["serial"], d["access_code"], bool(d.get("allow_start")))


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


def _request(req: Request) -> dict:
    d = req.json()
    return printer.request_start(d["name"], req.app.job_dir(d["job"]), d.get("slot"))


def _approve(req: Request) -> dict:
    d = req.json()
    job = req.app.job_dir(d["job"])
    printer.approve(job, d["ticket"])
    return printer.start(job)


FEATURE = Feature("printing", {
    "GET /api/home": _home,
    "GET /api/jobs": _jobs,
    "GET /api/links": lambda r: {"links": sources.search_links(r.query.get("q", ""))},
    "GET /files/*": _file,
    "POST /api/upload": _upload,
    "POST /api/prepare": _prepare,
    "POST /api/open": lambda r: pipeline.open_in_studio(r.app.job_dir(r.json()["job"])),
    "POST /api/printer/save": _save,
    "POST /api/printer/read": _read,
    "POST /api/printer/stop": _stop,
    "POST /api/print/request": _request,
    "POST /api/print/approve": _approve,
})
