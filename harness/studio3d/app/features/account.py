"""Phones and browsers that are signed in, and the key for agents."""
from __future__ import annotations

import os

from .. import auth
from ..server import in_container as _in_container, lan_ip
from ..web import Feature, Request


def _status(req: Request) -> dict:
    port = req.app.server_address[1]
    scheme = "https" if req.app.secure else "http"
    url = os.environ.get("STUDIO3D_URL")
    in_container = _in_container()
    open_to_network = req.app.host not in ("127.0.0.1", "localhost", "::1")
    if not url and open_to_network and not in_container and (ip := lan_ip()):
        url = f"{scheme}://{ip}:{port}"
    return {"devices": auth.devices(), "agent": auth.agent_on(), "password": auth.has_password(), "phone_url": url,
            "open_to_network": open_to_network and not in_container, "container": in_container, "https": req.app.secure}


def _drop(req: Request) -> dict:
    auth.remove_device(req.json()["id"])
    return {"devices": auth.devices()}


def _password(req: Request) -> dict:
    d = req.json()
    auth.change_password(str(d.get("password", "")), d.get("current"))
    return {"password": True}


def _agent(req: Request) -> dict:
    if req.json().get("on"):
        return {"key": auth.new_agent_key()}
    auth.remove_agent_key()
    return {"key": None}


FEATURE = Feature("account", {
    "GET /api/account": _status,
    "POST /api/account/code": lambda r: {"code": auth.new_code(10)},
    "POST /api/account/password": _password,
    "POST /api/account/remove": _drop,
    "POST /api/account/agent": _agent,
})
