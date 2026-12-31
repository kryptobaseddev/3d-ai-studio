"""The MCP server: everything outside agents can do here.

Each feature lists its own tools (web.Tool), and this file only speaks the protocol. The app serves them at /mcp
to agents holding a key; `studio3d mcp` serves the same list over stdio to an agent on this computer.
Both the 2026-07-28 protocol and the older handshake ones work.
"""
from __future__ import annotations

import base64
import contextvars
import json
import mimetypes
import os
import re
import secrets
import sys
import threading
import time
import traceback
from concurrent.futures import Future, TimeoutError as NotYet
from dataclasses import dataclass, field
from typing import Any

from .. import journal
from .web import Response, Tool

NEW, OLD = "2026-07-28", ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
META = "io.modelcontextprotocol/"
MAX_MESSAGE = 24 * 1024 * 1024
HOLD = 45                      # most agents give up on a call after 60 seconds, so long work is handed over before that
LINK_LIFE, WORK_LIFE = 3600, 3600
# What tools/list shows. An agent reads that list before every conversation, and some apps stop at 40 tools, so the rest are
# found with find_tools and used with use_tool. Every tool also answers to its own name, and ?tools=all lists them all.
DAILY = ("overview", "find_tools", "use_tool", "work_wait", "file_send", "design_tools", "design_tool_details", "design_make", "find_models",
         "find_import", "build_model", "shape_model", "modelling_guide", "set_sliders", "open_model", "sculpt", "load_skill", "print_prepare",
         "print_request", "prints_list", "print_get", "printer_status", "printer_control", "printer_camera", "printer_set_slot", "settings_list",
         "spools_list", "spools_save", "filament_advice", "memory_read", "memory_keep", "memory_keep_setting", "memory_forget")
HERE = os.path.dirname(os.path.abspath(__file__))

GUIDE = """{app} runs the person's Bambu Lab printers, print jobs, filament and 3D models. Start with `overview`.

Making something: search `design_tools` for a common object, `find_models` for one that exists, or `build_model` to \
model it yourself; read `load_skill` "cad-authoring" before your first script, and look at every picture you get back. \
Then `print_prepare` with the model's `file`, check its notes, and `print_request`. \
Which filament suits, and what sticks to what: `filament_advice`. \
What this person likes and learned before: `memory_read`. When they tell you something lasting, or a setting turned out to work for them, keep it with \
`memory_keep` or `memory_keep_setting`; prints made after that use the setting by themselves.
Files: tools take a file's name in the app. Send one in with `file_send`; results carry `links` to fetch from.
There are more tools than the ones listed: `find_tools` finds them, for example for templates, saved settings, pictures, measuring, \
storage places, deleting or preparing a report about a problem with this app, and `use_tool` runs them.
Long work returns `working`: call `work_wait` with it.
Starting a print or spending Meshy credits needs the person's yes on the app's own page, unless they switched that on \
for you in Settings. When a tool says it waits for them, tell them what to press, then carry on. Only they can type \
access codes and API keys.
Sizes are millimeters, Z up. Tell the person about warnings in plain words, and never claim something printed or \
changed unless the result says the printer confirmed it."""


class Rejected(Exception):
    """A message that breaks the protocol."""

    def __init__(self, code: int, message: str, status: int = 400, data=None):
        super().__init__(message)
        self.code, self.status, self.data = code, status, data


# ---- what tools get and give back

