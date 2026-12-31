"""One lasting list of what went wrong and what happened, for people and agents who look into a problem. docs/APP.md, "The activity log".

An entry is a code from CODES and the few fields that code may carry, each a number, one of a few fixed words, or a short pattern. There is no
place for free text, so a key, a name, an address or an error's own message can't end up here, whatever a caller passes.

note() only checks and queues. One thread writes. Only the running app starts it (begin), never the command line or an agent's own process."""
from __future__ import annotations

import contextlib
import contextvars
import hashlib
import json
import os
import queue
import re
import secrets
import sqlite3
import threading
import time
from pathlib import Path
from typing import Callable, NamedTuple

from . import keep
from .profiles import config_dir

FILE, BROKEN, NAMES = "log.db", "log.broken", "log-printers.json"      # the last keeps {printer's name: number}; the log itself has only the number
DAYS, MOST = 30, 20 * 1024 * 1024
SAME = 24 * 3600                    # the same thing again within this time is one entry with a count
GATHER = 1.0                        # seconds of entries written at once, and so the most a sudden end can lose
AGAIN = 60                          # seconds before a log that can't be written is tried again
KINDS = ("error", "alert", "info")

VERSION, REVISION = re.compile(r"\d{4}\.\d{1,2}\.\d{1,6}"), re.compile(r"[0-9a-f]{7}")
_HOME = re.compile(r"main|[A-Za-z0-9]{8,64}")

# ---- what a field may be. Each gives back what is kept, or None for "leave it out"

Kept = Callable[[object], "int | str | bool | None"]


def _as(what: dict, keep: Kept) -> Kept:
    keep.what = what                    # the same as data, for the Rust version: scripts/print_tables.py writes app/log.json from it
    return keep


def _upto(most: int, least: int = 0) -> Kept:
    return _as({"least": least, "most": most}, lambda v: round(v) if type(v) in (int, float) and least <= v <= most else None)


def _one(*words: str) -> Kept:
    return _as({"one": words}, lambda v: v if isinstance(v, str) and v in words else None)


def _like(p: str) -> Kept:
    return _as({"like": p}, lambda v: v if isinstance(v, str) and re.fullmatch(p, v) else None)


_JS = _one("Error", "TypeError", "RangeError", "SyntaxError", "ReferenceError", "AbortError", "TimeoutError", "ZodError", "EngineAway", "APIError")


def _yes(v) -> bool | None:
    return v if type(v) is bool else None


def _error(v) -> str | None:
    """The kind of error, never its message. The web server can only name one, so its names are fixed."""
    if not isinstance(v, BaseException):
        return _JS(v)
    name = type(v).__name__
    return name if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,59}", name) else None


_yes.what, _error.what = {"yes": True}, {"error": True}
SECONDS, EXIT, NUMBER = _upto(999_999), _upto(255, -64), _upto(999_999)
PROBLEM = _like(r"[0-9A-F]{4}(_[0-9A-F]{4}){3}|[0-9A-F]{4}-[0-9A-F]{4}")
FEATURES = tuple(sorted(n[:-3] for n in os.listdir(os.path.join(os.path.dirname(__file__), "app", "features")) if n.endswith(".py")))


class Code(NamedTuple):
    kind: str
    says: str
    fields: dict[str, Kept] = {}
    whose: str = "app"              # "app": admins see it. "person": whoever the work is for. "printer": everyone who may use the printers
    each: bool = False              # every one is news, so it is never counted with the one before


