"""Follow prints and subtract what they used.

- Prints started from this app: we know the grams (slicer) and the slot, so it is automatic.
- Prints started elsewhere, from a Bambu-tagged spool: the printer counts down by itself.
- Prints started elsewhere, from any other spool: nobody tells us the grams, so we keep a
  question for the person instead of guessing.

All of it has a Rust twin, which is what runs: change both (rust/spools/src/track.rs, and rust/follow/src/follow.rs for watching the printers).
"""
from __future__ import annotations

import contextlib
import copy
import json
import os
import sys
import threading
import time
import uuid

from . import store
from .. import journal, keep, notices, rust
from ..bambu.state import STATES
from ..profiles import config_dir
from ..rust import either

BUSY = {"RUNNING", "PAUSE", "PREPARE", "SLICING"}
OVER = {"FINISH", "FAILED", "IDLE"}


@either
def expect(printer: str, title: str, usage: list[dict]) -> None:
    """`usage` is [{slot, grams}], one for each color. The app just started this print. The next print seen on that printer should be it."""
    with store.db() as c:
        c.execute("DELETE FROM prints WHERE printer=? AND state='expected'", (printer,))
        c.execute("INSERT INTO prints(printer, title, state, usage, slots, at) VALUES(?,?,'expected',?,'[]',?)",
                  (printer, title, json.dumps(usage), time.time()))


@either
def observe(printer: str, report: dict, active: list[str]) -> None:
    """Call with each new report. `active` is the slot feeding right now, if any."""
    state = str(report.get("gcode_state") or "")
    title = str(report.get("subtask_name") or report.get("gcode_file") or "A print")[:200]
    try:
        pct = min(100.0, max(0.0, float(report.get("mc_percent") or 0)))
    except (TypeError, ValueError):
        pct = 0.0
    if state in ("PREPARE", "SLICING"):          # until plastic flows, the printer still names the last job's slot,
        active, pct = [], 0.0                    # and its percentage counts heating up
    over = None
    with store.db() as c:
        row = c.execute("SELECT * FROM prints WHERE printer=? AND state='running'", (printer,)).fetchone()
        if row and ((state in BUSY and row["title"] != title) or state in OVER):
            done = 1.0 if state == "FINISH" and row["title"] == title else row["pct"] / 100
            c.execute("UPDATE prints SET state='closing' WHERE id=?", (row["id"],))
            over, row = (row, done), None
        if state in BUSY:
            if not row:
                exp = c.execute("SELECT * FROM prints WHERE printer=? AND state='expected'", (printer,)).fetchone()
                if exp and exp["title"] == title:
                    c.execute("UPDATE prints SET state='running', at=? WHERE id=?", (time.time(), exp["id"]))
                    row = exp
                else:
                    cur = c.execute("INSERT INTO prints(printer, title, state, slots, at) VALUES(?,?,'running','[]',?)",
                                    (printer, title, time.time()))
                    row = c.execute("SELECT * FROM prints WHERE id=?", (cur.lastrowid,)).fetchone()
            seen = sorted(set(json.loads(row["slots"])) | set(active))
            c.execute("UPDATE prints SET pct=?, slots=? WHERE id=?", (pct, json.dumps(seen), row["id"]))
    if over:
        _close(*over)


def _close(row, done: float) -> None:
    if row["usage"]:
        paid = json.loads(row["charged"] or "{}")              # by a spool that was swapped halfway
        rest = [{"slot": k, "grams": max(0.0, g * done - paid.get(k, 0))} for k, g in store._totals(json.loads(row["usage"])).items()]
        store.use_slots(row["printer"], f"print {row['id']}", rest, 1.0, row["title"])
        ask = []
    else:
        with store.db() as c:
            ask = [s for s in json.loads(row["slots"]) if c.execute(
                "SELECT 1 FROM slots JOIN spools ON spools.id=spool_id WHERE printer=? AND slot=? AND sure=1 AND uuid IS NULL",
                (row["printer"], s)).fetchone()]
    with store.db() as c:
        c.execute("UPDATE prints SET state=?, slots=?, pct=?, at=? WHERE id=?",
                  ("ask" if ask else "done", json.dumps(ask), done * 100, time.time(), row["id"]))


