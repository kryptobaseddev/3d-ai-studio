"""Any model file, a plain goal, a print-ready job, and a person's yes before it prints."""
from __future__ import annotations

import glob
import json
import os
import shutil
import sys
import time
from urllib.parse import unquote

from ... import journal, know, notices, origin, rust
from ...easy import about, brands, fins, pipeline, printer, settings, sources
from .. import work
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, number, one_of, text, whole, yes

TYPES = {"stl": "model/stl", "glb": "model/gltf-binary", "3mf": "model/3mf", "zip": "application/zip", "png": "image/png", "jpg": "image/jpeg"}
JOB_FILES = {"print.stl", "part.stl", "fins.stl", "print.glb", "plate.3mf", "print.gcode.3mf", "bambu-settings.zip", "preview.png", "camera.jpg"}


def _home(req: Request) -> dict:
    here = "admin" in req.app.may              # these open a window on the computer running the app
    return {"goals": {k: {"label": g["label"], "about": g["about"]} for k, g in settings.GOALS.items()},
            "brands": ["Bambu Lab", "ELEGOO", "SUNLU"],
            "materials": sorted(settings.MATERIALS), "models": [p["tag"] for p in settings.PRINTERS.values()],
            "printers": printer.list_printers(), "slicer": pipeline.slicer_status(),
            "can_open_studio": here and pipeline.can_open(), "can_open_connect": here and pipeline.can_connect(),
            "downloads": [{"name": d["name"]} for d in sources.recent_downloads(req.app.downloads)]}


def _jobs(req: Request) -> dict:
    return {"jobs": _all_jobs(req.app.out)}


def _all_jobs(out: str) -> list[dict]:
    jobs = listed(out)
    return listed.python(out) if jobs is None else jobs


@rust.either
def listed(out: str) -> list[dict] | None:
    """Rust answers None when one was made with a template from the library, which only Python can look up so far."""
    jobs = []
    with os.scandir(out) as it:
        for e in it:
            try:
                with open(os.path.join(e.path, "plan.json"), encoding="utf-8") as f:
                    p = json.load(f)
                p.pop("dir", None)
                p |= about.read(e.path, p)
                p["waiting"] = printer.waiting(e.path)
                made = os.stat(f.name).st_mtime
                jobs.append({**p, "made": made, "hidden": is_hidden(e.path, made), "adjustable": origin.adjustable(origin.of_print(e.path))})
            except (OSError, ValueError):
                continue
    return sorted(jobs, key=lambda j: -j["made"])


def is_hidden(folder: str, made: float) -> bool:
    """Hidden by a person. Making it again brings it back."""
    try:
        return os.stat(os.path.join(folder, ".hidden")).st_mtime >= made
    except OSError:
        return False


def _picked(app, d: dict) -> tuple[list[str], list[str]]:
    """The folders a person picked: jobs, and designs made by agents. All must exist, or nothing is touched."""
    from . import designs
    jobs = [app.job_dir(j) for j in d.get("jobs") or []]
    if not all(os.path.isfile(os.path.join(j, "plan.json")) for j in jobs):
        raise FileNotFoundError("that print is gone")
    return jobs, [designs.find(app, x) for x in d.get("designs") or []]


def _hide(req: Request) -> dict:
    return hide(req.app, req.json())


def hide(app, d: dict) -> dict:
    jobs, made = _picked(app, d)
    for folder in jobs + made:
        p = os.path.join(folder, ".hidden")
        if d.get("on") is True:
            with open(p, "w"):
                os.utime(p, (time.time() + 1,) * 2)
        elif os.path.exists(p):
            os.remove(p)
    return {"changed": len(jobs + made)}


def _delete(req: Request) -> dict:
    return delete(req.app, req.json())


