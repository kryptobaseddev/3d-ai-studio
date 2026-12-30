"""Guarded bridge to a printer, through a locally run `bambu-printer-mcp`.

That server is a separate GPL program: we start it as its own process and copy none of
its code. Reading is always allowed. STARTING a print needs all of: allow_start in the
config, a ticket for one exact sliced file, and a person approving that ticket on the
local page. An agent can request a ticket but has no tool that approves one.
"""
from __future__ import annotations

import hashlib
import json
import os
import secrets
import select
import subprocess
import time

from ..profiles import config_dir

PACKAGE = "bambu-printer-mcp@1.1.144"
READ_TOOLS = {"status": "get_printer_status", "filaments": "get_printer_filaments", "camera": "camera_snapshot"}
STOP_TOOLS = {"pause": "pause_print", "cancel": "cancel_print"}
TICKET_TTL = 30 * 60


def _cfg_path() -> str:
    return os.path.join(config_dir(), "bambu.json")


def load_config() -> dict:
    try:
        with open(_cfg_path(), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {"printers": {}}


def save_printer(name: str, model: str, host: str, serial: str, access_code: str, allow_start: bool = False) -> dict:
    if not all(str(v).strip() for v in (name, model, host, serial, access_code)):
        raise ValueError("fill in every printer field")
    cfg = load_config()
    cfg["printers"][name.strip()] = {"model": model.lower().strip(), "host": host.strip(), "serial": serial.strip(),
                                     "access_code": access_code.strip(), "allow_start": bool(allow_start)}
    fd = os.open(_cfg_path(), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(cfg, f, indent=2)
    os.chmod(_cfg_path(), 0o600)
    return {"saved": name}


def list_printers() -> list[dict]:
    """Never includes the access code."""
    return [{"name": n, "model": p["model"], "allow_start": p.get("allow_start", False)}
            for n, p in load_config()["printers"].items()]


def _get(name: str) -> dict:
    ps = load_config()["printers"]
    if name not in ps:
        raise ValueError(f"no printer called {name!r}; saved printers: {sorted(ps) or 'none yet'}")
    return ps[name]


def _command() -> list[str]:
    raw = os.environ.get("STUDIO3D_BAMBU_MCP")
    return json.loads(raw) if raw else ["npx", "-y", PACKAGE]


def _call(p: dict, tool: str, args: dict, timeout: float = 90) -> dict:
    env = {**os.environ, "PRINTER_HOST": p["host"], "BAMBU_SERIAL": p["serial"],
           "BAMBU_TOKEN": p["access_code"], "BAMBU_MODEL": p["model"]}
    try:
        proc = subprocess.Popen(_command(), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, env=env)
    except FileNotFoundError:
        raise RuntimeError("Node.js is needed to talk to the printer; install it from nodejs.org") from None
    end, buf = time.time() + timeout, b""

    def send(msg):
        proc.stdin.write((json.dumps({"jsonrpc": "2.0", **msg}) + "\n").encode())
        proc.stdin.flush()

    def recv(rid):
        nonlocal buf
        while True:
            while b"\n" in buf:
                line, buf = buf.split(b"\n", 1)
                try:
                    m = json.loads(line)
                except ValueError:
                    continue
                if m.get("id") == rid and ("result" in m or "error" in m):
                    if "error" in m:
                        raise RuntimeError(m["error"].get("message", "printer connection failed"))
                    return m["result"]
            left = end - time.time()
            if left <= 0 or not select.select([proc.stdout], [], [], left)[0]:
                raise TimeoutError("the printer did not answer in time")
            chunk = os.read(proc.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError("the printer connection closed early")
            buf += chunk
    try:
        send({"id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "capabilities": {},
              "clientInfo": {"name": "studio3d", "version": "0.5"}}})
        recv(1)
        send({"method": "notifications/initialized"})
        send({"id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}})
        res = recv(2)
    finally:
        proc.terminate()
        try:
            proc.wait(5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    text = "\n".join(c.get("text", "") for c in res.get("content", []) if c.get("type") == "text")
    if res.get("isError"):
        raise RuntimeError(text.replace(p["access_code"], "[access code]")[:800] or "the printer refused that")
    return {"text": text.replace(p["access_code"], "[access code]")}


def read(name: str, what: str, save_path: str | None = None) -> dict:
    if what not in READ_TOOLS:
        raise ValueError(f"can read: {sorted(READ_TOOLS)}")
    return _call(_get(name), READ_TOOLS[what], {"save_path": save_path} if save_path else {})


def stop(name: str, action: str) -> dict:
    if action not in STOP_TOOLS:
        raise ValueError(f"choose one of {sorted(STOP_TOOLS)}")
    return _call(_get(name), STOP_TOOLS[action], {})


def _sha(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def _ticket(job_dir: str) -> dict:
    try:
        with open(os.path.join(job_dir, "ticket.json"), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        raise PermissionError("ask for the print first") from None


def _save_ticket(job_dir: str, t: dict) -> None:
    with open(os.path.join(job_dir, "ticket.json"), "w", encoding="utf-8") as f:
        json.dump(t, f)


def request_start(name: str, job_dir: str) -> dict:
    p = _get(name)
    if not p.get("allow_start"):
        raise PermissionError("starting prints from here is off for this printer; use 'Open in Bambu Studio'")
    sliced = os.path.join(job_dir, "print.gcode.3mf")
    if not os.path.exists(sliced):
        raise FileNotFoundError("this job has not been sliced yet")
    with open(os.path.join(job_dir, "plan.json"), encoding="utf-8") as f:
        plan = json.load(f)
    if plan["printer"].lower() != p["model"]:
        raise PermissionError(f"this job was made for the {plan['printer']}, not {name} ({p['model'].upper()})")
    t = {"id": secrets.token_hex(8), "printer": name, "sha256": _sha(sliced), "made": time.time(), "approved": False}
    _save_ticket(job_dir, t)
    return {"ticket": t["id"], "status": "waiting for a person to approve it on the local page"}


def approve(job_dir: str, ticket_id: str) -> dict:
    """Called only by the local page's button."""
    t = _ticket(job_dir)
    if not secrets.compare_digest(t["id"], ticket_id) or time.time() - t["made"] > TICKET_TTL:
        raise PermissionError("that request is out of date; ask again")
    t["approved"] = True
    _save_ticket(job_dir, t)
    return {"approved": True}


def start(job_dir: str) -> dict:
    t = _ticket(job_dir)
    sliced = os.path.join(job_dir, "print.gcode.3mf")
    if not t["approved"]:
        raise PermissionError("a person has not approved this print yet")
    if time.time() - t["made"] > TICKET_TTL:
        raise PermissionError("the approval has expired; ask again")
    if _sha(sliced) != t["sha256"]:
        raise PermissionError("the print file changed after it was approved; ask again")
    p = _get(t["printer"])
    if not p.get("allow_start"):
        raise PermissionError("starting prints from here is off for this printer")
    os.remove(os.path.join(job_dir, "ticket.json"))   # one approval, one attempt
    return _call(p, "print_3mf", {"three_mf_path": os.path.abspath(sliced), "bambu_model": p["model"],
                                  "auto_match_ams": True}, timeout=300)
