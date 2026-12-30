"""The agents' key, and who a request comes from.

People sign in at the web server (web/src/server/auth.ts, Better Auth). It passes their id on to this
engine over a private link. Agents outside the app use a key that opens /mcp only, so an agent cannot
approve a print, spend money or read a saved access code. Only the key's hash is stored.
"""
from __future__ import annotations

import contextlib
import hashlib
import json
import os
import secrets
import threading
import time

from ..profiles import config_dir

_lock = threading.RLock()


def _hash(s: str) -> str:
    return hashlib.sha256(s.encode()).hexdigest()


def _path() -> str:
    return os.path.join(config_dir(), "app-auth.json")


def _read() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {"agent": None}


@contextlib.contextmanager
def _edit():
    with _lock, open(_path() + ".lock", "w") as lk:
        with contextlib.suppress(ImportError):
            import fcntl
            fcntl.flock(lk, fcntl.LOCK_EX)
        d = _read()
        yield d
        tmp = _path() + ".tmp"
        with os.fdopen(os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w", encoding="utf-8") as f:
            json.dump(d, f)
        os.replace(tmp, _path())


def new_agent_key() -> str:
    key = "agent_" + secrets.token_urlsafe(32)
    with _edit() as d:
        d["agent"] = {"hash": _hash(key), "made": time.time()}
    return key


def remove_agent_key() -> None:
    with _edit() as d:
        d["agent"] = None


def agent_on() -> bool:
    return bool(_read().get("agent"))


def agent_seen() -> dict:
    """When an agent last used the key, and what it calls itself."""
    a = _read().get("agent") or {}
    return {"at": a.get("seen"), "name": a.get("name")}


def saw_agent(name: str | None = None) -> None:
    a = _read().get("agent") or {}
    if time.time() - (a.get("seen") or 0) < 60 and name in (None, a.get("name")):
        return
    with _edit() as d:
        if d.get("agent"):
            d["agent"]["seen"] = time.time()
            if name:
                d["agent"]["name"] = name


def agent(header: str | None) -> bool:
    a = _read().get("agent")
    return bool(a and header and header.startswith("Bearer ")
                and secrets.compare_digest(a["hash"], _hash(header[7:].strip())))
