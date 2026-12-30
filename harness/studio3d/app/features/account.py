"""How a phone reaches the app, and the keys for agents outside it."""
from __future__ import annotations

import os

from .. import auth
from ..server import in_container, lan_ip
from ..web import Feature, Request


def _status(req: Request) -> dict:
    url, inside = os.environ.get("STUDIO3D_URL"), in_container()
    open_to_network = os.environ.get("APP_HOST", "127.0.0.1") not in ("127.0.0.1", "localhost", "::1")
    if not url and open_to_network and not inside and (ip := lan_ip()):
        url = f"{'https' if os.environ.get('STUDIO3D_HTTPS') == '1' else 'http'}://{ip}:{os.environ.get('APP_PORT', '8765')}"
    return {"agents": auth.agents(), "phone_url": url or None, "container": inside}


def _new_agent(req: Request) -> dict:
    return auth.new_agent(req.json().get("name") or "")


def _allow_agent(req: Request) -> dict:
    d = req.json()
    auth.allow(d["id"], d["what"], d.get("on") is True)
    return {"agents": auth.agents()}


def _remove_agent(req: Request) -> dict:
    auth.remove_agent(req.json()["id"])
    return {"agents": auth.agents()}


# all of these need a signed-in person: an agent must never be able to widen what it may do
FEATURE = Feature("account", {
    "GET /api/account": _status,
    "POST /api/account/agent": _new_agent,
    "POST /api/account/agent/allow": _allow_agent,
    "POST /api/account/agent/remove": _remove_agent,
})