def delete(app, d: dict) -> dict:
    """Removes the files for good."""
    from . import designs
    jobs, made = _picked(app, d)
    if not all(designs.removable(app, m) for m in made):
        raise ValueError("one of these was made outside the app, so the app won't delete it. Hide it instead")
    if not app.lock.acquire(timeout=5):
        raise ValueError("the app is getting a print ready. Try again when it is done")
    try:
        sources_ = set()
        for j in jobs:
            with open(os.path.join(j, "plan.json"), encoding="utf-8") as f:
                sources_.add(json.load(f).get("source"))
        for folder in jobs + made:
            shutil.rmtree(folder)
        for name in sources_ - {None} - {x.get("source") for x in _all_jobs(app.out)}:
            _drop_upload(app, name)
    finally:
        app.lock.release()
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
    return Response(body, TYPES[name.rpartition(".")[2]],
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
    d = req.json()
    wid = d.pop("work", None)
    if d.get("download") and not d.get("job") and not d.get("upload"):
        hit = [x for x in sources.recent_downloads(req.app.downloads) if x["name"] == d["download"]]
        if not hit:
            raise ValueError("pick a model first")
        d["upload"] = os.path.basename(shutil.copy(hit[0]["path"], req.app.uploads))     # kept, so settings can be changed later
    return work.do(req.app, wid, d, _make_ready)


def _make_ready(app, d: dict) -> dict:
    # the page names a file; only uploads and finished jobs are ever read
    into = None
    if d.get("job"):
        into = d["job"]
        path = pipeline.source_of(app.job_dir(into), app.uploads)
    elif d.get("upload"):
        path = app.upload_path(d["upload"])
    else:
        raise ValueError("pick a model first")
    with work.holding(app.lock):
        return pipeline.prepare(path, d["printer"], d["material"], d["goal"], pull=d.get("pull"),
                                fins=bool(d.get("fins", True)), out=app.out, brand=d.get("brand"),
                                changes=d.get("changes"), saved=d.get("saved"), into=into, own_fins=d.get("own_fins"), one_color=bool(d.get("one_color")), skip=_skip(d.get("skip")))


def _skip(v) -> list | None:
    if v is None:
        return None
    if not isinstance(v, list) or len(v) > 100 or not all(isinstance(x, str) for x in v):
        raise ValueError("skip is a list of rule names")
    return v


def tune(app, d: dict) -> dict:
    """Turn one of the settings picked for a print off or back on, or take up an idea. Makes the print again, with everything else as it was."""
    plan, rule = _plan(app, d["job"]), d["rule"]
    a, advice = plan.get("asked") or {}, plan.get("advice") or {}
    skip, changes = list(a.get("skip") or []), {k: dict(v) for k, v in (plan.get("changes") or {}).items()}
    idea = next((x for x in advice.get("ideas") or [] if x["id"] == rule), None)
    if rule != know.ALL and not idea and not any(x["id"] == rule for x in [*advice.get("used", []), *advice.get("off", [])]):
        raise ValueError("this print has no such advice")
    if d.get("on") is False:
        skip = [*skip, *([] if rule in skip else [rule])]
    elif idea:
        for kind, new in idea["set"].items():
            changes[kind] = {**changes.get(kind, {}), **new}
    else:
        skip = [x for x in skip if x != rule]
    path = pipeline.source_of(app.job_dir(d["job"]), app.uploads)
    with work.holding(app.lock):
        if a.get("filaments"):
            return pipeline.prepare_plate(path, a["filaments"], plan["printer"], plan["goal"], app.out, into=d["job"], changes=changes, arrange=bool(a.get("arrange")), skip=skip)
        return pipeline.prepare(path, plan["printer"], plan["material"], plan["goal"], pull=a.get("pull"), fins=a.get("fins", True), out=app.out, brand=a.get("brand"),
                                orient=a.get("orient", True), changes=changes, into=d["job"], one_color=True, skip=skip)


def _tune(req: Request) -> dict:
    d = req.json()
    return work.do(req.app, d.pop("work", None), d, _again)


def _again(app, d: dict) -> dict:
    """Work that was cut off is taken up by what it asked for."""
    return tune(app, d) if "rule" in d else _make_ready(app, d)


def _try_fins(app, d: dict) -> dict:
    """What fins at these lines would look like. Changes nothing."""
    plan, part = _plan(app, d["job"]), os.path.join(app.job_dir(d["job"]), "part.stl")
    if not os.path.isfile(part):
        raise ValueError("this print was made before fins could be placed. Get it ready again first")
    preset = settings.build(plan["printer"], plan["material"], plan["goal"], (plan.get("asked") or {}).get("brand"), plan.get("changes"))
    return {"fins": fins.draw(part, fins.lines_of(d["lines"]), preset["layer_mm"], plan["material"], preset.get("fins"))}


def _place_fins(app, d: dict) -> dict:
    """Make the job again with these fins, and with or without the automatic ones."""
    plan, lines = _plan(app, d["job"]), fins.lines_of(d["lines"])
    a = plan.get("asked") or {}
    with app.lock:
        return pipeline.prepare(pipeline.source_of(app.job_dir(d["job"]), app.uploads), plan["printer"], plan["material"], plan["goal"],
                                pull=a.get("pull"), fins=bool(d.get("automatic", a.get("fins", True))), out=app.out, brand=a.get("brand"), orient=a.get("orient", True),
                                changes=plan.get("changes"), into=d["job"], own_fins=lines)


def _plan(app, job: str) -> dict:
    with open(os.path.join(app.job_dir(job), "plan.json"), encoding="utf-8") as f:
        return json.load(f)


def _t_fins(call: Call, job: str, lines: list, automatic: bool | None = None, only_try: bool = False):
    d = {"job": job, "lines": lines, **({} if automatic is None else {"automatic": automatic})}
    if only_try:
        return {"fins": [{k: v for k, v in w.items() if k != "triangles"} for w in _try_fins(call.app, d)["fins"]]}
    return _show(call, _place_fins(call.app, d))


def edit(app, d: dict) -> dict:
    """Name and note. Shared by the page and by agents."""
    return {"job": d["job"], **about.write(app.job_dir(d["job"]), d.get("name"), d.get("note"))}


def _request(req: Request) -> dict:
    d = req.json()
    return printer.request_start(d["name"], req.app.job_dir(d["job"]), d.get("slot"), d.get("slots"))


def _approve(req: Request) -> dict:
    d = req.json()
    job = req.app.job_dir(d["job"])
    asked = printer.waiting(job)
    printer.approve(job, d["ticket"])
    if asked:
        _mine(req.app, asked["printer"], job)
    return printer.start(job)


def _mine(app, name: str, job: str) -> None:
    """Notes who starts it, for the notice when it ends."""
    try:
        notices.started(name, about.read(job)["name"], app.home, os.path.basename(job))
    except (OSError, ValueError) as e:      # a notice must not stop a print
        journal.note("notifications.missed", printer=name, error=e)
        print(f"who started {job} was not noted: {e}", file=sys.stderr)


def _refuse(req: Request) -> dict:
    printer.refuse(req.app.job_dir(req.json()["job"]))
    return {"refused": True}


# ---- for agents

CHANGES = {"type": "object", "additionalProperties": False, "properties": {"process": {"type": "object"}, "filament": {"type": "object"}, "fins": {"type": "object"}},
           "description": 'settings to change, by the keys settings_list gives: {"process": {"wall_loops": 4}, "filament": {"nozzle_temperature": 245}, "fins": {"fin_grip": 40}}. fins are the snap-off fins\' own settings: settings_list with kind fins'}
NAMES = {"type": "array", "items": text(), "maxItems": 50}
BRIEF = ("job", "name", "note", "printer", "material", "goal", "changes", "size_mm", "slice", "colors", "color_cost", "issues", "warnings", "waiting", "made", "hidden")


def _t_overview(call: Call) -> dict:
    from ...find import thingiverse
    from ...maker import asks, engines, keys, shop
    jobs = _all_jobs(call.app.out)
    return {
        "printers": shop.my_printers(None)["printers"],
        "recent_prints": [{k: j.get(k) for k in ("job", "name", "printer", "material", "goal")} for j in jobs[:5]],
        "waiting_for_the_person": {"prints": [{"job": j["job"], **j["waiting"]} for j in jobs if j["waiting"]],
                                   "questions": asks.pending(os.path.join(call.app.out, "_maker")), "answer_at": call.page("/")},
        "connected": {**{k: v["connected"] for k, v in keys.status().items()}, "thingiverse": thingiverse.connected()},
        "shape_model_engines": {"sculta": True, "blender": "ready" if engines.ready("blender") else "the first use asks the person to set it up"
                                if engines.blender_kind() else False},
        "can_slice": pipeline.slicer_status()["ready"],
        "can_open": [n for n, can in (("studio", pipeline.can_open), ("connect", pipeline.can_connect)) if "admin" in call.app.may and can()],
        "choices": {"goal": {k: g["about"] for k, g in settings.GOALS.items()},
                    "brands_with_own_settings": {b: brands.lines(b) for b in ("ELEGOO", "SUNLU")},
                    "plate_mm": {k: p["bed"] for k, p in settings.PRINTERS.items()}}}


def _t_prepare(call: Call, printer: str, material: str, file: str | None = None, project: str | None = None, goal: str = "everyday",
               brand: str | None = None, pull: list | None = None, fins: bool = True, changes: dict | None = None, saved: str | None = None, name: str | None = None,
               filaments: list | None = None, skip: list | None = None) -> list:
    if (file is None) == (project is None):
        raise ValueError("give either file or project")
    if project:
        from .maker import project_model
        file, label = project_model(call, project)
        name = name or label
    else:
        file = call.file(file)
    with call.app.lock:
        if filaments:
            plan = pipeline.prepare_plate(file, filaments, printer, goal, call.app.out, name, changes=changes, arrange=True, skip=skip)
            return _show(call, plan)
        plan = pipeline.prepare(file, printer, material, goal, pull=pull, fins=fins, out=call.app.out, brand=brand, changes=changes, saved=saved, name=name, skip=skip)
    return _show(call, plan)


def _show(call: Call, plan: dict) -> list:
    d = call.app.job_dir(plan["job"])
    files = {k: v for k, v in plan["files"].items() if k != "preview" and os.path.isfile(os.path.join(d, v))}
    out = {k: v for k, v in plan.items() if k not in ("dir", "files", "advice")} | know.brief(plan.get("advice"))
    out["links"] = {k: call.link(os.path.join(d, v), f"{plan['job']}-{v}") for k, v in files.items()}
    out["page"] = call.page(f"/prints/{plan['job']}")
    seen = os.path.join(d, "preview.png")
    return [words(out), *([picture(seen)] if os.path.isfile(seen) else [])]


def _t_jobs(call: Call, search: str = "", limit: int = 20) -> dict:
    hits = [j for j in _all_jobs(call.app.out) if all(w in f"{j['job']} {j['name']} {j['note']}".lower().replace("-", " ") for w in search.lower().replace("-", " ").split())]
    return {"jobs": [{k: j.get(k) for k in BRIEF} for j in hits[:limit]], "more": max(0, len(hits) - limit)}


def _t_job(call: Call, job: str) -> list:
    d = call.app.job_dir(job)
    with open(os.path.join(d, "plan.json"), encoding="utf-8") as f:
        return _show(call, {**(p := json.load(f)), **about.read(d, p), "waiting": printer.waiting(d)})


def _t_request(call: Call, job: str, printer: str, unit: int | None = None, slot: int | None = None, plate_is_ready: bool = False, slots: dict | None = None) -> dict:
    if (unit is None) != (slot is None):
        raise ValueError("give unit and slot together")
    d = call.app.job_dir(job)
    alone = call.may("prints")
    if alone and not plate_is_ready:
        raise ValueError("printing on an old print, or with no build plate on the bed, can damage the printer. Look with printer_camera or "
                         "ask the person, then pass plate_is_ready")
    r = _printer.request_start(printer, d, None if slot is None else [unit, slot], slots)
    if alone:
        _printer.approve(d, r["ticket"])
        _mine(call.app, printer, d)
        done = _printer.start(d)
        call.did(f"Started {job} on {printer}")
        return {**done, "filament": r.get("filaments") or r["filament"], "next": "Watch the first layers with printer_status and printer_camera; pause if it goes wrong."}
    notices.asks({"folder": d, "ticket": r["ticket"]}, printer, job)
    return {"filament": r.get("filaments") or r["filament"], **({"warning": r["warning"]} if r.get("warning") else {}), "status": "Waiting. The person presses Print in the app; nothing starts until they do.",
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
    "POST /api/job/edit": lambda r: edit(r.app, r.json()),
    "POST /api/jobs/hide": _hide,
    "POST /api/jobs/delete": _delete,
    "GET /files/*": _file,
    "POST /api/upload": _upload,
    "GET /api/upload": _view,
    "POST /api/prepare": _prepare,
    "GET /api/prepare": lambda r: work.how(r.app.out, r.query.get("work", "")),
    "POST /api/prints/tune": _tune,
    "POST /api/fins/try": lambda r: _try_fins(r.app, r.json()),
    "POST /api/fins/place": lambda r: _place_fins(r.app, r.json()),
    "POST /api/open": lambda r: pipeline.open_in_studio(r.app.job_dir(r.json()["job"])),
    "POST /api/open-connect": lambda r: pipeline.open_in_connect(r.app.job_dir(r.json()["job"])),
    "POST /api/print/request": _request,
    "POST /api/print/approve": _approve,
    "POST /api/print/refuse": _refuse,
}, start=lambda app: work.recover(app, _again), tools=[
    Tool("overview", "Start here: printers and what they are doing, recent print jobs, what waits for the person's yes, connected "
         "services, and every choice print_prepare takes.", _t_overview, kind="read"),
    Tool("print_prepare", "Get a model ready to print: turns it the strongest low-support way up, adds snap-off support fins, picks "
         "tuned settings and slices it with Bambu Studio if that is installed. Never prints. Give `file`, or the `project` "
         "of a model you built. A 3MF with several colors is printed in them, each from its own slot, with no other app; `colors` and `color_cost` "
         "say what that takes. Settings are also fitted to the shape: `advice` says what was picked and why, and gives ideas to offer. If the part carries load, ask which way it is pulled and pass `pull`. Tell the person about "
         "`notes`, `issues` and `warnings`.", _t_prepare,
         {"file": text("a model's file name in the app"), "project": text("a model project, instead of file"),
          "printer": one_of(sorted(settings.PRINTERS)), "material": one_of(sorted(settings.MATERIALS)),
          "goal": one_of(settings.GOALS), "brand": text("the filament in words, brand first, e.g. SUNLU PETG, ELEGOO PLA PRO or Bambu PLA Palette. printer_filaments gives it as `filament` when known"),
          "changes": CHANGES, "saved": text("name of saved settings to use; anything in changes goes on top"),
          "pull": {"type": "array", "items": number(), "minItems": 3, "maxItems": 3, "description": "main force direction on the model as given"},
          "fins": yes("false leaves out the snap-off supports"),
          "skip": {"type": "array", "items": text(), "description": "ids from advice.used that you don't want; [\"*\"] turns all of that off"},
          "filaments": {"type": "array", "maxItems": 9, "items": {"type": "object", "required": ["color", "material"], "properties": {
              "color": text("like #1b2a4a"), "material": one_of(sorted(settings.MATERIALS)), "filament": text("like brand"),
              "slot": {"type": "array", "items": whole(), "minItems": 2, "maxItems": 2, "description": "unit and slot"}}},
              "description": "only for a colored 3MF: a filament for each of its colors, in its order. Left out, all are `material` and the nearest loaded colors are used"},
          "name": text("name for the job")}, ("printer", "material")),
    Tool("fins_place", "Stand snap-off fins exactly where you say, under a part that is ready to print, and slice it again. Each line is two points "
         "on the underside, in mm, as the part lies on the plate (part.stl of the job). This replaces the fins placed before; an empty list removes them. "
         "With only_try nothing changes and you see which would fit.", _t_fins,
         {"job": text(), "lines": {"type": "array", "maxItems": fins.MOST_OWN, "items": {"type": "array", "minItems": 2, "maxItems": 2,
                                   "items": {"type": "array", "items": number(), "minItems": 3, "maxItems": 3}}},
          "automatic": yes("false leaves out the automatic fins, so only yours stand"), "only_try": yes()}, ("job", "lines")),
    Tool("print_tune", "Turn off one of the settings that were picked for a print (`advice`), turn it back on, or take up one of its ideas. Slices it again.",
         lambda call, **d: _show(call, tune(call.app, d)), {"job": text(), "rule": text("its id. * is all of them"), "on": yes("false turns it off")}, ("job", "rule")),
    Tool("prints_list", "Recent print jobs with their settings, newest first.", _t_jobs,
         {"search": text("words in its name or note"), "limit": whole(minimum=1, maximum=60)}, kind="read"),
    Tool("print_get", "One print job in full, with a picture, what the slicer said, and links to its files.", _t_job,
         {"job": text()}, ("job",), "read"),
    Tool("print_request", "Print a sliced job. If the person lets you start prints, it starts now; otherwise they see a Print button in the "
         "app and nothing starts until they press it. The result says which. Needs Developer Mode on the printer and prints "
         "switched on for it in the app; without them use print_open. Always look at a fresh printer_camera picture first: is the build "
         "plate on the bed, and empty?",
         _t_request, {"job": text(), "printer": text(), "unit": whole("with slot, when more than one slot fits"), "slot": whole(),
                      "slots": {"type": "object", "description": 'for a print in several colors, the slot of each: {"1": [32, 0], "2": [32, 1]}. Left out, the nearest loaded colors are used'},
                      "plate_is_ready": yes("true only if the person said so, or you saw it with printer_camera just now: the build plate is on the bed, "
                                             "empty and clean. A bare black bed with markings means the plate is missing")},
         ("job", "printer"), "careful", needs="prints"),
    Tool("print_withdraw", "Take back a print request the person has not answered yet.", _t_withdraw, {"job": text()}, ("job",)),
    Tool("print_edit", "Rename a print or change the note kept with it. Its `job` stays the same.", lambda call, **d: edit(call.app, d),
         {"job": text(), "name": text(), "note": text("replaces the note; empty removes it")}, ("job",)),
    Tool("prints_hide", "Hide print jobs and designs from My prints, or bring them back with `on` false. Nothing is lost.",
         lambda call, on=True, **d: hide(call.app, {**d, "on": on}), {"jobs": NAMES, "designs": NAMES, "on": yes()}),
    Tool("prints_delete", "Delete print jobs and designs for good, with their files. Only the ones the person said to delete, by name.",
         lambda call, **d: delete(call.app, d), {"jobs": NAMES, "designs": NAMES}, kind="careful"),
    Tool("print_open", "Open a job on the computer running the app, in Bambu Studio or Bambu Connect, where the person checks it "
         "and presses Print. Works without Developer Mode.", _t_open,
         {"job": text(), "app": one_of(("studio", "connect"))}, ("job",), needs="admin"),
])