@either
def questions() -> list[dict]:
    """Finished prints whose filament use only the person can tell us."""
    with store.db() as c:
        out = []
        for r in c.execute("SELECT * FROM prints WHERE state='ask' ORDER BY id DESC LIMIT 10"):
            spools = [c.execute("SELECT spool_id FROM slots WHERE printer=? AND slot=?", (r["printer"], s)).fetchone()
                      for s in json.loads(r["slots"])]
            out.append({"print": r["id"], "printer": r["printer"], "title": r["title"], "at": r["at"],
                        "done": r["pct"] / 100, "spools": [s["spool_id"] for s in spools if s]})
    return [q for q in out if q["spools"]]


@either
def answer(print_id, grams: dict | None = None) -> dict:
    """grams: {spool number: grams}. Leave it out to skip the question."""
    counted = []
    with store.db() as c:
        r = c.execute("SELECT * FROM prints WHERE id=? AND state='ask'", (int(print_id),)).fetchone()
        if not r:
            raise ValueError("that print has already been answered")
        for ref, g in (grams or {}).items():
            g = store._grams(g, "amount used")
            if g and store._charge(c, store._row(c, ref)["id"], g, f"{r['printer']}/print {r['id']}", r["title"]):
                counted.append({"spool": int(store._row(c, ref)["id"]), "grams": g})
        c.execute("UPDATE prints SET state='done' WHERE id=?", (r["id"],))
    return {"counted": counted}


# ---- watching, while the app runs

def slot_key(f: dict) -> str:
    """The name this package uses for a filament entry from easy.printer."""
    return f"ext:{f['unit']}" if f["unit"] in range(247, 256) else f"{f['unit']}:{f['slot']}"


_was: dict[str, dict] = {}                  # what each printer said the last time, for the activity log
SEEN = "log-seen.json"                      # its problems and state, so that a restart neither repeats nor misses one
_seeing = threading.Lock()


def _seen() -> dict:
    try:
        with open(os.path.join(config_dir(), SEEN), encoding="utf-8") as f:
            return {k: {"problems": dict(v["problems"]), "state": str(v["state"])} for k, v in json.load(f).items()}
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return {}


def _log(name: str, raw: dict, now: dict, new: str | None) -> None:
    """What notices.look doesn't tell: problems that come and go, pauses, and how much a printer says about a print."""
    if now["state"] not in STATES:
        return                                  # it has not said yet
    if name not in _was:
        _was[name] = {"problems": {}, "state": "", "layer": None, "minutes": None, **_seen().get(name, {})}
    was = _was[name]
    if new == "prints.started" and was["state"] in ("PREPARE", "SLICING"):
        new = None                              # the same print got its name only now
    if new == "prints.started" and was["state"] in BUSY:
        journal.note("prints.ended", printer=name)
    if new:
        journal.note(new, printer=name)
    problems = {p["code"]: p["level"] for p in now["problems"] if p["code"] not in notices.CANCELED}
    for code in problems.keys() - was["problems"].keys():
        journal.note("printer.problem", printer=name, problem=code, level=problems[code])
    for code in was["problems"].keys() - problems.keys():
        journal.note("printer.cleared", printer=name, problem=code)
    if now["state"] == "PAUSE" and was["state"] != "PAUSE":
        journal.note("prints.paused", printer=name)
    if new == "prints.started":
        was.update(layer=None, minutes=None)
    if new:
        zones = [z for u in (raw.get("ams") or {}).get("ams") or [] for z in u.get("zone_info") or [u]]
        journal.note("prints.report", printer=name, when="start" if new == "prints.started" else "end", last_layer=was["layer"], last_minutes_left=was["minutes"],
                     **{k: raw.get(v) is not None for k, v in (("layer", "layer_num"), ("layers", "total_layer_num"), ("minutes_left", "mc_remaining_time"), ("percent", "mc_percent"))},
                     **{k: any(z.get(v) is not None for z in zones) for k, v in (("humidity", "humidity_raw"), ("drying", "dry_time"))})
    if now["state"] in BUSY:
        was.update({k: now[v] for k, v in (("layer", "layer"), ("minutes", "minutes_left")) if now.get(v) is not None})
    changed = problems != was["problems"] or now["state"] != was["state"]
    was.update(problems=problems, state=now["state"])
    if changed:
        with contextlib.suppress(OSError), _seeing:
            keep.write_json(os.path.join(config_dir(), SEEN), {**_seen(), name: {"problems": problems, "state": now["state"]}}, 0o600)