# The part is what comes before the dot. A code keeps its meaning for good: people send these to each other.
CODES: dict[str, Code] = {
    "server.started": Code("info", "The app started.", each=True),
    "server.stopped": Code("info", "The app was stopped.", each=True),
    "server.cut_off": Code("alert", "The app had ended without being stopped: a crash, no power, or its data was put back from a copy."),
    "server.feature": Code("error", "A part of the app did not load.", {"feature": _one(*FEATURES), "error": _error}),
    "server.request": Code("error", "Something went wrong inside the app.", {"feature": _one(*FEATURES, "print-settings"), "error": _error}, "person"),
    "server.web_stopped": Code("alert", "The web server stopped by itself.", {"exit": EXIT}),
    "server.web_silent": Code("alert", "The web server no longer answered and was stopped."),
    "server.web_error": Code("error", "Something went wrong in the web server.", {"error": _error}),
    "engine.stopped": Code("alert", "The Rust engine stopped by itself.", {"exit": EXIT}),
    "engine.fallback": Code("alert", "The Rust engine could not be used, so Python does its work.", {"why": _one("did not start", "did not answer"), "error": _error}),
    "chat.failed": Code("error", "Claude could not answer.", {"why": _one("no credit", "key refused", "busy", "too long", "no connection", "other")}, "person"),
    "chat.step": Code("alert", "A step in a chat did not work.", {"error": _error}, "person"),
    "chat.unkept": Code("error", "A step in a chat could not be written down.", {"error": _error}, "person"),
    "agents.failed": Code("error", "Something went wrong while an agent used the app.", {"error": _error}, "person"),
    "models.again": Code("info", "A model was made ready again after a restart.", whose="person", each=True),
    "models.again_failed": Code("error", "A model could not be made ready again after a restart.", {"error": _error}, "person"),
    "models.blender": Code("error", "Blender could not be set up.", {"exit": EXIT}),
    "slicing.finished": Code("info", "A model was sliced.", {"seconds": SECONDS}, "person", True),
    "slicing.failed": Code("error", "A model could not be sliced.", {"seconds": SECONDS, "exit": EXIT, "error": _error}, "person"),
    "slicing.missing": Code("alert", "There is no Bambu Studio to slice with.", whose="person"),
    "updates.found": Code("info", "A newer version is ready.", {"version": _like(VERSION.pattern)}),
    "updates.finished": Code("info", "The app runs another version than before.", {"before": _like(VERSION.pattern)}, each=True),
    "updates.failed": Code("error", "An update or a restore did not work.", {"error": _error, "step": _one("downloading", "waiting", "installing")}),
    "updates.undone": Code("error", "The new version did not start, so the one before came back."),
    "updates.unread": Code("alert", "Could not ask for the newest version.", {"error": _error}),
    "updates.notes": Code("alert", "Could not read what the newer version changes.", {"error": _error}),
    "knowledge.updated": Code("info", "Newer print knowledge was taken in.", {"version": _like(r"\d{4}(\.\d{1,3}){2,3}")}, each=True),
    "knowledge.refused": Code("error", "Newer print knowledge did not pass its check, so the one before stays.", {"version": _like(r"\d{4}(\.\d{1,3}){2,3}")}),
    "knowledge.unread": Code("alert", "Could not look for newer print knowledge.", {"error": _error}),
    "backups.finished": Code("info", "A backup was made.", {"seconds": SECONDS}, each=True),
    "backups.failed": Code("error", "A backup could not be made.", {"error": _error}),
    "backups.restored": Code("info", "The app went back to a backup.", each=True),
    "printer.connected": Code("info", "The printer is connected.", whose="printer"),
    "printer.lost": Code("alert", "The printer can't be reached.", {"error": _error}, "printer"),
    "printer.problem": Code("alert", "The printer reports a problem.", {"problem": PROBLEM, "level": _one("fatal", "serious", "common", "info", "unknown", "print error")}, "printer"),
    "printer.cleared": Code("info", "A problem on the printer is over.", {"problem": PROBLEM}, "printer"),
    "prints.started": Code("info", "A print started.", whose="printer", each=True),
    "prints.paused": Code("alert", "A print was paused.", whose="printer", each=True),
    "prints.finished": Code("info", "A print finished.", whose="printer", each=True),
    "prints.stopped": Code("alert", "A print stopped early.", whose="printer", each=True),
    "prints.canceled": Code("info", "A print was canceled.", whose="printer", each=True),
    "prints.ended": Code("info", "A print ended. How is not known.", whose="printer", each=True),
    "prints.report": Code("info", "What the printer has reported about a print.", {
        "when": _one("start", "end"), **dict.fromkeys(("layer", "layers", "minutes_left", "percent", "humidity", "drying"), _yes),
        "last_layer": NUMBER, "last_minutes_left": NUMBER}, "printer", True),
    "prints.unsent": Code("error", "A print could not be sent to the printer.", {"error": _error}, "printer"),
    "filament.uncounted": Code("alert", "The filament of a print will not be counted.", {"error": _error}, "printer"),
    "filament.unread": Code("error", "The list of spools could not be read.", {"error": _error}, "printer"),
    "filament.unfollowed": Code("error", "Following what a printer uses went wrong.", {"error": _error}, "printer"),
    "notifications.missed": Code("error", "A notification about a print may be missing.", {"error": _error}, "printer"),
    "notifications.unnoted": Code("error", "A notification may be missing.", {"error": _error}),
    "notifications.refused": Code("alert", "A notification service refused a notification.", {"service": _one("Apple", "Google", "Mozilla", "Microsoft"), "status": _upto(599, 100)}),
    "notifications.unsent": Code("alert", "A notification could not be sent.", {"service": _one("Apple", "Google", "Mozilla", "Microsoft"), "error": _error}),
    "log.skipped": Code("alert", "Some entries are missing, because the log was too busy or could not be written.", {"number": NUMBER}),
}
PARTS = tuple(dict.fromkeys(c.split(".")[0] for c in CODES))

