"""Any model file, a plain goal, a print-ready job, and a person's yes before it prints."""
from __future__ import annotations

import json
import mimetypes
import os
import shutil
from urllib.parse import unquote

from ...easy import pipeline, printer, settings, sources
from ..web import Feature, Request, Response

JOB_FILES = {"print.stl", "print.gcode.3mf", "bambu-settings.zip", "preview.png", "camera.jpg"}


def _home(req: Request) -> dict:
    return {"goals": {k: {"label": g["label"], "about": g["about"]} for k, g in settings.GOALS.items()},
            "brands": sorted({b for b, _ in settings.BRANDS}),
            "materials": sorted(settings.MATERIALS), "models": [p["tag"] for p in settings.PRINTERS.values()],
            "printers": printer.list_printers(), "slicer": pipeline.slicer_status(),
            "can_open_studio": pipeline.can_open(), "can_open_connect": pipeline.can_connect(),
            "downloads": [{"name": d["name"]} for d in sources.recent_downloads(req.app.downloads)]}


def _jobs(req: Request) -> dict:
    jobs = []
    with os.scandir(req.app.out) as it:
        for e in it:
            try:
                with open(os.path.join(e.path, "plan.json"), encoding="utf-8") as f:
                    p = json.load(f)
                p.pop("dir", None)
                p["waiting"] = printer.waiting(e.path)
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


FEATURE = Feature("printing", {
    "GET /api/home": _home,
    "GET /api/jobs": _jobs,
    "GET /api/links": lambda r: {"links": sources.search_links(r.query.get("q", ""))},
    "GET /files/*": _file,
    "POST /api/upload": _upload,
    "GET /api/upload": _view,
    "POST /api/prepare": _prepare,
    "POST /api/open": lambda r: pipeline.open_in_studio(r.app.job_dir(r.json()["job"])),
    "POST /api/open-connect": lambda r: pipeline.open_in_connect(r.app.job_dir(r.json()["job"])),
    "POST /api/print/request": _request,
    "POST /api/print/approve": _approve,
    "POST /api/print/refuse": _refuse,
})
