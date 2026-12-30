"""Web interface, independent of the server that hosts it.

The host must check that a signed-in person sent the request before calling `post`.
`answer` in particular spends money, so it must never be reachable by an agent.

GET  /api/maker/status | chats | asks | chat?chat=&after=&wait= | file?chat=&name=
POST /api/maker/chat {chat?, text, attachments?, printer?, material?} -> {chat}
     /api/maker/attach (raw file, X-File-Name)    /api/maker/answer {ask, yes}
     /api/maker/adjust {chat, params}             /api/maker/stop {chat}
     /api/maker/keys {service, key}               /api/maker/blender {on}
"""
from __future__ import annotations

import mimetypes
import os
import re
from urllib.parse import unquote

from . import asks, keys, tools
from .chat import Room

FILE = re.compile(r"v\d+/(model\.stl|model\.glb|preview\.png|views\.png)")


def get(room: Room, path: str, q: dict):
    """Returns a dict, or (bytes, content type, download name or None)."""
    what = path.removeprefix("/api/maker/")
    if what == "status":
        return keys.status()
    if what == "chats":
        return {"chats": room.list()}
    if what == "asks":
        return {"asks": room.questions()}
    if what == "chat":
        return room.get(q.get("chat", "")).since(int(q.get("after") or 0), float(q.get("wait") or 0))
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
    kind = {".stl": "model/stl", ".glb": "model/gltf-binary"}.get(p[-4:]) or mimetypes.guess_type(p)[0]
    return body, kind, os.path.basename(p) if p.endswith(".stl") else None


def attach(room: Room, name: str, body: bytes) -> dict:
    return tools.attach(room.root, unquote(name or ""), body)


def post(room: Room, path: str, d: dict) -> dict:
    what = path.removeprefix("/api/maker/")
    if what == "chat":
        c = room.get(d["chat"]) if d.get("chat") else room.new()
        c.say(d.get("text", ""), d.get("attachments") or [], d.get("printer"), d.get("material"))
        return {"chat": c.id}
    if what == "answer":
        a = asks.answer(room.root, d["ask"], d.get("yes") is True)
        return {"ask": a["id"], "yes": a["state"] == "yes"}
    if what == "adjust":
        return room.get(d["chat"]).adjust(d["params"])
    if what == "stop":
        room.get(d["chat"]).stop_now.set()
        return {"stopping": True}
    if what == "keys":
        return keys.save(d["service"], d.get("key", ""))
    if what == "blender":
        return keys.set_blender(d.get("on") is True)
    raise FileNotFoundError("not found")
