"""Who may use the app.

People: the first visitor chooses a password. It, or a one-time code (the QR code in Settings), signs a
phone or browser in, then a cookie keeps it signed in.
Agents: a separate key that opens the MCP endpoint only. It is never accepted by the API, so an
agent cannot approve a print, spend money or read a saved access code.
Only hashes are stored.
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

COOKIE = "studio_session"
ALPHABET = "23456789ABCDEFGHJKMNPQRSTUVWXYZ"
SESSION_DAYS = 180
_lock = threading.RLock()
_fails: list[float] = []


class TooManyTries(PermissionError):
    pass


def _hash(s: str) -> str:
    return hashlib.sha256(s.encode()).hexdigest()


def _path() -> str:
    return os.path.join(config_dir(), "app-auth.json")


def _read() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {"codes": [], "sessions": [], "agent": None}


@contextlib.contextmanager
def _edit():
    """`pair` runs in a second process, so hold a file lock as well as the thread lock."""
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


def _live(d: dict) -> list[dict]:
    return [c for c in d["codes"] if c["until"] is None or c["until"] > time.time()]


def new_code(minutes: float | None = 10) -> str:
    code = "".join(secrets.choice(ALPHABET) for _ in range(8))
    with _edit() as d:
        d["codes"] = _live(d)[-4:] if minutes else []
        d["codes"].append({"hash": _hash(code), "until": time.time() + minutes * 60 if minutes else None})
    return f"{code[:4]}-{code[4:]}"


def _slow_down() -> float:
    now = time.time()
    _fails[:] = [t for t in _fails if now - t < 600]
    if len(_fails) >= 20:
        raise TooManyTries("Too many wrong tries. Wait ten minutes and try again.")
    return now


def _session(d: dict, name: str) -> str:
    token = secrets.token_urlsafe(32)
    d["sessions"].append({"id": secrets.token_hex(4), "hash": _hash(token), "name": (name or "Browser")[:60], "made": time.time()})
    return token


def _stretch(password: str, salt: str) -> str:
    return hashlib.scrypt(password.encode(), salt=bytes.fromhex(salt), n=2**14, r=8, p=1).hex()


def _set(d: dict, password: str) -> None:
    if len(password or "") < 8:
        raise ValueError("Use at least 8 characters.")
    if len(password) > 200:
        raise ValueError("That password is too long.")
    salt = secrets.token_hex(16)
    d["password"] = {"salt": salt, "hash": _stretch(password, salt)}


def _right(d: dict, password: str) -> bool:
    p = d.get("password")
    return bool(p) and secrets.compare_digest(p["hash"], _stretch((password or "")[:200], p["salt"]))


def has_password() -> bool:
    return bool(_read().get("password"))


def is_new() -> bool:
    """Nobody has a way in yet, so the first person to open the app sets it up."""
    d = _read()
    return not d.get("password") and not d["sessions"]


def set_up(password: str, name: str) -> str:
    with _edit() as d:
        if d.get("password") or d["sessions"]:
            raise PermissionError("This app is already set up. Sign in instead.")
        _set(d, password)
        d["codes"] = []
        return _session(d, name)


def change_password(password: str, current: str | None) -> None:
    with _lock:
        now = _slow_down()
        with _edit() as d:
            if d.get("password") and not _right(d, current or ""):
                _fails.append(now)
                raise PermissionError("The current password is not right.")
            _set(d, password)


def sign_in_password(password: str, name: str) -> str:
    with _lock:
        now = _slow_down()
        with _edit() as d:
            if _right(d, password):
                return _session(d, name)
        _fails.append(now)
    raise PermissionError("That password is not right.")


def reset() -> None:
    """For a forgotten password: signs everyone out, and the next visitor chooses a new one. Saved printers stay."""
    with _edit() as d:
        d.update(codes=[], sessions=[], password=None)


def sign_in(code: str, name: str) -> str:
    """Swap a code for a session. A code works once."""
    with _lock:
        now = _slow_down()
        h = _hash("".join(c for c in (code or "").upper() if c in ALPHABET))
        with _edit() as d:
            hit = next((c for c in _live(d) if secrets.compare_digest(c["hash"], h)), None)
            if hit:
                d["codes"].remove(hit)
                return _session(d, name)
        _fails.append(now)
    raise PermissionError("That code did not work. Check it, or make a new one.")


def person(token: str | None) -> dict | None:
    if not token:
        return None
    h, oldest = _hash(token), time.time() - SESSION_DAYS * 86400
    return next((s for s in _read()["sessions"] if secrets.compare_digest(s["hash"], h) and s["made"] > oldest), None)


def devices() -> list[dict]:
    return [{k: s[k] for k in ("id", "name", "made")} for s in _read()["sessions"]]


def remove_device(sid: str) -> None:
    with _edit() as d:
        d["sessions"] = [s for s in d["sessions"] if s["id"] != sid]


def new_agent_key() -> str:
    key = "agent_" + secrets.token_urlsafe(32)
    with _edit() as d:
        d["agent"] = {"hash": _hash(key), "made": time.time()}
    return key


def remove_agent_key() -> None:
    with _edit() as d:
        d["agent"] = None


def agent_on() -> bool:
    return bool(_read()["agent"])


def agent(header: str | None) -> bool:
    a = _read()["agent"]
    return bool(a and header and header.startswith("Bearer ")
                and secrets.compare_digest(a["hash"], _hash(header[7:].strip())))
