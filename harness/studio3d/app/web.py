"""The small contract between the server and each feature."""
from __future__ import annotations

import json
from dataclasses import dataclass, field
from typing import Any, Callable, Iterable


@dataclass
class Request:
    method: str
    path: str
    query: dict[str, str]
    headers: Any
    body: bytes
    app: Any                       # server.App: .out, .uploads, .downloads, .lock, .job_dir(), .upload_path()

    def json(self) -> dict:
        d = json.loads(self.body or b"{}")
        if not isinstance(d, dict):
            raise ValueError("bad request")
        return d


@dataclass
class Response:
    body: bytes
    ctype: str = "application/octet-stream"
    status: int = 200
    headers: dict = field(default_factory=dict)
    stream: Iterable[bytes] | None = None     # sent piece by piece instead of body; closed when the browser leaves


Handler = Callable[[Request], "dict | list | Response"]


@dataclass
class Feature:
    """routes maps "METHOD /path" to a handler. End a path with /* to take everything under it.

    Every route already requires a signed-in person. Agents only ever reach the MCP tools, so a
    route is the right place for a button that must be pressed by a person.
    A handler returns something JSON can hold, or a Response. ValueError, PermissionError,
    FileNotFoundError, RuntimeError and TimeoutError messages are shown to the person as they are.
    """
    id: str
    routes: dict[str, Handler]
    start: Callable[[Any], Any] | None = None      # called once with the App when it begins serving

    def find(self, method: str, path: str) -> Handler | None:
        exact = self.routes.get(f"{method} {path}")
        if exact:
            return exact
        for key, fn in self.routes.items():
            m, _, p = key.partition(" ")
            if m in (method, "*") and (p == path or p.endswith("/*") and path.startswith(p[:-1])):
                return fn
        return None
