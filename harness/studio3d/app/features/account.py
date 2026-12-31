"""How a phone reaches the app, and the keys for agents outside it."""
from __future__ import annotations

import os
import time

from ... import journal, notices
from ...shelf import store
from .. import auth
from ..agents import Call
from ..server import in_container, lan_ip
from ..web import Feature, Request


def _status(req: Request) -> dict:
    url, inside = os.environ.get("STUDIO3D_URL"), in_container()
    open_to_network = os.environ.get("APP_HOST", "127.0.0.1") not in ("127.0.0.1", "localhost", "::1")
    if not url and open_to_network and not inside and (ip := lan_ip()):
        url = f"{'https' if os.environ.get('STUDIO3D_HTTPS') == '1' else 'http'}://{ip}:{os.environ.get('APP_PORT', '8765')}"
    return {"agents": auth.agents(req.app.home), "phone_url": url or None, "container": inside}


def _new_agent(req: Request) -> dict:
    req.app.need("agents")
    return auth.new_agent(req.json().get("name") or "", req.app.home)


def _allow_agent(req: Request) -> dict:
    d = req.json()
    if d["what"] == "reports" and d.get("on") is True:
        req.app.need("agents")
    auth.allow(d["id"], d["what"], d.get("on") is True, req.app.home)
    return {"agents": auth.agents(req.app.home)}


def _rename_agent(req: Request) -> dict:
    d = req.json()
    auth.rename(d["id"], d["name"], req.app.home)
    return {"agents": auth.agents(req.app.home)}


def _check_agent(req: Request) -> dict:
    """What this agent would get right now, asked the way it asks."""
    a = next((a for a in auth.agents(req.app.home) if a["id"] == req.json()["id"]), None)
    if not a:
        raise ValueError("that agent was already removed")
    server, began = req.app.agents, time.perf_counter()
    call = Call(req.app, a["name"], {"id": a["id"]})
    server.answer({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}, call)
    tools = server.answer({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}, call)["result"]["tools"]
    return {"tools": len(tools), "all": len(server.tools), "ms": round((time.perf_counter() - began) * 1000)}


def _remove_agent(req: Request) -> dict:
    auth.remove_agent(req.json()["id"], req.app.home)
    return {"agents": auth.agents(req.app.home)}


def _whose(req: Request) -> dict:
    """Whose agent holds this key, so the web server can look up what that person may do."""
    a = auth.agent(f"Bearer {req.json()['key']}")
    return {"home": a["home"] if a else None}


def _connected(req: Request) -> dict:
    """The person pressed Allow for an agent that signs in."""
    req.app.need("agents")
    d = req.json()
    return auth.connected(d["client"], d.get("name") or "", req.app.home)


def _of(req: Request) -> dict:
    a = auth.of(req.app.home, client=req.json()["client"])
    return {"id": a["id"] if a else None}


def _gone(req: Request) -> dict:
    """An admin removed a person. Their folder and keys go; the web server deletes the account and the chats."""
    home = req.json()["home"]
    req.app.need("admin")
    with req.app.lock:
        req.app.main.forget(home)
        if user := req.json().get("user"):
            store.leave(user, req.app.user)
    auth.forget(home)
    journal.forget(home)
    notices.forget(home)
    return {"gone": True}


# all of these need a signed-in person: an agent must never be able to widen what it may do
FEATURE = Feature("account", {
    "GET /api/account": _status,
    "POST /api/account/agent": _new_agent,
    "POST /api/account/agent/allow": _allow_agent,
    "POST /api/account/agent/rename": _rename_agent,
    "POST /api/account/agent/check": _check_agent,
    "POST /api/account/agent/remove": _remove_agent,
}, private={
    "POST /private/agent-owner": _whose,
    "POST /private/agent-connected": _connected,
    "POST /private/agent-of": _of,
    "POST /private/person-gone": _gone,
})
