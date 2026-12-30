"""How a phone reaches the app, and the key for agents outside it."""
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
    return {"agent": auth.agent_on(), "agent_seen": auth.agent_seen(), "phone_url": url or None, "container": inside}


def _agent(req: Request) -> dict:
    if req.json().get("on"):
        return {"key": auth.new_agent_key()}
    auth.remove_agent_key()
    return {"key": None}


FEATURE = Feature("account", {"GET /api/account": _status, "POST /api/account/agent": _agent})