@dataclass
class Call:
    """One tool call, as the tool sees it."""
    app: Any
    who: str                       # the agent's name, for the person to recognize
    key: dict = field(default_factory=dict)      # its entry in auth.py, or empty over stdio
    base: str = ""                 # the app's own address, for links
    local: bool = False            # an agent on this computer, over stdio
    every: bool = False            # it asked for the whole list of tools at once

    def may(self, what: str) -> bool:
        """Has a person let this agent do this without asking each time? Looked up afresh, so switching it off works at once."""
        from . import auth, people
        return (what in self.app.may or what not in people.RIGHTS) and any(a["id"] == self.key["id"] and a[what] for a in auth.agents(self.app.home)) if self.key else False

    def did(self, what: str) -> None:
        """Leave a note the person sees beside this agent in Settings."""
        from . import auth
        if self.key:
            auth.saw(self.key["id"], did=what)

    def file(self, ref: str) -> str:
        """A path for a file the agent names: one in the app, or on this computer if that is where the agent runs."""
        ref = str(ref or "")
        if self.local:
            p = os.path.abspath(os.path.expanduser(ref))
            if os.path.isfile(p):
                return p
        elif os.path.basename(ref) != ref:
            raise ValueError("give the name of a file in the app, not a path. Send the file with file_send first")
        try:
            return self.app.upload_path(ref)
        except FileNotFoundError:
            raise FileNotFoundError(f"there is no file called {ref!r} in the app. Send it with file_send first") from None

    def link(self, path: str, name: str | None = None) -> str:
        """Where the agent can get a file from."""
        path = os.path.abspath(path)
        return path if self.local else f"{self.base}/mcp/files/{self.app.agents.files.offer(path, name or os.path.basename(path))}"

    def page(self, path: str = "/") -> str:
        """A screen of the app, to send the person to."""
        return f"{self.base}{path}" if self.base else f"the app, at {path}"


def picture(path: str) -> dict:
    with open(path, "rb") as f:
        return {"type": "image", "data": base64.b64encode(f.read()).decode(),
                "mimeType": mimetypes.guess_type(path)[0] or "image/png"}


def words(data) -> dict:
    return {"type": "text", "text": data if isinstance(data, str) else json.dumps(data, ensure_ascii=False, separators=(",", ":"))}


class Files:
    """Addresses that each open one file, or take one, for a while."""

    def __init__(self):
        self._lock = threading.Lock()
        self._open: dict[str, dict] = {}

    def _new(self, **what) -> str:
        t = secrets.token_urlsafe(24)
        with self._lock:
            self._open = {k: v for k, v in self._open.items() if v["until"] > time.time()}
            self._open[t] = {**what, "until": time.time() + LINK_LIFE}
        return t

    def offer(self, path: str, name: str) -> str:
        return self._new(path=path, name=name)

    def expect(self, name: str, take) -> str:
        """take(name, body) -> what to answer."""
        return self._new(name=name, take=take)

    def _get(self, ticket: str, key: str) -> dict:
        with self._lock:
            w = self._open.get(ticket)
        if not w or key not in w or w["until"] < time.time():
            raise FileNotFoundError("this address has expired; ask the tool for a new one")
        return w

    def check(self, ticket: str) -> bool:
        with self._lock:
            return "take" in self._open.get(ticket, {})

    def fetch(self, ticket: str) -> Response:
        w = self._get(ticket, "path")
        with open(w["path"], "rb") as f:
            body = f.read()
        safe = "".join(c if c.isascii() and (c.isalnum() or c in "._- ") else "_" for c in w["name"])
        return Response(body, mimetypes.guess_type(w["name"])[0] or "application/octet-stream",
                        headers={"Content-Disposition": f'attachment; filename="{safe}"'})

    def receive(self, ticket: str, body: bytes) -> dict:
        w = self._get(ticket, "take")
        out = w["take"](w["name"], body)
        with self._lock:
            self._open.pop(ticket, None)                    # used once; a refused file may be sent again
        return out


# ---- the server

