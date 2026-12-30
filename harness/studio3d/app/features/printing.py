"""Any model file, a plain goal, a print-ready job, and a person's yes before it prints."""
from __future__ import annotations

import glob
import json
import mimetypes
import os
import shutil
import time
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
                made = os.stat(f.name).st_mtime
                jobs.append({**p, "made": made, "hidden": is_hidden(e.path, made)})
            except (OSError, ValueError):
                continue
    return {"jobs": sorted(jobs, key=lambda j: -j["made"])}


def is_hidden(folder: str, made: float) -> bool:
    """Hidden by a person. Making it again brings it back."""
    try:
        return os.stat(os.path.join(folder, ".hidden")).st_mtime >= made
    except OSError:
        return False


def _picked(req: Request) -> tuple[list[str], list[str]]:
    """The folders a person picked: jobs, and designs made by agents. All must exist, or nothing is touched."""
    from . import designs
    d = req.json()
    jobs = [req.app.job_dir(j) for j in d.get("jobs") or []]
    if not all(os.path.isfile(os.path.join(j, "plan.json")) for j in jobs):
        raise FileNotFoundError("that print is gone")
    return jobs, [designs.find(req.app, x) for x in d.get("designs") or []]


def _hide(req: Request) -> dict:
    jobs, made = _picked(req)
    for folder in jobs + made:
        p = os.path.join(folder, ".hidden")
        if req.json().get("on") is True:
            with open(p, "w"):
                os.utime(p, (time.time() + 1,) * 2)
        elif os.path.exists(p):
            os.remove(p)
    return {"changed": len(jobs + made)}


def _delete(req: Request) -> dict:
    """Removes the files for good. Only the page can ask for this; there is no agent tool for it."""
    from . import designs
    jobs, made = _picked(req)
    if not all(designs.removable(req.app, m) for m in made):
        raise ValueError("one of these was made outside the app, so the app won't delete it. Hide it instead")
    if not req.app.lock.acquire(timeout=5):
        raise ValueError("the app is getting a print ready. Try again when it is done")
    try:
        sources_ = set()
        for j in jobs:
            with open(os.path.join(j, "plan.json"), encoding="utf-8") as f:
                sources_.add(json.load(f).get("source"))
        for folder in jobs + made:
            shutil.rmtree(folder)
        for name in sources_ - {None} - {x.get("source") for x in _jobs(req)["jobs"]}:
            _drop_upload(req.app, name)
    finally:
        req.app.lock.release()
    return {"deleted": len(jobs + made)}


def _drop_upload(app, name: str) -> None:
    """The app's own copy of the model, once no print uses it. One a chat made stays, because the chat still offers it."""
    word = json.dumps(name)
    for log in glob.glob(os.path.join(glob.escape(app.out), "_maker", "*", "events.jsonl")):
        with open(log, encoding="utf-8") as f:
            if word in f.read():
                return
    base = os.path.basename(name)
    for p in (os.path.join(app.uploads, base), os.path.join(app.uploads, base + ".as-is"), os.path.join(app.out, "_find", "sources", base + ".json")):
        if os.path.isfile(p):
            os.remove(p)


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
                                fins=bool(d.get("fins", True)), out=req.app.out, brand=d.get("brand"),
                                changes=d.get("changes"), saved=d.get("saved"))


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
    "POST /api/jobs/hide": _hide,
    "POST /api/jobs/delete": _delete,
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
