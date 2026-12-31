"""Getting a model ready takes minutes. If the app stops in between, it is started again by itself, once.

Each piece of work is a small file in the person's folder, <out>/_work/<id>.json: what was asked, and how it ended. The page makes up
the id, so after a restart it can ask how its own work went, and sending the same work twice does it once."""
from __future__ import annotations

import contextlib
import json
import os
import re
import secrets
import sys
import threading
import time

from .. import journal, keep, notices
from . import people

ID = re.compile(r"[a-z0-9]{8,40}")
KEPT = 24 * 3600                       # how long a finished one can still be asked about
_going: dict[str, threading.Event] = {}
_lock = threading.Lock()
_again = threading.Event()             # what holds the app's lock now is done again after a restart


def _path(out: str, wid: str) -> str:
    if not ID.fullmatch(wid or ""):
        raise ValueError("bad request")
    return os.path.join(out, "_work", wid + ".json")


def read(out: str, wid: str) -> dict | None:
    try:
        with open(_path(out, wid), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return None


def how(out: str, wid: str) -> dict:
    """For the page that asked for it: unknown, working, done with its job, or failed with why."""
    w = read(out, wid)
    if not w:
        return {"state": "unknown"}
    return {"state": w["state"], "job": w.get("job"), "error": w.get("error")}


def do(app, wid: str | None, asked: dict, run) -> dict:
    """run(app, asked) returns a plan. Its answer, or why it failed, is written down before it is given."""
    wid = wid or secrets.token_hex(8)
    path, key = _path(app.out, wid), f"{app.home}/{wid}"
    with _lock:
        old, busy = read(app.out, wid), _going.get(key)
        if not busy and not (old and old["state"] == "done"):
            os.makedirs(os.path.dirname(path), exist_ok=True)
            mine = _going[key] = threading.Event()
            w = {"state": "working", "asked": asked, "at": time.time(), "tries": (old or {}).get("tries", 0) + 1,
                 "user": app.user, "name": app.name, "may": sorted(app.may)}
            keep.write_json(path, w)
        else:
            mine = None
    if not mine:                                         # the same work, asked for again
        if busy:
            busy.wait()
        w = read(app.out, wid) or {}
        if w.get("state") != "done":
            raise ValueError(w.get("error") or "that didn't work. Try again")
        return {"job": w["job"]}
    try:
        plan = run(app, asked)
        w |= {"state": "done", "job": plan["job"]}
        notices.ready(app.home, plan.get("name") or plan["job"], plan["job"])
        return plan
    except Exception as e:
        w |= {"state": "failed", "error": str(e) or type(e).__name__}
        raise
    finally:
        try:
            keep.write_json(path, w)
        finally:
            with _lock:
                _going.pop(key, None)
            mine.set()


@contextlib.contextmanager
def holding(lock):
    """The app's lock, for work that `recover` does again. An update need not wait for it."""
    with lock:
        _again.set()
        try:
            yield
        finally:
            _again.clear()


def cut_off_safely() -> bool:
    return _again.is_set()


def recover(main, run) -> None:
    """Once, when the app starts: carry on with what a restart cut off, one after another."""
    left = []
    for home in [people.MAIN, *_people(main.out)]:
        out = people.folder(main.out, home)
        try:
            names = os.listdir(os.path.join(out, "_work"))
        except FileNotFoundError:
            continue
        for n in names:
            path = os.path.join(out, "_work", n)
            try:
                with open(path, encoding="utf-8") as f:
                    w = json.load(f)
                if w["state"] != "working":
                    if time.time() - w["at"] > KEPT:
                        os.remove(path)
                elif w["tries"] >= 2:                   # it may well be what stopped the app
                    keep.write_json(path, {**w, "state": "failed", "error": "The app stopped twice while getting this ready, so it gave up. Try a smaller or simpler model."})
                else:
                    left.append((w["at"], home, n.removesuffix(".json"), w))
            except (OSError, ValueError, KeyError):
                if time.time() - os.path.getmtime(path) > KEPT:
                    os.remove(path)

    def go():
        for _, home, wid, w in sorted(left, key=lambda x: x[0]):
            try:
                desk = main.desk(home, people.rights(",".join(w.get("may") or [])), w.get("user") or "", w.get("name") or "")
                people.enter(desk)
                do(desk, wid, w["asked"], run)
                journal.note("models.again")
                print(f"made ready again after a restart: {wid}", file=sys.stderr)
            except Exception as e:  # noqa: BLE001  (written down for the page; the next one still gets its turn)
                journal.note("models.again_failed", error=e)
                print(f"making {wid} ready again failed: {type(e).__name__}: {e}", file=sys.stderr)
    if left:
        threading.Thread(target=go, daemon=True).start()


def _people(out: str) -> list[str]:
    try:
        return [e.name for e in os.scandir(os.path.join(out, "_people")) if e.is_dir()]
    except FileNotFoundError:
        return []