class Agents:
    def __init__(self, app):
        self.app, self.files = app, Files()
        self.tools: dict[str, Tool] = {}
        for t in [Tool("find_tools", "Find tools that aren't in your list: managing prints, templates, saved settings, spools and files, measuring and "
                       "comparing models, pictures, Meshy's extras, printing rules. Without words it names every tool; with words, or exact names, "
                       "it gives their inputs. Run one with use_tool.", self._find, {"words": {"type": "string"}}, (), "read"),
                  Tool("use_tool", "Run a tool from find_tools.", None, {"name": {"type": "string"}, "inputs": {"type": "object"}}, ("name",), "careful"),
                  Tool("work_wait", "Wait for work that was still going when its tool answered with `working`. "
                       "Returns that tool's result, or `working` again.", self._wait,
                       {"id": {"type": "string"}}, ("id",), "read"),
                  *(t for f in app.features for t in f.tools)]:
            if t.name in self.tools:
                raise ValueError(f"two tools are called {t.name}")
            self.tools[t.name] = t
        self._work: dict[str, tuple] = {}
        self._lock = threading.Lock()

    def listing(self, every: bool = True) -> list[dict]:
        return [self._shown(t) for t in (self.tools.values() if every else (self.tools[n] for n in DAILY if n in self.tools))]

    @staticmethod
    def _shown(t: Tool) -> dict:
        return {"name": t.name, "description": t.description,
                 "inputSchema": {"type": "object", "properties": t.inputs, "additionalProperties": False,
                                 **({"required": list(t.required)} if t.required else {})},
                 "annotations": {"readOnlyHint": t.kind == "read", "destructiveHint": t.kind == "careful"}}

    def _find(self, call: Call, words: str = "") -> dict:
        asked = [w for w in re.findall(r"[a-z0-9_]+", words.lower()) if len(w) > 1]
        rest = [t for t in self.tools.values() if t.name not in ("find_tools", "use_tool")]
        if not asked:
            return {"tools": {t.name: re.split(r"(?<=[.:?]) ", t.description)[0] for t in rest}}
        named = [t for t in rest if t.name in asked]

        def score(t):
            name, about = t.name.lower(), f"{t.description} {' '.join(t.inputs)}".lower()
            return sum(3 * (w.rstrip("s") in name) + (w.rstrip("s") in about) for w in asked)
        best = named or [t for t in sorted(rest, key=score, reverse=True) if score(t)][:6]
        if not best:
            return {"tools": [], "next": "Nothing matches. Call this without words to see every tool."}
        return {"tools": [{"name": t.name, "description": t.description, "inputs": t.inputs, "required": list(t.required),
                           **({"careful": "can't be undone"} if t.kind == "careful" else {})} for t in best]}

    # ---- running a tool

    def call(self, name: str, inputs: dict, call: Call) -> list[dict]:
        """MCP content blocks. Work that takes long carries on by itself, and work_wait picks up its result."""
        if name == "use_tool" and isinstance(inputs.get("name"), str) and inputs["name"] != "use_tool" and not set(inputs) - {"name", "inputs"}:
            name, inputs = inputs["name"], inputs.get("inputs") or {}
            if not isinstance(inputs, dict):
                raise ValueError("inputs must be an object")
            if name not in self.tools:
                raise ValueError(f"no tool called {name}; find_tools without words names them all")
        t = self.tools.get(name)
        if not t:
            raise Rejected(-32602, f"no tool called {name}")
        check(t, inputs)
        if t.needs:
            call.app.need(t.needs)
        if name == "use_tool":
            raise ValueError("use_tool can't run itself")
        if name == "work_wait":
            return t.run(call, **inputs)
        done: Future = Future()

        def go():
            try:
                r = t.run(call, **inputs)
                done.set_result(r if isinstance(r, list) and r and all(isinstance(b, dict) and "type" in b for b in r) else [words(r)])
            except BaseException as e:
                done.set_exception(e)
        threading.Thread(target=contextvars.copy_context().run, args=(go,), daemon=True).start()
        try:
            return done.result(HOLD)
        except NotYet:
            if done.done():
                raise                                         # the tool's own timeout, not ours
        wid = secrets.token_hex(6)
        with self._lock:
            now = time.time()
            self._work = {k: v for k, v in self._work.items() if v[2] > now}
            self._work[wid] = (done, call.key.get("id"), now + WORK_LIFE)
        return [self._still(wid)]

    @staticmethod
    def _still(wid: str) -> dict:
        return words({"working": wid, "next": "This is still going. Call work_wait with this id."})

    def unfinished(self) -> bool:
        with self._lock:
            return any(not w[0].done() for w in self._work.values())

    def _wait(self, call: Call, id: str) -> list[dict]:
        with self._lock:
            w = self._work.get(id)
        if not w or w[1] != call.key.get("id"):
            raise ValueError("there is no such work, or it finished over an hour ago")
        try:
            return w[0].result(HOLD)
        except NotYet:
            if w[0].done():
                raise
            return [self._still(id)]

    # ---- one message in, one out

    def answer(self, msg, call: Call) -> dict | None:
        """The reply to one JSON-RPC message, or None when there is none to send. Raises Rejected."""
        if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0" or not isinstance(msg.get("method"), str):
            raise Rejected(-32600, "send one JSON-RPC 2.0 message")
        if "id" not in msg:
            return None
        params = msg.get("params") or {}
        if not isinstance(params, dict):
            raise Rejected(-32602, "params must be an object")
        meta = params.get("_meta") if isinstance(params.get("_meta"), dict) else {}
        version = meta.get(META + "protocolVersion")
        modern = version is not None
        if modern:
            if version != NEW:
                raise Rejected(-32022, "that protocol version is not spoken here", data={"supported": [NEW, *OLD], "requested": version})
            if not isinstance(meta.get(META + "clientCapabilities"), dict):
                raise Rejected(-32602, "clientCapabilities is missing from _meta")
        result = self._result(msg["method"], params, call, modern)
        if modern:
            result = {"resultType": "complete", **result, "_meta": {META + "serverInfo": me(call.base)}}
            if msg["method"] != "tools/call":
                result.update(ttlMs=60_000, cacheScope="private")
        return {"jsonrpc": "2.0", "id": msg["id"], "result": result}

    def _result(self, method: str, params: dict, call: Call, modern: bool) -> dict:
        about = {"capabilities": {"tools": {}, "resources": {}}, "instructions": GUIDE.format(app=brand())}
        if method == "server/discover":
            return {"supportedVersions": [NEW, *OLD], **about}
        if method == "initialize" and not modern:
            asked = params.get("protocolVersion")
            return {"protocolVersion": asked if asked in OLD else OLD[0], "serverInfo": me(call.base), **about}
        if method == "ping" and not modern:
            return {}
        if method == "tools/list":
            return {"tools": self.listing(call.every)}
        if method == "tools/call":
            inputs = params.get("arguments") or {}
            if not isinstance(inputs, dict):
                raise Rejected(-32602, "arguments must be an object")
            try:
                return {"content": self.call(params.get("name"), inputs, call), "isError": False}
            except Rejected:
                raise
            except Exception as e:                            # the agent reads this and can try again
                return {"content": [words(explain(e))], "isError": True}
        if method == "resources/list":
            from .features.knowledge import resources
            return {"resources": resources()}
        if method == "resources/templates/list":
            return {"resourceTemplates": []}
        if method == "resources/read":
            from .features.knowledge import read_resource
            try:
                body = read_resource(str(params.get("uri")))
            except FileNotFoundError as e:
                raise Rejected(-32602, str(e), 200) from None
            return {"contents": [{"uri": params["uri"], "mimeType": "text/markdown", "text": body}]}
        raise Rejected(-32601, f"method not found: {method}", 404)

    # ---- the two ways in

    def http(self, app, body: bytes, headers, key: dict, every: bool = False) -> tuple[int, dict | None]:
        """One POST: (status, reply). `app` is the desk of the agent's owner, `key` its entry. The caller has checked both."""
        from . import auth
        rid, old = None, headers.get("MCP-Protocol-Version") in (None, "", *OLD)
        try:
            try:
                msg = json.loads(body)
            except ValueError:
                raise Rejected(-32700, "that is not JSON") from None
            rid = msg.get("id") if isinstance(msg, dict) else None
            if not old and rid is not None:
                p = msg.get("params") if isinstance(msg.get("params"), dict) else {}
                inside = (p.get("_meta") or {}).get(META + "protocolVersion")
                if inside is None:
                    raise Rejected(-32602, "protocolVersion is missing from _meta")
                named = p.get("name") if msg.get("method") == "tools/call" else p.get("uri") if msg.get("method") == "resources/read" else None
                for head, want in (("MCP-Protocol-Version", inside), ("Mcp-Method", msg.get("method")), ("Mcp-Name", named)):
                    if want is not None and _plain(headers.get(head)) != want:
                        raise Rejected(-32020, f"the {head} header doesn't match the message")
            reply = self.answer(msg, Call(app, key["name"], key, headers.get("X-App-Url") or "", every=every))
            name, version = client(msg)
            auth.saw(key["id"], name, version=version, tool=self._used(msg), ok=not (reply or {}).get("result", {}).get("isError"))
            return (202, None) if reply is None else (200, reply)
        except Rejected as e:
            return (200 if old and rid is not None else e.status), refusal(rid, e)

    def _used(self, msg: dict) -> str | None:
        """The tool this message asked for, if there is one by that name."""
        if msg.get("method") != "tools/call":
            return None
        p = msg.get("params") or {}
        inner = p.get("arguments") if isinstance(p.get("arguments"), dict) else {}
        name = inner.get("name") if p.get("name") == "use_tool" else p.get("name")
        return name if isinstance(name, str) and name in self.tools else None

    def stdio(self, lines=None, out=None, every: bool = False) -> int:
        """Messages one per line, answered as they finish. Nothing else may be written to `out`."""
        lines, out = lines or sys.stdin, out or sys.stdout
        lock, running = threading.Lock(), []

        def one(line):
            rid = None
            try:
                try:
                    msg = json.loads(line)
                except ValueError:
                    raise Rejected(-32700, "that is not JSON") from None
                rid = msg.get("id") if isinstance(msg, dict) else None
                reply = self.answer(msg, Call(self.app, "this computer", local=True, every=every))
            except Rejected as e:
                reply = refusal(rid, e)
            except Exception as e:
                traceback.print_exc()
                journal.note("agents.failed", error=e)
                reply = refusal(rid, Rejected(-32603, "something went wrong"))
            if reply is not None:
                with lock:
                    out.write(json.dumps(reply) + "\n")
                    out.flush()
        for line in lines:
            if line.strip():
                running = [t for t in running if t.is_alive()]
                t = threading.Thread(target=one, args=(line,))
                t.start()
                running.append(t)
        for t in running:
            t.join()
        return 0


