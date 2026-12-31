"""Optional MCP servers: Meshy's (hosted) and MCP for Blender (local).

Both are separate programs. This Blender is the person's own, with its window open; the one that needs no window is in
engines/. It runs with its safe mode on and usage reporting off, and
only the tools listed here can be reached: its cloud render and generation tools cost money.
"""
from __future__ import annotations

import asyncio
import glob
import json
import os
import socket
import subprocess
import threading
import uuid

from .. import helper
from ..rust import either
from . import keys

MESHY_URL = "https://mcp.meshy.ai/mcp"
FREE = {"meshy": {"get_balance", "get_account", "get_task", "list_tasks", "list_animations", "download_model"},
        "blender": {"execute_blender_code", "look", "get_scene_info", "get_addon_status"}}
# credits from docs.meshy.ai/en/api/pricing; tools missing here say "some"
COST = {"text_to_3d_preview": "about 20", "text_to_3d_refine": "about 10", "image_to_3d": "20 to 35",
        "multi_image_to_3d": "20 to 35", "text_to_image": "3 to 9", "image_to_image": "3 to 12",
        "image_to_relief": "20", "texture_model": "10 to 15", "remesh_model": "5", "resize_model": "1",
        "check_rigging": "1", "rig_model": "5", "animate_model": "3 or more", "text_to_motion": "3 to 10"}


def allowed(service: str, tool: str) -> bool:
    return tool in FREE[service] or (service == "meshy" and tool in COST)


def _target(service: str):
    import mcp
    from mcp.client.streamable_http import create_mcp_http_client, streamable_http_client
    if service == "meshy":
        http = create_mcp_http_client(headers={"Authorization": f"Bearer {keys.get('meshy')}"})
        return streamable_http_client(os.environ.get("STUDIO3D_MESHY_MCP_URL", MESHY_URL), http_client=http)
    cmd = keys.blender_command()
    env = {k: v for k, v in os.environ.items() if k in ("BLENDER_HOST", "BLENDER_PORT", "PATH", "HOME")}
    return mcp.StdioServerParameters(command=cmd[0], args=cmd[1:], env={**env, "BLENDER_MCP_SAFE_MODE": "1", "DISABLE_TELEMETRY": "true"})


class _Link:
    """One connection per service, kept open between calls and closed after five quiet minutes. Opening one costs seconds."""

    IDLE = 300
    _loop = None

    def __init__(self, service: str):
        self.service, self.turn = service, threading.Lock()          # the Blender add-on talks to one client at a time
        self.client = self.stop = self.task = self.made_for = self.tools = None

    @classmethod
    def loop(cls):
        if cls._loop is None:
            cls._loop = asyncio.new_event_loop()
            threading.Thread(target=cls._loop.run_forever, daemon=True).start()
        return cls._loop

    def _for(self):
        """What the open connection depends on: a changed key or address needs a new one."""
        names = ("STUDIO3D_MESHY_MCP_URL",) if self.service == "meshy" else ("STUDIO3D_BLENDER_MCP", "BLENDER_HOST", "BLENDER_PORT")
        return (keys.get("meshy") if self.service == "meshy" else None, *(os.environ.get(n) for n in names))

    async def _hold(self, up: asyncio.Future, stop: asyncio.Event):
        import mcp
        try:
            async with mcp.Client(_target(self.service), read_timeout_seconds=180) as c:
                up.set_result(c)
                while not stop.is_set():
                    self.used = False
                    try:
                        await asyncio.wait_for(stop.wait(), self.IDLE)
                    except TimeoutError:
                        if not self.used and not self.turn.locked():
                            break
        except BaseException as e:
            if not up.done():
                up.set_exception(e if isinstance(e, Exception) else RuntimeError(type(e).__name__))
        finally:
            if self.stop is stop:
                self.client = self.stop = self.task = None

    async def _open(self):
        up, self.stop, self.made_for = asyncio.get_running_loop().create_future(), asyncio.Event(), self._for()
        self.task = asyncio.create_task(self._hold(up, self.stop))
        self.client = await asyncio.wait_for(up, 90)                 # the first Blender call may still be fetching its server
        self.tools = (await self.client.list_tools()).tools

    async def _close(self):
        stop, task = self.stop, self.task
        self.client = self.stop = self.task = None
        if stop:
            stop.set()
            await asyncio.wait([task], timeout=10)

    async def _do(self, fn, again: bool):
        if self.client and self.made_for != self._for():
            await self._close()
        fresh = self.client is None
        if fresh:
            await self._open()
        self.used = True
        try:
            return await fn(self)
        except Exception:
            await self._close()
            if fresh or not again:
                raise
        await self._open()                                           # it had gone stale while nobody was using it
        return await fn(self)

    def run(self, fn, again: bool = True, limit: float = 400):
        """``again``: calling it a second time is harmless."""
        f = asyncio.run_coroutine_threadsafe(self._do(fn, again), self.loop())
        try:
            return f.result(limit)
        except BaseException:
            f.cancel()
            raise


