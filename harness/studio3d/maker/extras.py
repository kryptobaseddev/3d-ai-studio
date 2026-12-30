"""Optional MCP servers: Meshy's (hosted) and MCP for Blender (local).

Both are separate programs. Blender runs with its safe mode on and usage reporting off, and
only the tools listed here can be reached: its cloud render and generation tools cost money.
"""
from __future__ import annotations

import asyncio
import json
import os
import socket
import threading

from . import keys

MESHY_URL = "https://mcp.meshy.ai/mcp"
FREE = {"meshy": {"get_balance", "get_task", "list_tasks", "list_animations", "download_model"},
        "blender": {"execute_blender_code", "look", "get_scene_info", "get_addon_status"}}
# credits from docs.meshy.ai/en/api/pricing; tools missing here say "some"
COST = {"text_to_3d_preview": "about 20", "text_to_3d_refine": "about 10", "image_to_3d": "20 to 35",
        "multi_image_to_3d": "20 to 35", "text_to_image": "3 to 9", "image_to_image": "3 to 12",
        "image_to_relief": "20", "texture_model": "10 to 15", "remesh_model": "5", "resize_model": "1",
        "check_rigging": "1", "rig_model": "5", "animate_model": "3 or more", "text_to_motion": "3 to 10"}
_one = threading.Lock()       # the Blender add-on talks to one client at a time


def allowed(service: str, tool: str) -> bool:
    return tool in FREE[service] or (service == "meshy" and tool in COST)


async def _with(service: str, fn):
    import mcp
    from mcp.client.streamable_http import create_mcp_http_client, streamable_http_client
    if service == "meshy":
        http = create_mcp_http_client(headers={"Authorization": f"Bearer {keys.get('meshy')}"})
        target = streamable_http_client(os.environ.get("STUDIO3D_MESHY_MCP_URL", MESHY_URL), http_client=http)
    else:
        cmd = keys.blender_command()
        env = {k: v for k, v in os.environ.items() if k in ("BLENDER_HOST", "BLENDER_PORT", "PATH", "HOME")}
        target = mcp.StdioServerParameters(command=cmd[0], args=cmd[1:], env={
            **env, "BLENDER_MCP_SAFE_MODE": "1", "DISABLE_TELEMETRY": "true"})
    async with mcp.Client(target, read_timeout_seconds=180) as c:
        return await fn(c)


def _run(service: str, fn):
    if service not in FREE:
        raise ValueError("choose meshy or blender")
    s = keys.status()[service]
    if not s["connected"]:
        raise RuntimeError(f"{service.title()} isn't connected. It needs {s['needs']}. The person turns it on in settings.")
    try:
        with _one:
            return asyncio.run(_with(service, fn))
    except Exception as e:
        while isinstance(e, BaseExceptionGroup):
            e = e.exceptions[0]
        msg = str(e) or type(e).__name__
        key = keys.get("meshy")
        raise RuntimeError(f"{service.title()} didn't answer: {msg.replace(key, '[key]') if key else msg}"[:600]) from None


def test_blender() -> dict:
    """Is Blender open, with the add-on listening? Changes nothing in it."""
    from ..render import _blender_bin
    if not keys.blender_command():
        return {"ok": False, "text": "Install uv on this computer first"}
    host, port = os.environ.get("BLENDER_HOST", "localhost"), int(os.environ.get("BLENDER_PORT") or 9876)
    try:
        socket.create_connection((host, port), timeout=3).close()
    except OSError:
        here = host in ("localhost", "127.0.0.1", "::1")
        if here and not _blender_bin():
            return {"ok": False, "text": "Blender isn't installed on the computer running this app"}
        return {"ok": False, "text": "Blender isn't answering. Open it and press Connect to MCP server in the add-on" + ("" if here else f" on {host}")}
    if not _one.acquire(blocking=False):
        return {"ok": True, "text": "Connected, working now"}
    try:
        async def go(c):
            return await c.call_tool("get_addon_status", {})
        said = "".join(b.text for b in asyncio.run(asyncio.wait_for(_with("blender", go), 60)).content if b.type == "text")
        info = json.JSONDecoder().raw_decode(said)[0]
        v = info.get("blender_version")
        v = ".".join(map(str, v)) if isinstance(v, list) else v
        return {"ok": True, "text": f"Connected, Blender {v}" if v else "Connected"}
    except Exception:
        return {"ok": False, "text": "Something is listening, but the Blender add-on didn't answer. Restart Blender"}
    finally:
        _one.release()


def list_tools(service: str) -> list[dict]:
    async def go(c):
        return (await c.list_tools()).tools
    return [{"name": t.name, "about": (t.description or "")[:700], "inputs": t.input_schema,
             "costs": None if t.name in FREE[service] else f"{COST[t.name]} Meshy credits"}
            for t in _run(service, go) if allowed(service, t.name)]


def call(service: str, tool: str, args: dict) -> list[dict]:
    """Returns Claude content blocks."""
    if service not in FREE or not allowed(service, tool):
        raise ValueError(f"{tool} isn't available here")

    async def go(c):
        return await c.call_tool(tool, args)
    r = _run(service, go)
    out = []
    for b in r.content:
        if b.type == "text":
            out.append({"type": "text", "text": b.text[:20_000]})
        elif b.type == "image":
            out.append({"type": "image", "source": {"type": "base64", "media_type": b.mime_type, "data": b.data}})
    if r.is_error:
        raise RuntimeError(" ".join(b["text"] for b in out if b["type"] == "text")[:1500] or f"{tool} failed")
    return out or [{"type": "text", "text": "done"}]
