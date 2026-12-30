"""The small contract between the server and each feature: routes for people, tools for agents."""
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
    app: Any                       # this person's desk, see server.Desk: .out, .uploads, .downloads, .lock, .job_dir(), .upload_path(), .need()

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
class Tool:
    """One thing an outside agent can do, over /mcp and over stdio.

    run(call, **inputs) gets a Call (app/agents.py): call.app like a Request's, call.file(ref) to turn a file the
    agent names into a path, call.link(path) to hand one back. Return JSON data, or a list of MCP content blocks
    (agents.picture(path) makes one). Raise ValueError and friends with a message in plain words.

    Starting a print or spending money needs call.may("prints") or call.may("credits"), a switch only a person can flip,
    or a question the person answers in the app. Typing an access code or key is never a tool.
    """
    name: str
    description: str               # what it does and when to use it; the agent sees nothing else
    run: Callable[..., Any]
    inputs: dict = field(default_factory=dict)            # JSON Schema properties
    required: tuple = ()
    kind: str = "change"           # "read" changes nothing, "change" can be undone or redone, "careful" can't
    needs: str = ""                # a right the agent's owner must have, from people.RIGHTS


# ---- shorthand for Tool.inputs

def text(about: str = "", **k) -> dict:
    return {"type": "string", **({"description": about} if about else {}), **k}


def number(about: str = "", **k) -> dict:
    return {"type": "number", **({"description": about} if about else {}), **k}


def whole(about: str = "", **k) -> dict:
    return {"type": "integer", **({"description": about} if about else {}), **k}


def yes(about: str = "", **k) -> dict:
    return {"type": "boolean", **({"description": about} if about else {}), **k}


def one_of(choices, about: str = "") -> dict:
    return text(about, enum=list(choices))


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
    tools: list[Tool] = field(default_factory=list)      # what outside agents can do here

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