# whose work this thread does: a person's folder name. app/people.py sets it for each call
home: contextvars.ContextVar[str | None] = contextvars.ContextVar("home", default=None)


class Entry(NamedTuple):
    at: float
    code: str
    home: str | None
    printer: str | None             # its name, only until the writer has turned it into a number
    fields: str


_queue: queue.Queue = queue.Queue(2000)
_lost, _losing = 0, threading.Lock()
_writer: threading.Thread | None = None
_gone: set[str] = set()             # people who were removed: nothing is written for them any more
_leaving: set[str] = set()          # those of them whose entries are still to be deleted


def note(code: str, /, printer: str | None = None, **fields) -> None:
    """Write this down soon. Never raises, waits or touches the disk, so it is safe anywhere, also in the middle of a print."""
    try:
        c = CODES[code]
        kept = {k: v for k, given in fields.items() if k in c.fields and (v := c.fields[k](given)) is not None}
        who = home.get() if c.whose == "person" else None
        _queue.put_nowait(Entry(time.time(), code, who if who and _HOME.fullmatch(who) else None, str(printer) if c.whose == "printer" else None,
                                json.dumps(kept, sort_keys=True)))
    except Exception:  # noqa: BLE001  (full, or a mistake in the caller: either way it is only counted)
        _miss(1)


def _miss(n: int) -> None:
    global _lost
    with _losing:
        _lost += n


# ---- writing, in one thread

def begin() -> None:
    global _writer
    if not _writer or not _writer.is_alive():
        _writer = threading.Thread(target=_write, args=(time.time(),), daemon=True, name="log")
        _writer.start()
        with contextlib.suppress(queue.Full):
            _queue.put_nowait(threading.Event())          # so the start is written now, and not with the first thing that happens


def close(wait: float = 3) -> None:
    """Write what is left. Called when the app is stopped."""
    if _writer and _writer.is_alive():
        with contextlib.suppress(queue.Full):
            _queue.put(None, timeout=wait)
            _writer.join(wait)


def flush(wait: float = 5) -> bool:
    """Wait until everything noted before this is written, or was given up on."""
    done = threading.Event()
    if not _writer or not _writer.is_alive():
        return False
    try:
        _queue.put(done, timeout=wait)
    except queue.Full:
        return False
    return done.wait(wait)