def look(name: str, link) -> None:
    raw, now = copy.deepcopy(link.raw), link.summary()
    if rust.on():
        lines, wrong = rust.ask("track._look", {"name": name, "raw": raw, "now": now, "away": notices.AWAY})
        _write_down(lines)
        if wrong:
            raise rust.error(*wrong)
        return
    try:
        _log(name, raw, now, notices.look(name, now))
    except Exception as e:                      # telling a phone must not stop the counting
        journal.note("notifications.missed", printer=name, error=e)
        print(f"notices for {name}: {type(e).__name__}: {e}", file=sys.stderr)
    observe(name, raw, [slot_key(f) for f in now["filaments"] if f.get("active")])
    try:
        store.sync(name, raw)
    except RuntimeError:
        pass                                    # no filament news in the report yet
    _tell(name, lambda: _counted(name, raw, now))


def _write_down(lines: list) -> None:
    """What Rust has to say to the activity log."""
    for code, fields in lines:
        journal.note(code, **{**fields, **({"error": rust.error(fields["error"])} if "error" in fields else {})})


def _tell(name: str, what) -> None:
    """The kinds of notices that need more than the state. what() gives the report, or None when the printer can't be reached."""
    try:
        notices.also(name, what())
    except Exception as e:
        journal.note("notifications.missed", printer=name, error=e)
        print(f"notices for {name}: {type(e).__name__}: {e}", file=sys.stderr)


@either
def _counted(name: str, raw: dict, now: dict) -> dict:
    """With what our own count says is left, for spools the printer can't measure. Only for a slot where we know which spool is in it."""
    held = store.in_slots(name)
    two = len(raw.get("vir_slot") or []) > 1                 # then the report doesn't say which holder it means
    for f in now["filaments"]:
        spool = held.get(slot_key(f)) if f["loaded"] and f.get("remaining_percent") is None and not (two and f["unit"] >= 247) else None
        s = store.get(spool) if spool else None
        if s and not s["bambu_tag"]:
            f.update(left_g=s["left_g"], spool=s["id"])
    return now


def _follow(name: str, connect, stop: threading.Event) -> None:
    wait, seen = 60, -1
    while not stop.is_set():
        try:
            link = connect(name)
            wait = 60
            journal.note("printer.connected", printer=name)
            while link.online and not stop.is_set():
                now = link.wait_change(seen)
                if now != seen:
                    seen = now
                    look(name, link)
                    stop.wait(10)               # reports come every second; this is often enough
            if not stop.is_set():
                journal.note("printer.lost", printer=name)
                _tell(name, lambda: None)
        except (RuntimeError, OSError) as e:    # switched off or out of reach
            journal.note("printer.lost", printer=name, error=e)
            _tell(name, lambda: None)
        except ValueError:
            return                              # no longer a saved printer
        except Exception as e:
            journal.note("filament.unfollowed", printer=name, error=e)
            print(f"spool tracking for {name}: {type(e).__name__}: {e}", file=sys.stderr)
        stop.wait(wait)
        wait, seen = min(wait * 2, 600), -1


def begin() -> None:
    """The app has started: only what is in the files is known."""
    _was.clear()
    notices.begin()


def watch(_app=None, stop: threading.Event | None = None) -> threading.Event:
    """Follow every saved printer, through the connection the rest of the app shares."""
    from ..easy import printer
    stop, threads = stop or threading.Event(), {}
    if rust.on():
        def passing_on():
            """Rust has its own threads for the printers. The activity log is still written here."""
            begin()
            me = {"name": uuid.uuid4().hex, "away": notices.AWAY}
            while not stop.is_set():
                try:
                    _write_down(rust.ask("track._watch", me))
                except Exception as e:  # noqa: BLE001  (must go on for as long as the app runs)
                    print(f"following the printers: {type(e).__name__}: {e}", file=sys.stderr)
                    stop.wait(15)
            rust.ask("track._unwatch", me)
        threading.Thread(target=passing_on, daemon=True).start()
        return stop

    def run():
        begin()
        while not stop.is_set():
            for p in printer.list_printers():
                t = threads.get(p["name"])
                if not t or not t.is_alive():
                    threads[p["name"]] = t = threading.Thread(target=_follow, args=(p["name"], printer.link, stop), daemon=True)
                    t.start()
            stop.wait(15)
    threading.Thread(target=run, daemon=True).start()
    return stop