_links = {"meshy": _Link("meshy"), "blender": _Link("blender")}


@either
def _hang_up() -> None:
    for link in _links.values():
        if link.client:
            asyncio.run_coroutine_threadsafe(link._close(), link.loop()).result(15)


def close() -> None:
    _hang_up()


@either
def _talk(service: str, command: list[str] | None, tool: str | None, args: dict | None, again: bool, wait: bool = True) -> dict:
    """The tools of a service, or what one of them says, as MCP has it. ``again``: calling it a second time is harmless.
    Without ``wait``, {busy} when somebody else is talking. `command` is only for Rust, which can't ask keys for it."""
    once = str(uuid.uuid4())

    async def go(on):
        if tool is None:
            return {"tools": [{"name": t.name, "description": t.description, "inputSchema": t.input_schema} for t in on.tools]}
        t = next((t for t in on.tools if t.name == tool), None)
        more = {"request_id": once} if t and "request_id" in (t.input_schema.get("properties") or {}) else {}
        r = await on.client.call_tool(tool, {**more, **args})        # Meshy never charges twice for the same request_id
        return {"content": [b.model_dump(by_alias=True, mode="json") for b in r.content], "isError": r.is_error}
    link = _links[service]
    if not link.turn.acquire(blocking=wait):
        return {"busy": True}
    try:
        return link.run(go, again)
    except Exception as e:
        while isinstance(e, BaseExceptionGroup):
            e = e.exceptions[0]
        raise RuntimeError(str(e) or type(e).__name__) from None
    finally:
        link.turn.release()


def _run(service: str, tool: str | None = None, args: dict | None = None, again: bool = True) -> dict:
    if service not in FREE:
        raise ValueError("choose meshy or blender")
    s = keys.status()[service]
    if not s["connected"]:
        raise RuntimeError(f"{service.title()} isn't connected. It needs {s['needs']}. The person turns it on in settings.")
    try:
        return _talk(service, keys.blender_command() if service == "blender" else None, tool, args, again)
    except RuntimeError as e:
        key = keys.get("meshy")
        raise RuntimeError(f"{service.title()} didn't answer: {str(e).replace(key, '[key]') if key else e}"[:600]) from None


def blender_app() -> str | None:
    """Blender's own program on this computer, if the person has it."""
    from ..render import _blender_bin
    found = [_blender_bin(), *glob.glob("/Applications/Blender*.app/Contents/MacOS/Blender"),
             *glob.glob(os.path.expanduser("~/Applications/Blender*.app/Contents/MacOS/Blender")),
             *glob.glob(os.path.join(os.environ.get("ProgramFiles", r"C:\Program Files"), "Blender Foundation", "Blender*", "blender.exe"))]
    return next((p for p in found if p), None)


# runs in MCP for Blender's own environment: its installer finds Blender, puts the add-on in and switches it on.
# Only the add-on: `setup` would also write itself into the settings of every AI app on the computer
_ADD_ON = """
import json
from blender_mcp import setup_cli as s
if s.blender_is_running():
    r = {"open": True}
else:
    o = s.setup_addon(False)
    r = {"open": False, "installed": o.installed, "enabled": o.enabled, "lines": o.lines}
print("RESULT " + json.dumps(r))
"""


