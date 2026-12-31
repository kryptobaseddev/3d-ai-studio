"""Notices that a print finished, stopped early, or waits for someone. The web server sends them to phones (web/src/server/notify.server.ts).

`step` decides, and is a pure function of JSON, so it can move to Rust with spools/track.py, whose `look` calls it for every report.
What was known about each printer and what still has to be sent are in one file, so a restart neither loses a notice nor sends one twice."""
from __future__ import annotations

import json
import os
import secrets
import threading
import time

from . import keep
from .bambu.state import BUSY
from .profiles import config_dir

FILE = "notices.json"            # {"printers": {name: known}, "started": {name: who}, "waiting": [notice]}
PAUSED = 120                     # a slot that doesn't feed pauses the print, and the printer often goes on by itself within a minute
SETTLE = 8                       # why a print stopped can come just after the word that it did
KEPT = 12 * 3600                 # an older notice is no news
# "Printing was cancelled" in https://wiki.bambulab.com/en/hms/error-code: someone did that on purpose, and knows
CANCELED = {"0300-400C", "0500-400E"}
_lock = threading.Lock()


def step(was: dict | None, s: dict, now: float) -> tuple[dict | None, dict | None]:
    """What was known about a printer and what it says now -> what is known now, and a notice or None.

    `s` has state, job and problems, as in bambu.state.summary. A printer keeps saying FINISH until its next print, so an end counts only
    after a print was seen, or when its name is not the one we knew. That also holds for one that ended while nobody looked."""
    state, job = s.get("state") or "", s.get("job")
    if state in BUSY:
        if not was or was["over"] or was["job"] != job:
            was = {"job": job, "over": False}
        if state != "PAUSE" or not any(p["level"] == "print error" for p in s.get("problems") or []):      # paused by a person
            return {"job": job, "over": False}, None
        since = was.get("paused", now)
        tell = now - since >= PAUSED and not was.get("told")
        return {"job": job, "over": False, "paused": since, "told": bool(tell or was.get("told"))}, _notice("paused", s) if tell else None
    if state not in ("FINISH", "FAILED", "IDLE"):
        return was, None                                      # it has not said yet
    over = {"job": job, "over": True}
    if state == "IDLE" or not was or (was["over"] and was["job"] == job and "ending" not in was):
        return over, None                                     # nothing new. After IDLE nobody can tell how it ended
    if state == "FINISH":
        return over, _notice("finished", s)
    if any(p["code"] in CANCELED for p in s.get("problems") or []):
        return over, None
    since = was.get("ending", now)
    if now - since < SETTLE:
        return {**over, "ending": since}, None
    return over, _notice("stopped", s)


def news(was: dict | None, known: dict | None, notice: dict | None, s: dict) -> str | None:
    """What a step means for the activity log: also a start and a cancel, which no phone hears about."""
    if not known:
        return None
    if not known["over"]:
        return "prints.started" if not was or was["over"] or was["job"] != known["job"] else None
    if notice:
        return f"prints.{notice['kind']}"
    if s.get("state") == "IDLE":                                # its end came and went while nobody looked
        return "prints.ended" if was and (not was["over"] or "ending" in was) else None
    seen = was and (not was["over"] or was["job"] != known["job"] or "ending" in was)
    return "prints.canceled" if seen and "ending" not in known and s.get("state") == "FAILED" else None


def _notice(kind: str, s: dict) -> dict:
    why = next(iter(s.get("problems") or []), None) if kind != "finished" else None
    return {"kind": kind, "title": (s.get("job") or "A print")[:200], "why": why["help"][:300] if why and not why["help"].startswith("http") else None}


def _path() -> str:
    return os.path.join(config_dir(), FILE)


def _read() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            d = json.load(f)
    except (OSError, ValueError):
        d = {}
    return {k: d.get(k) or none for k, none in (("printers", {}), ("started", {}), ("waiting", []))}


def _write(d: dict) -> None:
    keep.write_json(_path(), d, 0o600)


def started(printer: str, title: str, home: str, job: str) -> None:
    """Someone is starting this print from the app, so its notices are theirs."""
    with _lock:
        d = _read()
        d["started"][printer] = {"title": title[:200], "home": home, "job": job}
        _write(d)


def look(printer: str, s: dict, now: float | None = None) -> str | None:
    """Returns what is new for the activity log. spools/track.py writes it down."""
    now = now or time.time()
    with _lock:
        d = _read()
        was = d["printers"].get(printer)
        known, notice = step(was, s, now)
        if known == was and not notice:
            return None
        d["printers"][printer] = known
        if notice:
            who = d["started"].get(printer) or {}
            mine = who.get("title") == notice["title"]        # else it was started elsewhere, and is anyone's
            d["waiting"].append({"id": secrets.token_hex(8), "at": now, "printer": printer, **notice,
                                 "home": who["home"] if mine else None, "job": who["job"] if mine else None})
        _write(d)
    return news(was, known, notice, s)


def waiting() -> list[dict]:
    """What has not been sent yet, oldest first."""
    with _lock:
        return [n for n in _read()["waiting"] if time.time() - n["at"] < KEPT]


def sent(ids: list[str]) -> None:
    with _lock:
        d = _read()
        d["waiting"] = [n for n in d["waiting"] if n["id"] not in ids and time.time() - n["at"] < KEPT]
        _write(d)