def client(msg: dict) -> tuple[str | None, str | None]:
    """What the agent's program calls itself, and its version."""
    from . import auth
    p = msg.get("params") if isinstance(msg.get("params"), dict) else {}
    c = p.get("clientInfo") or (p.get("_meta") or {}).get(META + "clientInfo")
    if not isinstance(c, dict):
        return None, None
    return auth.plain(str(c.get("title") or c.get("name") or "").split(" (via ")[0]) or None, auth.plain(c.get("version")) or None


def _plain(v: str | None) -> str | None:
    """Header values that aren't plain text arrive as =?base64?...?=."""
    if v and v.startswith("=?base64?") and v.endswith("?="):
        try:
            return base64.b64decode(v[9:-2]).decode()
        except ValueError:
            return None
    return v


def refusal(rid, e: Rejected) -> dict:
    return {"jsonrpc": "2.0", "id": rid, "error": {"code": e.code, "message": str(e), **({"data": e.data} if e.data else {})}}


def explain(e: Exception) -> str:
    from .server import FRIENDLY
    if isinstance(e, KeyError):
        return f"missing {e}"
    if isinstance(e, FRIENDLY) or type(e).__module__.startswith("studio3d"):
        return (str(e) or type(e).__name__)[-3000:]
    traceback.print_exception(e)
    journal.note("agents.failed", error=e)
    return f"Something went wrong ({type(e).__name__}: {str(e)[-500:]})"


