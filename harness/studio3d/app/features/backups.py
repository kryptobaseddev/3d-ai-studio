"""A backup of everything each night, and going back to one. docs/UPDATES.md, "Backups".

The updater beside the app makes the copy and puts it back (rust/updater), because the app can't reach the place where backups are kept. The app
goes on meanwhile. A database that is being written to can't be copied as a file, so `still` puts a whole copy of each beside them first."""
from __future__ import annotations

import contextlib
import json
import os
import shutil
import sqlite3
import sys
import threading
import time
from datetime import datetime, timedelta

from ... import journal, keep, notices, rust
from ...profiles import config_dir
from ...spools.store import db_path
from ..web import Feature, Request, Tool
from .updates import _it as updating, _sentence, helper

USUAL = {"on": True, "hour": 3, "keep": 7}
KEEPS = (3, 7, 14, 30)
AGAIN = 3600                                # after a failed one
STILL = ".copy"                             # the updater knows this name
KINDS = {"copy": "made", "before": "update", "undo": "restore"}
_lock = threading.Lock()


def root() -> str:
    """What the updater copies: the whole volume."""
    return os.environ.get("STUDIO3D_DATA") or "/data"


def _path() -> str:
    return os.path.join(config_dir(), "backups.json")


def wanted() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            return USUAL | {k: v for k, v in json.load(f).items() if k in USUAL}
    except (OSError, ValueError, AttributeError):
        return dict(USUAL)


def due(now: datetime, w: dict, last: float) -> bool:
    """Has the hour passed since the last one? A night when the app was off is made up for."""
    at = now.replace(hour=w["hour"], minute=0, second=0, microsecond=0)
    if at > now:
        at -= timedelta(days=1)
    return w["on"] and last < at.timestamp()


# ---- databases

def _databases(top: str):
    for d, dirs, files in os.walk(top):
        if d == top:
            dirs[:] = [x for x in dirs if x != STILL]
        for n in files:
            p = os.path.join(d, n)
            if n.endswith(".db") and not os.path.islink(p):
                with contextlib.suppress(OSError), open(p, "rb") as f:
                    if f.read(16) == b"SQLite format 3\0":
                        yield p


def _of_rust(p: str) -> bool:
    """Does Rust write to this one in our own program? Two copies of SQLite in one program don't see each other's locks."""
    return rust.on() and (os.path.basename(p) == "library.db" or os.path.realpath(p) == os.path.realpath(db_path()))


def still(top: str) -> None:
    """A whole copy of every database, under its own name in STILL. Whoever writes to one meanwhile isn't kept waiting."""
    to = os.path.join(top, STILL)
    shutil.rmtree(to, ignore_errors=True)
    os.mkdir(to, 0o700)
    for p in _databases(top):
        new = os.path.join(to, os.path.relpath(p, top))
        os.makedirs(os.path.dirname(new), exist_ok=True)
        if _of_rust(p):
            rust.ask("store.copy", {"from": p, "to": new})
            continue
        with contextlib.closing(sqlite3.connect(p, timeout=30)) as a, contextlib.closing(sqlite3.connect(new)) as b:
            a.backup(b)
            if os.path.basename(p) == journal.FILE:
                journal.copied(b)
            b.execute("pragma journal_mode = delete")          # one file, with nothing beside it


# ---- making one

