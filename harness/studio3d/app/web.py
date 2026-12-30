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
    person: str                    # who pressed the button; empty on a private route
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

    Every route in `routes` needs a signed-in person, so it is the right place for a button that must be
    pressed by a person. The chat's own tools can't call them. Routes in `private` are the other way round:
    only the web server itself can call those (the chat's tools, a saved key), never a browser.
    A handler returns something JSON can hold, or a Response. ValueError, PermissionError,
    FileNotFoundError, RuntimeError and TimeoutError messages are shown to the person as they are.
    """
    id: str
    routes: dict[str, Handler]
    start: Callable[[Any], Any] | None = None      # called once with the App when it begins serving
    private: dict[str, Handler] = field(default_factory=dict)

    def find(self, method: str, path: str, private: bool = False) -> Handler | None:
        routes = self.private if private else self.routes
        exact = routes.get(f"{method} {path}")
        if exact:
            return exact
        for key, fn in routes.items():
            m, _, p = key.partition(" ")
            if m in (method, "*") and (p == path or p.endswith("/*") and path.startswith(p[:-1])):
                return fn
        return None
