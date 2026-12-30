"""Files in the app: models, pictures and zips a person or an agent sent."""
from __future__ import annotations

import base64
import binascii
import os

from ...easy import pipeline
from ...find import api as find
from ...maker import tools as maker
from ...templates import END
from ...tools import core
from ..agents import Call
from ..web import Feature, Tool, text

KINDS = tuple(dict.fromkeys([*pipeline.EXTS, *maker.PHOTOS, *(e for k in core.FILES for e in core.FILES[k]), END]))
SMALL = 12 * 1024 * 1024


def _keep(app, name: str, body: bytes) -> dict:
    """The file's name in the app, which may differ if another file already has it."""
    if not body:
        raise ValueError("that file is empty")
    if name.lower().endswith(".zip"):
        card = find.add(find.Place(app.out, app.downloads), name, body)
        return {"zip": card["file"], "holds": card.get("inside"), "next": "find_import with this zip"}
    stem, ext = os.path.splitext(os.path.basename(name).lstrip("."))
    stem = "".join(c if c.isalnum() or c in "-_ " else "-" for c in stem)[:80].strip() or "file"
    for n in range(1, 1000):
        to = f"{stem}{f'-{n}' if n > 1 else ''}{ext.lower()}"
        path = os.path.join(app.uploads, to)
        try:
            with open(path, "xb") as f:
                f.write(body)
            return {"file": to}
        except FileExistsError:
            with open(path, "rb") as f:
                if f.read() == body:
                    return {"file": to}
    raise ValueError("too many files with that name")


def _send(call: Call, name: str, content_base64: str | None = None) -> dict:
    if not name.lower().endswith((*KINDS, ".zip")):
        raise ValueError(f"use one of {', '.join(KINDS)} or .zip")
    if content_base64 is not None:
        if len(content_base64) > SMALL * 4 // 3:
            raise ValueError("that is too big to send this way. Call this without content_base64 and use the address it gives")
        try:
            return _keep(call.app, name, base64.b64decode(content_base64, validate=True))
        except binascii.Error:
            raise ValueError("content_base64 is not base64") from None
    if call.local:
        with open(call.file(name), "rb") as f:
            return _keep(call.app, os.path.basename(name), f.read())
    to = f"{call.base}/mcp/files/{call.app.agents.files.expect(os.path.basename(name), lambda n, body: _keep(call.app, n, body))}"
    return {"send_to": to, "command": f"curl -T PATH_TO_THE_FILE {to}",
            "next": "The answer holds `file`, the name to give other tools. The address works once, for an hour."}


def _list(call: Call) -> dict:
    with os.scandir(call.app.uploads) as it:
        files = [(e.stat().st_mtime, e.name, e.stat().st_size) for e in it if e.is_file() and e.name.lower().endswith(KINDS)]
    return {"files": [{"file": n, "bytes": b, "made": m} for m, n, b in sorted(files, reverse=True)[:100]]}


def _get(call: Call, file: str) -> dict:
    path = call.file(file)
    return {"file": file, "bytes": os.path.getsize(path), "link": call.link(path)}


FEATURE = Feature("files", {}, tools=[
    Tool("file_send", "Send a model (STL, 3MF, OBJ, PLY, GLB), picture, SVG, sound, .template or zip into the app, so other tools can use it by name. "
         "Returns an address to upload to with one command, which is best for anything over a few kB. Use content_base64 only if "
         "you can't run commands.", _send,
         {"name": text("file name with its ending, or its path if you run on the app's computer"), "content_base64": text()}, ("name",)),
    Tool("files_list", "Models and pictures in the app that tools can use by name, newest first.", _list, kind="read"),
    Tool("file_get", "A link to fetch one file from files_list.", _get, {"file": text()}, ("file",), "read"),
])
