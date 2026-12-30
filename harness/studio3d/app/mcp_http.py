"""The same MCP tools as mcp/server.py, over HTTP (one JSON reply per POST, no stream)."""
from __future__ import annotations

import importlib.util
import json
import os

_server = None


def _load():
    global _server
    if _server is None:
        from .server import ROOT
        spec = importlib.util.spec_from_file_location("studio3d_mcp_server", os.path.join(ROOT, "mcp", "server.py"))
        _server = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(_server)
    return _server


def client_name(body: bytes) -> str | None:
    """What the agent calls itself when it first connects. Shown to the person, so kept short and plain."""
    try:
        c = json.loads(body)["params"]["clientInfo"]
        name = (c.get("title") or c["name"]).split(" (via ")[0]
        return "".join(x for x in name if x.isprintable())[:40] or None
    except (ValueError, KeyError, TypeError, AttributeError):
        return None


def answer(body: bytes) -> tuple[int, dict | None]:
    try:
        req = json.loads(body)
        if not isinstance(req, dict):
            raise ValueError
    except ValueError:
        return 400, {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "send one JSON-RPC message"}}
    args = (req.get("params") or {}).get("arguments") if req.get("method") == "tools/call" else None
    if isinstance(args, dict):
        for k in ("out", "save"):        # an agent on another machine doesn't choose where files are written here
            args.pop(k, None)
    reply = _load().handle(req)
    return (202, None) if reply is None else (200, reply)