def _write(at: float) -> None:
    db, tried, trimmed, going = None, float("-inf"), float("-inf"), True
    me = _here()
    began = False                                 # the start is written once, as soon as the log can be opened
    while going:
        try:
            batch = [_queue.get(timeout=max(0.1, AGAIN) if _leaving else None)]
        except queue.Empty:
            batch = [threading.Event()]           # nothing new, but someone's entries must still go
        end = time.monotonic() + GATHER
        while batch[-1] is not None and not isinstance(batch[-1], threading.Event) and len(batch) < 500 and (left := end - time.monotonic()) > 0:
            with contextlib.suppress(queue.Empty):
                batch.append(_queue.get(timeout=left))
        going = batch[-1] is not None
        waiting = [x for x in batch if isinstance(x, threading.Event)]
        entries = [x for x in batch if isinstance(x, Entry)]
        lost = 0
        try:
            if not db and time.monotonic() - tried >= AGAIN:
                tried = time.monotonic()
                db = _open()
            if db:
                with _losing:
                    lost = _lost
                leaving = set(_leaving)
                with db:
                    if time.monotonic() - trimmed > 3600:
                        _trim(db)
                        trimmed = time.monotonic()
                    if not began:
                        _before(db, me, min([at, *(e.at for e in entries)]) - 0.001)        # features load before this, but the start is the first line
                    for e in entries:
                        if e.home not in _gone:
                            _put(db, e, me)
                    for who in leaving:
                        db.execute("delete from log where home = ?", (who,))
                    if lost:
                        _put(db, Entry(time.time(), "log.skipped", None, None, json.dumps({"number": min(lost, 999_999)})), me)
                    if _size(db) > MOST:
                        _trim(db)
                if leaving:
                    _drop_broken()
                    _leaving.difference_update(leaving)
                began = True
                _miss(-lost)
            else:
                _miss(len(entries))
        except Exception:  # noqa: BLE001  (a full disk, a damaged file, a folder that is gone: the app goes on without a log)
            _miss(len(entries))
            if db:
                with contextlib.suppress(sqlite3.Error):
                    db.close()
                db = None
        for w in waiting:
            w.set()
    if db:
        with contextlib.suppress(sqlite3.Error):
            db.close()


def _open() -> sqlite3.Connection:
    path = os.path.join(config_dir(), FILE)
    try:
        return _connect(path)
    except sqlite3.OperationalError:              # locked, full or not writable: the file itself may be fine
        raise
    except sqlite3.DatabaseError:
        broken = os.path.join(config_dir(), BROKEN)
        os.replace(path, broken)
        os.utime(broken)                          # it is kept as long as an entry, from now on
        for end in ("-wal", "-shm"):
            with contextlib.suppress(FileNotFoundError):
                os.remove(path + end)
        return _connect(path)


def _connect(path: str) -> sqlite3.Connection:
    os.close(os.open(path, os.O_CREAT | os.O_RDWR, 0o600))
    db = sqlite3.connect(path, timeout=10)
    try:
        db.executescript("pragma auto_vacuum = incremental; pragma journal_mode = wal; pragma synchronous = normal; pragma journal_size_limit = 1000000;")
        if db.execute("pragma quick_check").fetchone()[0] != "ok":
            raise sqlite3.DatabaseError("damaged")
        # the id is random: one that counts up would tell people how much there is that they may not see
        db.executescript("""create table if not exists log (id integer primary key, at real not null, last real not null, count integer not null default 1,
          code text not null, version text, revision text, home text, printer integer, model text, fields text not null);
          create index if not exists log_last on log (last); create index if not exists log_code on log (code, last);
          create table if not exists mark (one integer primary key check (one = 1), state text not null, version text, revision text);""")
    except BaseException:
        db.close()
        raise
    return db


def _here() -> tuple[str | None, str | None]:
    """The version that runs: its number, and the start of its commit."""
    try:
        from .app.features.updates import here
        v = dict(here())
    except Exception:  # noqa: BLE001  (a log without a version is better than none)
        v = {}
    number, commit = str(v.get("version") or ""), str(v.get("revision") or "")[:7]
    return number if VERSION.fullmatch(number) else None, commit if REVISION.fullmatch(commit) else None


def _before(db: sqlite3.Connection, me: tuple, now: float) -> None:
    """How the app ended the last time, and if this is another version."""
    was = db.execute("select state, version, revision from mark").fetchone()
    if was and was[0] != "server.stopped":
        _put(db, Entry(now - 0.002, "backups.restored" if was[0] == "copy" else "server.cut_off", None, None, "{}"), me)
    if was and was[2] != me[1]:
        _put(db, Entry(now - 0.001, "updates.finished", None, None, json.dumps({"before": was[1]} if was[1] else {})), me)
    _put(db, Entry(now, "server.started", None, None, "{}"), me)


