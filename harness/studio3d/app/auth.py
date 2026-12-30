"""The agents' keys, and what each may do.

People sign in at the web server (web/src/server/auth.ts, Better Auth). It passes their id on to this
engine over a private link. Agents outside the app each have a key that opens /mcp only. None can read a saved
access code or API key. Starting prints and spending Meshy credits need the person's yes each time, unless they
turned on that switch for that agent. Only a key's hash is stored.
"""
from __future__ import annotations

import contextlib
import hashlib
import json
import os
import secrets
import threading
import time
from urllib.parse import urlparse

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
        return {"agents": []}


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


MAIN = "main"                          # the first account, which every key made before there were others belongs to
MAY = ("prints", "credits")            # start prints, spend Meshy credits: off until a person turns them on


def _agents(d: dict) -> list[dict]:
    if old := d.pop("agent", None):                                  # there used to be one key for everyone
        d.setdefault("agents", []).append({"id": secrets.token_hex(6), "name": "Agent", "hash": old["hash"], "made": old.get("made")})
    return d.setdefault("agents", [])


def _one(d: dict, aid: str, home: str | None = None) -> dict:
    a = next((a for a in _agents(d) if a["id"] == aid and home in (None, _home(a))), None)
    if not a:
        raise ValueError("that agent was already removed")
    return a


def _home(a: dict) -> str:
    return a.get("home") or MAIN


def new_agent(name: str = "", home: str = MAIN) -> dict:
    """The key is returned once and never stored."""
    key = "agent_" + secrets.token_urlsafe(32)
    a = {"id": secrets.token_hex(6), "name": plain(name) or "Agent", "home": home, "hash": _hash(key), "made": time.time()}
    with _edit() as d:
        _agents(d).append(a)
    return {"id": a["id"], "key": key}


def connected(client: str, name: str = "", home: str = MAIN) -> dict:
    """An agent that signed in and was allowed by this person. It has no key; `client` is the web address it goes by.
    One that connects again keeps its switches."""
    with _edit() as d:
        a = next((a for a in _agents(d) if a.get("client") == client and _home(a) == home), None)
        if not a:
            a = {"id": secrets.token_hex(6), "name": plain(name) or "Agent", "home": home, "client": client, "hash": "", "made": time.time()}
            _agents(d).append(a)
    return {"id": a["id"]}


def of(home: str, *, client: str = "", aid: str = "") -> dict | None:
    """This person's agent that signed in, by its web address or its id."""
    a = next((a for a in _agents(_read()) if a.get("client") and _home(a) == home and (a["client"] == client or a["id"] == aid)), None)
    return a and {**a, "home": home}


def remove_agent(aid: str, home: str = MAIN) -> None:
    with _edit() as d:
        _agents(d).remove(_one(d, aid, home))


def forget(home: str) -> None:
    """Every key of a person who is gone."""
    with _edit() as d:
        d["agents"] = [a for a in _agents(d) if _home(a) != home]


def allow(aid: str, what: str, on: bool, home: str = MAIN) -> None:
    """Called only when a signed-in person flips a switch in Settings. No tool and no private route may reach this."""
    if what not in MAY:
        raise ValueError(f"choose one of {', '.join(MAY)}")
    with _edit() as d:
        _one(d, aid, home)[what] = on is True


def agents(home: str = MAIN) -> list[dict]:
    """One person's agents, for their own page. Never includes a key's hash."""
    return [{"id": a["id"], "name": a["name"], "seen": a.get("seen"), "app": a.get("app"), "did": a.get("did"), "site": urlparse(a.get("client") or "").hostname,
             **{k: a.get(k) is True for k in MAY}} for a in _agents(_read()) if _home(a) == home]


def agent(header: str | None) -> dict | None:
    """Whose key this is, with what they may do right now."""
    if not header or not header.startswith("Bearer "):
        return None
    h = _hash(header[7:].strip())
    a = next((a for a in _agents(_read()) if a["hash"] and secrets.compare_digest(a["hash"], h)), None)
    return a and {**a, "home": _home(a)}


def saw(aid: str, app: str | None = None, did: str | None = None) -> None:
    """When an agent last called, what it calls itself, and the last thing it did on the person's behalf."""
    a = next((a for a in _agents(_read()) if a["id"] == aid), {})
    if not did and time.time() - (a.get("seen") or 0) < 60 and app in (None, a.get("app")):
        return
    with _edit() as d, contextlib.suppress(ValueError):
        _one(d, aid).update(seen=time.time(), **({"app": app} if app else {}), **({"did": {"what": did, "at": time.time()}} if did else {}))


def plain(name) -> str:
    return "".join(c for c in str(name or "") if c.isprintable()).strip()[:40]
