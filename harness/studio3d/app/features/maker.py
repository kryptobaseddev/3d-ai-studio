"""The chat: words, photos and sliders to a printable model. The work is in studio3d/maker/."""
from __future__ import annotations

import json
import os
import re
import threading
import time

from ...maker import api, asks, keys, shop, tools
from ...maker.room import Room
from ...spec import slugify
from ..agents import Call, picture, words
from ..web import Feature, Request, Response, Tool, text, whole

_rooms: dict[str, Room] = {}
_guard = threading.Lock()


def room(app) -> Room:
    with _guard:
        if app.out not in _rooms or _rooms[app.out].lock is not app.lock:
            _rooms[app.out] = Room(app.out, app.lock, lambda: app.may)
        return _rooms[app.out]


def unfinished() -> bool:
    """Is a chat's tool still at work, such as a model that was paid for?"""
    with _guard:
        rooms = list(_rooms.values())
    return any(r.unfinished() for r in rooms)


def _get(req: Request):
    r = api.get(room(req.app), req.path, req.query)
    if isinstance(r, dict):
        return r
    body, ctype, save_as = r
    return Response(body, ctype, headers={"Content-Disposition": f'attachment; filename="{save_as}"'} if save_as else {})


def _post(req: Request) -> dict:
    if req.path == "/api/maker/attach":
        return api.attach(room(req.app), req.headers.get("X-File-Name"), req.body)
    return api.post(room(req.app), req.path, req.json())


def _claude(req: Request) -> dict:
    key = keys.get("claude")
    return {"key": key, "model": keys.model(key) if key else None}


def _tool(req: Request) -> Response:
    return Response(b"", "application/x-ndjson", stream=api.run_tool(room(req.app), req.json()))


# ---- for agents: the chat's own modeling tools, each with a `project` that keeps one model's versions together

MARK = "agent.json"            # in a project's folder when an agent made it, so My Prints can show it
ELSEWHERE = {*shop.RUN, "look_up", "get_ready_to_print", "modelling_guide"}          # agents have fuller tools of their own for these
PROJECT = text("short lowercase name that keeps the versions of one model together", pattern="^[a-z0-9][a-z0-9-]{0,47}$")


def _t_use(name: str):
    def run(call: Call, project: str, **inputs) -> list:
        r = room(call.app)
        chat = r.get(project, new=True)
        for k in ("file", "attachment"):
            if inputs.get(k) and not re.fullmatch(r"[0-9a-f]{12}", inputs[k]) and not os.path.isfile(os.path.join(chat.work.dir, "blender", inputs[k])):
                inputs[k] = tools.add_from_disk(r.root, call.file(inputs[k]))["attachment"]
        work = tools.Work(r.root, project, r.out, lock=call.app.lock, wait_for_yes=False, may_spend=lambda: call.may("credits"), may=lambda: call.app.may)
        mark = os.path.join(work.dir, MARK)
        if not work.versions() and not os.path.exists(mark):
            with open(mark, "w", encoding="utf-8") as f:
                json.dump({"agent": call.who, "at": time.time()}, f)
        before = work.versions()
        with chat.turn:
            try:
                got = work.run(name, inputs)
            except asks.NeedsYes as e:
                raise PermissionError(f"The person has to say yes first, at {call.page('/')}: {e} ({e.ask['cost'] or 'free'}). Tell them, and "
                                      "once they have, call this again with the same inputs.") from None
            finally:
                for cost in work.spent:
                    call.did(f"Spent {cost.split(' of ')[0]} on {project}")
        out = [{"type": "image", "data": b["source"]["data"], "mimeType": b["source"]["media_type"]} if b["type"] == "image" else b for b in got]
        try:
            said = json.loads(out[0]["text"])
        except (ValueError, KeyError):
            said = None
        if isinstance(said, dict) and "version" in said and "file" in said:      # a model: the agent gets the app's name for it, not a path
            out[0] = words({**said, **_facts(call, work, work.info(said["version"])), **({"spent": work.spent} if work.spent else {})})
        return out
    return run


def _facts(call: Call, work, info: dict) -> dict:
    facts = {k: v for k, v in info.items() if k not in ("design", "by_hand")}
    facts["file"] = work._upload(info)
    facts["links"] = {n: call.link(work.path(info, n), f"{slugify(info['name']) or 'model'}-{n}")
                      for n in ("model.stl", "model.glb", "color.3mf", "script.py") if os.path.isfile(work.path(info, n))}
    return facts


def _open(call: Call, project: str):
    r = room(call.app)
    r.get(project)                                                   # says so if there is none
    return tools.Work(r.root, project, r.out, wait_for_yes=False, may=r.may)


def project_model(call: Call, project: str) -> tuple[str, str]:
    """The newest version of a project's model, for printing: (path, name)."""
    w = _open(call, project)
    info = w.info()
    return call.app.upload_path(w._upload(info)), info["name"]


def _t_projects(call: Call) -> dict:
    r = room(call.app)
    out = []
    for n in os.listdir(r.root):
        if re.fullmatch(PROJECT["pattern"], n) and (vs := r.get(n).work.versions()):
            info = r.get(n).work.info()
            out.append({"project": n, "name": info["name"], "versions": len(vs), "size_mm": info["check"]["size_mm"], "ready": info["check"]["ready"],
                        "made": os.stat(r.get(n).work.path(info)).st_mtime, "from": "an agent" if os.path.exists(os.path.join(r.root, n, MARK)) else "the app's chat"})
    return {"projects": sorted(out, key=lambda x: -x["made"])}


def _t_project(call: Call, project: str, version: int | None = None) -> list:
    w = _open(call, project)
    info = w.info(version)
    facts = {**_facts(call, w, info), "versions": w.versions()}
    if os.path.isfile(w.path(info, "script.py")):
        with open(w.path(info, "script.py"), encoding="utf-8") as f:
            facts["script"] = f.read()
    return [words(facts), picture(w.path(info, "views.png"))]


FEATURE = Feature("maker", {"GET /api/maker/*": _get, "POST /api/maker/*": _post}, private={
    "GET /api/maker/tools": lambda r: api.toolbox(),
    "GET /api/maker/claude-key": _claude,
    "GET /api/maker/file": _get,
    "POST /api/maker/facts": lambda r: api.facts(room(r.app), r.json()),
    "POST /api/maker/tool": _tool,
    "POST /api/maker/stop": _post,
}, tools=[
    *(Tool(t["name"], t["description"], _t_use(t["name"]), {"project": PROJECT, **t["input_schema"]["properties"]},
           ("project", *t["input_schema"]["required"]), "read" if t["name"] == "extra_tools" else "change")
      for t in tools.TOOLS if t["name"] not in ELSEWHERE),
    *(Tool(t["name"], t["description"], lambda call, engine, topic=None: tools.modelling_guide(engine, topic), t["input_schema"]["properties"],
           tuple(t["input_schema"]["required"]), "read") for t in tools.TOOLS if t["name"] == "modelling_guide"),
    Tool("projects_list", "Every model project, from agents and from the app's own chat. Any of them can be carried on.", _t_projects, kind="read"),
    Tool("project_get", "A model project's newest version, or an earlier one: four views, sizes, print check, sliders, script and links to its files.",
         _t_project, {"project": PROJECT, "version": whole()}, ("project",), "read"),
])
