"""The agents' keys, and what each may do.

People sign in at the web server (web/src/server/auth.ts, Better Auth). It passes their id on to this
engine over a private link. Agents outside the app each have a key that opens /mcp only. None can read a saved
access code or API key. Starting prints and spending Meshy credits need the person's yes each time, unless they
turned on that switch for that agent. Preparing a report has such a switch too. Only a key's hash is stored.
"""
from __future__ import annotations

import atexit
import contextlib
import hashlib
import json
import os
import secrets
import threading
import time
from urllib.parse import urlparse

from .. import keep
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
        keep.write_json(_path(), d, 0o600)


MAIN = "main"                          # the first account, which every key made before there were others belongs to
MAY = ("prints", "credits", "reports")  # start prints, spend Meshy credits, prepare reports: off until a person turns them on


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


def _own_name(d: dict, name: str, home: str, but: str | None = None) -> str:
    """A name none of this person's other agents has: a second "Claude Code" becomes "Claude Code 2"."""
    name, taken = plain(name) or "Agent", {a["name"].lower() for a in _agents(d) if _home(a) == home and a["id"] != but}
    n, free = 1, name
    while free.lower() in taken:
        n += 1
        free = f"{name[:36]} {n}"
    return free


def new_agent(name: str = "", home: str = MAIN) -> dict:
    """The key is returned once and never stored."""
    key = "agent_" + secrets.token_urlsafe(32)
    with _edit() as d:
        a = {"id": secrets.token_hex(6), "name": _own_name(d, name, home), "home": home, "hash": _hash(key), "made": time.time()}
        _agents(d).append(a)
    return {"id": a["id"], "key": key}


def connected(client: str, name: str = "", home: str = MAIN) -> dict:
    """An agent that signed in and was allowed by this person. It has no key; `client` is the web address it goes by.
    One that connects again keeps its switches."""
    with _edit() as d:
        a = next((a for a in _agents(d) if a.get("client") == client and _home(a) == home), None)
        if not a:
            a = {"id": secrets.token_hex(6), "name": _own_name(d, name, home), "home": home, "client": client, "hash": "", "made": time.time()}
            _agents(d).append(a)
    return {"id": a["id"]}


def of(home: str, *, client: str = "", aid: str = "") -> dict | None:
    """This person's agent that signed in, by its web address or its id."""
    a = next((a for a in _agents(_read()) if a.get("client") and _home(a) == home and (a["client"] == client or a["id"] == aid)), None)
    return a and {**a, "home": home}


def rename(aid: str, name: str, home: str = MAIN) -> None:
    if not plain(name):
        raise ValueError("give it a name")
    with _edit() as d:
        a = _one(d, aid, home)
        a["name"] = _own_name(d, name, home, aid)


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
    out = []
    for a in _agents(_read()):
        if _home(a) == home:
            a = {**a, **_with_news(a)}
            days = a.get("days") or {}
            out.append({"id": a["id"], "name": a["name"], "site": urlparse(a.get("client") or "").hostname, "client": a.get("client"),
                        **{k: a.get(k) for k in ("made", "seen", "app", "version", "did", "used", "last")},
                        "today": days.get(_day(), 0), "month": sum(days.values()), **{k: a.get(k) is True for k in MAY}})
    return out


def agent(header: str | None) -> dict | None:
    """Whose key this is, with what they may do right now."""
    if not header or not header.startswith("Bearer "):
        return None
    h = _hash(header[7:].strip())
    a = next((a for a in _agents(_read()) if a["hash"] and secrets.compare_digest(a["hash"], h)), None)
    return a and {**a, "home": _home(a)}


# What agents did since it was last written down. A busy agent calls many times a minute, so the file is written once a minute at most
_news: dict[str, dict] = {}
_wrote: dict[str, float] = {}
WRITE, COUNTED = 60, 30                # seconds between writes; days of calls that are counted


def _day(back: int = 0) -> str:
    return time.strftime("%Y-%m-%d", time.localtime(time.time() - back * 86400))


def _with_news(a: dict) -> dict:
    """What changes in an agent's entry with what isn't written yet."""
    n = dict(_news.get(a["id"]) or {})
    calls = n.pop("calls", {})
    oldest = _day(COUNTED - 1)
    days = {k: v for k, v in (a.get("days") or {}).items() if k >= oldest}
    for k, v in calls.items():
        days[k] = days.get(k, 0) + v
    return {**n, "days": days} if n else {"days": days}


def _write(aid: str) -> None:
    with _edit() as d:
        with contextlib.suppress(ValueError):
            a = _one(d, aid)
            a.update(_with_news(a))
        _news.pop(aid, None)
        _wrote[aid] = time.time()


@atexit.register
def _write_all() -> None:
    for aid in list(_news):
        with contextlib.suppress(OSError):
            _write(aid)


def saw(aid: str, app: str | None = None, did: str | None = None, *, version: str | None = None, tool: str | None = None, ok: bool = True) -> None:
    """An agent called. `app` and `version` are what its program calls itself, `tool` the tool it used and `ok` whether that worked,
    `did` the last thing it did on the person's behalf. An agent's program also calls without using anything, just to see what there is."""
    now = time.time()
    with _lock:
        n = _news.setdefault(aid, {})
        n["seen"] = now
        n.update({k: v for k, v in (("app", app), ("version", version)) if v})
        if did:
            n["did"] = {"what": did, "at": now}
        if tool:
            n["used"], n["last"] = now, {"tool": tool, "ok": ok}
            calls = n.setdefault("calls", {})
            calls[_day()] = calls.get(_day(), 0) + 1
        if did or now - _wrote.get(aid, 0) >= WRITE:
            _write(aid)


def plain(name) -> str:
    return "".join(c for c in str(name or "") if c.isprintable()).strip()[:40]