@either
def add_on() -> dict:
    """Put the add-on into the person's Blender. -> {ok, text}"""
    from . import engines
    if not blender_app():
        return {"ok": False, "text": "Blender isn't installed on the computer running this app"}
    tool = engines.uv()
    if not tool:
        return {"ok": False, "text": "The installer that comes with the app is missing. Update the app and try again"}
    try:
        r = helper.run([tool, "tool", "run", "--from", keys.BLENDER_MCP.replace("@", "=="), "python", "-c", _ADD_ON],
                           env=engines._clean_env(DISABLE_TELEMETRY="true"), capture_output=True, text=True, errors="replace", timeout=300)
        got = json.loads(next(x for x in r.stdout.splitlines() if x.startswith("RESULT "))[7:])
    except subprocess.TimeoutExpired:
        return {"ok": False, "text": "Setting up the add-on took too long. Try again"}
    except (OSError, ValueError, StopIteration):
        return {"ok": False, "text": "The add-on couldn't be set up. Check the internet connection and try again"}
    if got["open"]:
        return {"ok": False, "text": "Blender is open. Quit it, then switch this on again, so the add-on can go in"}
    if not got["enabled"]:
        return {"ok": False, "text": "Open Blender once, quit it, then switch this on again" if any("hasn't been opened" in x for x in got["lines"])
                else (got["lines"] or ["The add-on couldn't be set up"])[-1][:300]}
    return {"ok": True, "text": "The add-on is in. Open Blender and it connects by itself"}


@either
def test_blender() -> dict:
    """Is Blender open, with the add-on listening? Changes nothing in it."""
    host, port = os.environ.get("BLENDER_HOST", "localhost"), int(os.environ.get("BLENDER_PORT") or 9876)
    try:
        socket.create_connection((host, port), timeout=3).close()
    except OSError:
        here = host in ("localhost", "127.0.0.1", "::1")
        if here and not blender_app():
            return {"ok": False, "text": "Blender isn't installed on the computer running this app"}
        return {"ok": False, "text": "Blender is closed. Open it and it connects by itself" if here else
                f"Blender isn't answering on {host}. Open it there and press Connect to MCP server in the add-on"}
    try:
        r = _talk("blender", keys.blender_command(), "get_addon_status", {}, True, False)
        if r.get("busy"):
            return {"ok": True, "text": "Connected, working now"}
        said = "".join(b["text"] for b in r["content"] if b["type"] == "text")
        info = json.JSONDecoder().raw_decode(said)[0]
        v = info.get("blender_version")
        v = ".".join(map(str, v)) if isinstance(v, list) else v
        return {"ok": True, "text": f"Connected, Blender {v}" if v else "Connected"}
    except Exception:
        return {"ok": False, "text": "Something is listening, but the Blender add-on didn't answer. Restart Blender"}


@either
def list_tools(service: str) -> list[dict]:
    return [{"name": t["name"], "about": (t.get("description") or "")[:700], "inputs": t["inputSchema"],
             "costs": None if t["name"] in FREE[service] else f"{COST[t['name']]} Meshy credits"}
            for t in _run(service)["tools"] if allowed(service, t["name"])]


@either
def call(service: str, tool: str, args: dict) -> list[dict]:
    """Returns Claude content blocks."""
    if service not in FREE or not allowed(service, tool):
        raise ValueError(f"{tool} isn't available here")
    r = _run(service, tool, args, again=tool in FREE["meshy"])
    out = []
    for b in r.get("content") or []:
        if b["type"] == "text":
            out.append({"type": "text", "text": b["text"][:20_000]})
        elif b["type"] == "image":
            out.append({"type": "image", "source": {"type": "base64", "media_type": b["mimeType"], "data": b["data"]}})
    if r.get("isError"):
        raise RuntimeError(" ".join(b["text"] for b in out if b["type"] == "text")[:1500] or f"{tool} failed")
    return out or [{"type": "text", "text": "done"}]
