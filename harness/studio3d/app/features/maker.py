"""The chat: words, photos and sliders to a printable model. The work is in studio3d/maker/."""
from __future__ import annotations

import threading

from ...maker import api, keys
from ...maker.room import Room
from ..web import Feature, Request, Response

_rooms: dict[str, Room] = {}
_guard = threading.Lock()


def room(app) -> Room:
    with _guard:
        if app.out not in _rooms or _rooms[app.out].lock is not app.lock:
            _rooms[app.out] = Room(app.out, app.lock)
        return _rooms[app.out]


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


FEATURE = Feature("maker", {"GET /api/maker/*": _get, "POST /api/maker/*": _post}, private={
    "GET /api/maker/tools": lambda r: api.toolbox(),
    "GET /api/maker/claude-key": _claude,
    "GET /api/maker/file": _get,
    "POST /api/maker/facts": lambda r: api.facts(room(r.app), r.json()),
    "POST /api/maker/tool": _tool,
    "POST /api/maker/stop": _post,
})
