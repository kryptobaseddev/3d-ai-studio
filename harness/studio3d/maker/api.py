"""Web interface, independent of the server that hosts it.

`get` and `post` are for a signed-in person's browser. `answer` spends money, so nothing a model steers may reach it.

For the page:
GET  /api/maker/status | asks | previews | adjustable?from= | made?chat= | file?chat=&name= | file?attachment=
POST /api/maker/new {} -> {chat}          /api/maker/attach (raw file, X-File-Name)          /api/maker/attach-kept {upload}
     /api/maker/answer {ask, yes}         /api/maker/adjust {chat, params}
     /api/maker/open {from, params?, chat?} -> {chat, model}       from: print:JOB, design:NAME, template:ID, file:UPLOAD
     /api/maker/stop {chat}               /api/maker/keys {service, key}      /api/maker/blender {on}
     /api/maker/engine {on}: fetch or remove the Blender that needs no window
      /api/maker/test {service} -> {ok, text}

Private, for the conversation in the web server:
GET  /api/maker/tools -> {system, tools}     /api/maker/claude-key -> {key, model}
POST /api/maker/facts {chat, attachments, at} -> {text}      `at` is what is on screen, see screen.py
     /api/maker/tool {chat, call, tool, inputs} -> one JSON object per line, see room.Chat.run
                     {chat, call, again: true} -> how a call from before a restart ended, without running it
"""
from __future__ import annotations

import json
import mimetypes
import os
import re
import shutil
from urllib.parse import unquote

from .. import origin
from . import asks, engines, incoming, keys, measure, prompt, shape, tools
from .room import Room

FILE = re.compile(r"v\d+/(model\.stl|model\.glb|color\.3mf|preview\.png|views\.png)|seen/[0-9a-f]{40}\.(png|jpg|webp)")


def get(room: Room, path: str, q: dict):
    """Returns a dict, or (bytes, content type, download name or None)."""
    what = path.removeprefix("/api/maker/")
    if what == "status":
        return keys.status()
    if what == "previews":
        return {"previews": room.previews()}
    if what == "asks":
        return {"asks": room.questions()}
    if what == "adjustable":
        return adjustable(room, q)
    if what == "made":
        return {"events": room.get(q.get("chat", "")).events()}
    if what == "file":
        return _file(room, q)
    raise FileNotFoundError("not found")


def _file(room: Room, q: dict):
    name = q.get("name", "")
    if q.get("attachment"):
        p = tools.attachment(room.root, q["attachment"])
        if not p.endswith(".jpg"):
            raise FileNotFoundError("not a picture")
    else:
        if not FILE.fullmatch(name):
            raise FileNotFoundError("not found")
        p = os.path.join(room.get(q.get("chat", "")).work.dir, name)
    if not os.path.isfile(p):
        raise FileNotFoundError("not found")
    with open(p, "rb") as f:
        body = f.read()
    kind = {".stl": "model/stl", ".glb": "model/gltf-binary", ".3mf": "model/3mf"}.get(p[-4:]) or mimetypes.guess_type(p)[0]
    return body, kind, os.path.basename(p) if p.endswith((".stl", ".3mf")) else None


def attach(room: Room, name: str, body: bytes) -> dict:
    return tools.attach(room.root, unquote(name or ""), body)


def post(room: Room, path: str, d: dict) -> dict:
    what = path.removeprefix("/api/maker/")
    if what == "new":
        return {"chat": room.new().id}
    if what == "attach-kept":
        return incoming.have(room.root, str(d.get("upload")))
    if what == "answer":
        a = asks.answer(room.root, d["ask"], d.get("yes") is True)
        return {"ask": a["id"], "yes": a["state"] == "yes"}
    if what == "adjust":
        return room.get(d["chat"]).adjust(d["params"])
    if what == "open":
        return _open(room, d)
    if what == "stop":
        room.get(d["chat"]).stop()
        return {"stopped": True}
    if what == "keys":
        key = (d.get("key") or "").strip()
        if key and d["service"] in ("claude", "meshy") and key.isascii() and key.startswith(keys.PREFIX[d["service"]]):
            keys.test(d["service"], key)              # a key the service refuses is not saved
        return keys.save(d["service"], key)
    if what == "test":
        try:
            return keys.test(d["service"])
        except keys.Refused as e:
            return {"ok": False, "text": str(e)}
    if what == "blender":
        return keys.set_blender(d.get("on") is True)
    if what == "engine":
        return engines.set_up_blender() if d.get("on") is True else engines.remove_blender()
    raise FileNotFoundError("not found")


def _open(room: Room, d: dict) -> dict:
    from .. import tools as T
    from ..tools import core
    source, params = str(d.get("from")), dict(d.get("params") or {})
    if source.startswith("template:"):
        # a file sent to the app before, by its name
        params = core.with_paths(T.get(source.partition(":")[2]), params, lambda n: os.path.join(room.out, "_uploads", os.path.basename(n)))
    elif params:
        raise ValueError("only a template is opened with settings")
    chat = room.get(d["chat"]) if d.get("chat") else room.new()
    try:
        return {"chat": chat.id, "model": chat.open(source, params)}
    except Exception:
        if not d.get("chat"):
            shutil.rmtree(chat.work.dir, ignore_errors=True)         # nothing opened, so no empty chat is left behind
        raise


def adjustable(room: Room, q: dict) -> dict:
    """What a page can say about a model before opening it."""
    source = str(q.get("from"))
    if source.startswith("template:"):
        made, name = {"design": {"tool": source.partition(":")[2]}}, None
    else:
        made, path, name = origin.locate(room.out, source)
    why = origin.why_not(made)
    out = {"adjustable": why is None, "why": why, "name": name}
    if why and why != origin.FIXED and q.get("check"):
        try:
            out["rebuild"] = measure.sizes(shape.load(path))["rebuild"]
        except ValueError as e:                                      # too much detail, or not a solid shape
            out["rebuild"] = {"fit": "poor", "percent": None, "says": f"{str(e)[:1].upper()}{str(e)[1:]}."}
    return out


def toolbox() -> dict:
    return {"system": prompt.system_text(), "tools": tools.TOOLS}


def facts(room: Room, d: dict) -> dict:
    return {"text": prompt.facts(room.get(d["chat"]).work, d.get("attachments") or [], d.get("at"))}


def run_tool(room: Room, d: dict):
    """One JSON object per line, as things happen."""
    chat, call = room.get(d["chat"]), str(d["call"])
    for e in chat.again(call) if d.get("again") is True else chat.run(call, d["tool"], d.get("inputs") or {}):
        yield (json.dumps(e) + "\n").encode()