def copied(db: sqlite3.Connection) -> None:
    """A backup is made while the app runs. This tells a start from that copy that nothing crashed. It must never stop a backup."""
    with contextlib.suppress(sqlite3.Error), db:
        db.execute("update mark set state = 'copy'")


def _put(db: sqlite3.Connection, e: Entry, me: tuple) -> None:
    number, model = _printer(db, e.printer) if e.printer is not None else (None, None)
    version, revision = me
    same = None if CODES[e.code].each else db.execute(
        "select id from log where code = ? and last > ? and fields = ? and home is ? and printer is ? and revision is ? order by last desc limit 1",
        (e.code, e.at - SAME, e.fields, e.home, number, revision)).fetchone()
    if same:
        db.execute("update log set count = count + 1, last = max(last, ?) where id = ?", (e.at, same[0]))
    else:
        db.execute("insert into log (id, at, last, code, version, revision, home, printer, model, fields) values (?,?,?,?,?,?,?,?,?,?)",
                   (secrets.randbits(53), e.at, e.at, e.code, version, revision, e.home, number, model, e.fields))
    if e.code in ("server.started", "server.stopped"):       # apart from the entries: their times can't be trusted when the clock was wrong
        db.execute("insert or replace into mark values (1, ?, ?, ?)", (e.code, version, revision))


def _names() -> dict[str, int]:
    try:
        with open(os.path.join(config_dir(), NAMES), encoding="utf-8") as f:
            return {k: v for k, v in json.load(f).items() if type(v) is int}
    except (OSError, ValueError, AttributeError):
        return {}


def _models() -> dict[str, str | None]:
    """The saved printers, each with its model if it is one we know."""
    from .easy import printer, settings
    try:
        return {n: p.get("model") if p.get("model") in settings.PRINTERS else None for n, p in printer.load_config()["printers"].items()}
    except (OSError, ValueError, KeyError, AttributeError):
        return {}


def _printer(db: sqlite3.Connection, name: str) -> tuple[int, str | None]:
    """Its number here, the same for as long as it is saved, and its model. 0 for one that isn't saved any more."""
    saved, names = _models(), _names()
    if name not in saved:
        return 0, None
    if name not in names:
        names = {k: v for k, v in names.items() if k in saved}
        names[name] = max([db.execute("select coalesce(max(printer), 0) from log").fetchone()[0], *names.values()]) + 1
        keep.write_json(os.path.join(config_dir(), NAMES), names, 0o600)
    return names[name], saved[name]


def _size(db: sqlite3.Connection) -> int:
    pages, free, page = (db.execute(f"pragma {p}").fetchone()[0] for p in ("page_count", "freelist_count", "page_size"))
    return (pages - free) * page


def _trim(db: sqlite3.Connection) -> None:
    now, old = time.time(), time.time() - DAYS * 24 * 3600
    db.execute("update log set at = min(at, ?), last = ? where last > ?", (now, now, now))        # from when the clock was ahead
    db.execute("delete from log where last < ?", (old,))
    with contextlib.suppress(OSError):
        if os.path.getmtime(os.path.join(config_dir(), BROKEN)) < old:
            _drop_broken()
    while _size(db) > MOST and db.execute("delete from log where id in (select id from log order by last limit (select count(*) / 10 + 1 from log))").rowcount:
        pass
    db.execute("pragma incremental_vacuum").fetchall()


def _drop_broken() -> None:
    with contextlib.suppress(OSError):
        os.remove(os.path.join(config_dir(), BROKEN))


def forget(who: str) -> None:
    """An account was removed. The writer deletes its entries, and tries again later when it can't now."""
    _gone.add(who)
    _leaving.add(who)
    flush()


# ---- reading

def _reader() -> sqlite3.Connection | None:
    path = os.path.join(config_dir(), FILE)
    return sqlite3.connect(Path(path).as_uri() + "?mode=rw", uri=True, timeout=10) if os.path.exists(path) else None