class Backups:
    def __init__(self):
        self.busy, self.why, self.tried = False, None, 0.0

    def make(self, later: bool = False) -> None:
        """Returns when it is made, or has failed; `why` says so. `later`: returns at once."""
        with _lock:
            if self.busy:
                return
            if updating.state != "idle":
                raise RuntimeError("an update or a restore is under way. Try again after it")
            self.busy, self.why, self.tried = True, None, time.time()
        if later:
            threading.Thread(target=self._go, daemon=True).start()
        else:
            self._go()

    def _go(self) -> None:
        try:
            self.why = self._make()
            journal.note("backups.failed") if self.why else journal.note("backups.finished", seconds=time.time() - self.tried)
            notices.app("backup", "failed" if self.why else None)
        except Exception as e:  # noqa: BLE001  (the next night gets its turn)
            journal.note("backups.failed", error=e)
            print(f"the backup failed: {type(e).__name__}: {e}", file=sys.stderr)
            self.why = "The backup didn't work. Is the disk full?"
            notices.app("backup", "failed")
        finally:
            shutil.rmtree(os.path.join(root(), STILL), ignore_errors=True)
            self.busy = False

    def _make(self) -> str | None:
        if not os.path.isdir(root()):
            raise RuntimeError("there is no data folder")
        still(root())
        s = helper(f"copy {wanted()['keep']}")
        if s and s["state"] != "copying":
            raise RuntimeError(f"the updater is busy ({s['state']})")
        lost = 0
        while lost < 30:
            s = helper()
            lost = 0 if s else lost + 1                        # it may be starting again
            if s and s["state"] != "copying":
                done = s.get("copied") or {}
                return None if done.get("ok") else _sentence(done.get("why") or s.get("why") or "it was interrupted")
            time.sleep(1)
        return "The updater stopped before the backup was made."

    def begin(self) -> None:
        if (helper() or {}).get("copies") is None:
            raise RuntimeError("the updater isn't running, so no backup can be made")
        self.make(later=True)

    def every(self) -> None:
        shutil.rmtree(os.path.join(root(), STILL), ignore_errors=True)        # a restart cut one off
        time.sleep(90)                                         # the app's own start comes first
        while True:
            try:
                s = helper()
                if s and s.get("copies") is not None and updating.state == "idle" and time.time() - self.tried > AGAIN \
                        and due(datetime.now(), wanted(), max([c["at"] for c in s["copies"] if c["name"].startswith("copy-")], default=0)):
                    self.make()
            except Exception as e:  # noqa: BLE001
                journal.note("backups.failed", error=e)
                print(f"the nightly backup: {type(e).__name__}: {e}", file=sys.stderr)
            time.sleep(300)

    def show(self) -> dict:
        """`copies` is None where there is no updater that can do this."""
        s = helper() or {}
        copies = s.get("copies")
        done, back = s.get("copied") or {}, s.get("restored") or None
        last = next((c for c in copies or [] if c["name"].startswith("copy-")), None)
        failed = self.why or (_sentence(done["why"]) if done.get("why") and not (last and last["at"] >= done["at"]) else None)
        going = {"state": updating.state, "for": updating.why} if updating.back and updating.state != "idle" else None
        if s.get("state") == "restoring":                      # also when we are the app that came back
            going = {"state": "installing", "for": None}
        return {"copies": copies and [{**c, "kind": KINDS[c["name"].split("-")[0]]} for c in copies] if copies is not None else None,
                "last": last and last["at"], "busy": self.busy, "why": None if self.busy else failed, "restored": back, **wanted(),
                "restoring": going,
                "stayed": updating.why if updating.back and updating.state == "idle" else None}


_backups = Backups()


def _now(req: Request) -> dict:
    _backups.begin()
    return _backups.show()


def _set(req: Request) -> dict:
    b, w = req.json(), wanted()
    if "on" in b:
        w["on"] = b["on"] is True
    if "hour" in b:
        if type(b["hour"]) is not int or not 0 <= b["hour"] <= 23:
            raise ValueError("choose an hour from 0 to 23")
        w["hour"] = b["hour"]
    if "keep" in b:
        if b["keep"] not in KEEPS:
            raise ValueError("choose how many to keep")
        w["keep"] = b["keep"]
    keep.write_json(_path(), w)
    return _backups.show()


def _restore(req: Request) -> dict:
    req.app.need("admin")
    s = helper() or {}
    name = req.json().get("name")
    if name not in [c["name"] for c in s.get("copies") or []]:
        raise ValueError("that backup is gone")
    if _backups.busy or updating.state != "idle":
        raise RuntimeError("a backup or an update is under way. Try again after it")
    updating.begin(req.app.main, back=name)
    return _backups.show()


def _cancel(req: Request) -> dict:
    if updating.back:
        updating.cancel()
    return _backups.show()


def _start(app) -> None:
    if helper() is not None or os.path.isdir(root()):
        threading.Thread(target=_backups.every, daemon=True).start()


def _t_list(call) -> dict:
    s = _backups.show()
    return s | {"to_restore": f"An admin presses Restore at {call.page('/settings/system')}. There is no tool for it."}


def _t_now(call) -> dict:
    _backups.begin()
    return _backups.show()


# Restoring has no private route and no tool, as with installing: it takes away what was made since.
FEATURE = Feature("backups", {
    "GET /api/backups": lambda r: _backups.show(),
    "POST /api/backups": _set,
    "POST /api/backups/now": _now,
    "POST /api/backups/restore": _restore,
    "POST /api/backups/cancel": _cancel,
}, start=_start, tools=[
    Tool("backups", "The backups of this app's data: when each was made, its size, and when the next ones are due. Restoring one is a button only an admin can press.",
         _t_list, kind="read", needs="admin"),
    Tool("backup_now", "Start a backup of all of this app's data. The app goes on meanwhile. Ask `backups` how it went.", _t_now, needs="admin"),
])
