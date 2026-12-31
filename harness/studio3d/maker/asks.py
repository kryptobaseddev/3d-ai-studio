"""Yes/no questions only the person can answer.

Each ask is bound to a digest of exactly what would be done. Claude can raise one but has no
tool that answers one; the page's button does. A yes to something that costs money is used up
by one attempt and expires.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import secrets
import threading
import time

from .. import keep, notices
from ..rust import either

TTL = 30 * 60
_lock = threading.Lock()


class NeedsYes(Exception):
    def __init__(self, ask: dict):
        super().__init__(ask["text"])
        self.ask = ask


def digest(*parts) -> str:
    return hashlib.sha256(json.dumps(parts, sort_keys=True).encode()).hexdigest()


def _dir(root: str) -> str:
    d = os.path.join(root, "_asks")
    os.makedirs(d, exist_ok=True)
    return d


def _path(root: str, aid: str) -> str:
    if not re.fullmatch(r"[0-9a-f]{16}", aid or ""):
        raise ValueError("unknown question")
    return os.path.join(_dir(root), aid + ".json")


def _write(root: str, a: dict) -> None:
    keep.write_json(_path(root, a["id"]), a)


def _all(root: str) -> list[dict]:
    out = []
    for n in os.listdir(_dir(root)):
        if n.endswith(".json"):
            with open(os.path.join(_dir(root), n), encoding="utf-8") as f:
                a = json.load(f)
            if time.time() - a["made"] > TTL:
                os.remove(os.path.join(_dir(root), n))
            else:
                out.append(a)
    return out


@either
def pending(root: str) -> list[dict]:
    with _lock:
        return [{k: a[k] for k in ("id", "chat", "text", "cost", "made")}
                for a in sorted(_all(root), key=lambda a: a["made"]) if a["state"] == "waiting"]


def raise_or_use(root: str, chat: str, text: str, what: str, cost: str | None = None, once: bool = True) -> dict:
    """Return the matching yes (using it up if `once`), or raise NeedsYes with the open question."""
    r = _claim(root, chat, text, what, cost, once)
    if "yes" in r:
        return r["yes"]
    if r["new"]:
        notices.asks({"root": root, "ask": r["ask"]["id"]}, chat=chat, ask=r["ask"]["id"], paid=bool(cost))
    raise NeedsYes(r["ask"])


@either
def _claim(root: str, chat: str, text: str, what: str, cost: str | None, once: bool) -> dict:
    """-> {yes}, or the open question as {ask, new}"""
    with _lock:
        mine = [a for a in _all(root) if a["chat"] == chat and a["what"] == what]
        for a in mine:
            if a["state"] == "yes":
                if once:
                    a["state"] = "used"
                    _write(root, a)
                return {"yes": a}
        if a := next((a for a in mine if a["state"] == "waiting"), None):
            return {"ask": a, "new": False}
        a = {"id": secrets.token_hex(8), "chat": chat, "text": text, "cost": cost, "what": what, "made": time.time(), "state": "waiting"}
        _write(root, a)
        return {"ask": a, "new": True}


@either
def state(root: str, aid: str) -> str:
    try:
        with open(_path(root, aid), encoding="utf-8") as f:
            return json.load(f)["state"]
    except FileNotFoundError:
        return "expired"


@either
def answer(root: str, aid: str, yes: bool, only_waiting: bool = True) -> dict:
    """Called only by the page's button (and to withdraw a question when a chat stops)."""
    with _lock:
        a = next((a for a in _all(root) if a["id"] == aid), None)
        if not a or (only_waiting and a["state"] != "waiting"):
            raise ValueError("that question is no longer open")
        a["state"] = "yes" if yes else "no"
        _write(root, a)
        return a