# A person's own, the printers' with that right, and the app's own for an admin. An admin also gets other people's errors and alerts, put together
# as if they were all one person's: what happened again within SAME is one entry, whoever it happened to, and its id is made of what it says.
_SEEN = f"""with theirs as (select *, max(last) over (partition by code, fields, revision order by at, id rows between unbounded preceding and 1 preceding) as until
    from log where :admin and home != :home and code in ({','.join(repr(k) for k, c in CODES.items() if c.kind != 'info')})),
  runs as (select *, sum(until is null or at >= until + {SAME}) over (partition by code, fields, revision order by at, id rows unbounded preceding) as run from theirs)
select * from (
  select id, at, last, count, code, version, revision, printer, model, fields, 0 as other from log
    where (printer is null or :prints) and (home = :home or home is null and (printer is not null or :admin))
  union all select mixed(code, fields, revision, min(at)), min(at), max(last), sum(count), code, max(version), revision, null, null, fields, 1 from runs group by code, fields, revision, run)"""


def _mixed(*a) -> int:
    return int.from_bytes(hashlib.sha256(repr(a).encode()).digest()[:6])


def read(who: str, may, kind: str | None = None, part: str | None = None, printer: int | None = None, before: str | None = None, limit: int = 50, named: bool = True) -> dict:
    """The newest entries this person may see. next goes into before for the ones that came earlier. named: with the printers' own names, for the screen."""
    if kind and kind not in KINDS:
        raise ValueError(f"kind is one of {', '.join(KINDS)}")
    if part and part not in PARTS:
        raise ValueError(f"part is one of {', '.join(PARTS)}")
    at = re.fullmatch(r"(\d{1,12}(?:\.\d{1,9})?)-(\d{1,16})", before) if before else None
    if before and not at:
        raise ValueError("before is what next was in the answer before")
    limit = min(100, max(1, limit))
    ask = {"home": who, "prints": "prints" in may, "admin": "admin" in may, "printer": printer, "last": float(at[1]) if at else None, "id": int(at[2]) if at else None, "most": limit + 1}
    codes = [k for k, c in CODES.items() if kind in (None, "", c.kind) and part in (None, "", k.split(".")[0])]
    where = [f"code in ({','.join(repr(c) for c in codes)})", *(["printer = :printer"] if printer is not None else []),
             *(["(last < :last or last = :last and id < :id)"] if at else [])]
    rows = []
    try:
        if codes and (db := _reader()):
            with contextlib.closing(db):
                db.row_factory = sqlite3.Row
                db.create_function("mixed", 4, _mixed)
                rows = db.execute(f"{_SEEN} where {' and '.join(where)} order by last desc, id desc limit :most", ask).fetchall()
    except sqlite3.OperationalError as e:
        if "no such table" not in str(e):         # it is just being made
            raise RuntimeError("the log can't be read right now") from None
    except sqlite3.DatabaseError:
        raise RuntimeError("the log is damaged. A new one begins when the app is started again") from None
    more, rows = len(rows) > limit, rows[:limit]
    names = {v: k for k, v in _names().items()} if ask["prints"] else {}
    models = _models() if names else {}

    def shown(i: int, model: str | None) -> dict:
        return {"id": i, "model": model, **({"name": names.get(i)} if named else {})}
    return {"entries": [_entry(r) | {"printer": None if r["printer"] is None else shown(r["printer"], r["model"])} for r in rows], "next": f"{rows[-1]['last']!r}-{rows[-1]['id']}" if more else None,
            "parts": [p for p in PARTS if any(k.split(".")[0] == p and (c.whose == "person" or ask["admin"] or c.whose == "printer" and ask["prints"]) for k, c in CODES.items())],
            "printers": [shown(i, models.get(n)) for i, n in sorted(names.items())]}


def _entry(r: sqlite3.Row) -> dict:
    c = CODES[r["code"]]
    return {"id": str(r["id"]), "at": r["at"], "last": r["last"], "count": r["count"], "kind": c.kind, "part": r["code"].split(".")[0], "code": r["code"], "says": c.says,
            "fields": json.loads(r["fields"]), "version": r["version"] or r["revision"], "whose": "someone else" if r["other"] else None}