def check(t: Tool, inputs: dict) -> None:
    known, missing = set(t.inputs), [k for k in t.required if k not in inputs]
    if extra := set(inputs) - known:
        raise ValueError(f"{t.name} has no input called {', '.join(sorted(extra))}; it takes {', '.join(sorted(known)) or 'none'}")
    if missing:
        raise ValueError(f"{t.name} needs {', '.join(missing)}")
    try:
        import jsonschema
    except ImportError:                      # the reference guides work before everything is installed
        return
    try:
        jsonschema.validate(inputs, {"type": "object", "properties": t.inputs})
    except jsonschema.ValidationError as e:
        raise ValueError(f"bad input at {'/'.join(map(str, e.path)) or 'top level'}: {e.message}"[:500]) from None


def brand() -> str:
    with open(os.path.join(HERE, "brand.json"), encoding="utf-8") as f:
        return json.load(f)["name"]


def me(base: str = "") -> dict:
    """How the server introduces itself. The same name is in the sign-in's description (web/src/routes/[.]well-known.$.ts)."""
    from .. import __version__
    title = f"{brand()} MCP"
    return {"name": title.lower().replace(" ", "-"), "title": title, "version": __version__,
            **({"websiteUrl": base, "icons": [{"src": f"{base}/icon-192.png", "mimeType": "image/png", "sizes": ["192x192"]}]} if base else {})}
