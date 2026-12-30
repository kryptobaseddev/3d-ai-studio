"""Follow prints and subtract what they used.

- Prints started from this app: we know the grams (slicer) and the slot, so it is automatic.
- Prints started elsewhere, from a Bambu-tagged spool: the printer counts down by itself.
- Prints started elsewhere, from any other spool: nobody tells us the grams, so we keep a
  question for the person instead of guessing.
"""
from __future__ import annotations

import copy
import json
import sys
import threading
import time

from . import store
from .. import notices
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
        store.use_slots(row["printer"], f"print {row['id']}", json.loads(row["usage"]), done)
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


def look(name: str, link) -> None:
    raw, now = copy.deepcopy(link.raw), link.summary()
    try:
        notices.look(name, now)
    except Exception as e:                      # telling a phone must not stop the counting
        print(f"notices for {name}: {type(e).__name__}: {e}", file=sys.stderr)
    observe(name, raw, [slot_key(f) for f in now["filaments"] if f.get("active")])
    try:
        store.sync(name, raw)
    except RuntimeError:
        pass                                    # no filament news in the report yet


def _follow(name: str, connect, stop: threading.Event) -> None:
    wait, seen = 60, -1
    while not stop.is_set():
        try:
            link = connect(name)
            wait = 60
            while link.online and not stop.is_set():
                now = link.wait_change(seen)
                if now != seen:
                    seen = now
                    look(name, link)
                    stop.wait(10)               # reports come every second; this is often enough
        except (RuntimeError, OSError):         # switched off or out of reach
            pass
        except ValueError:
            return                              # no longer a saved printer
        except Exception as e:
            print(f"spool tracking for {name}: {type(e).__name__}: {e}", file=sys.stderr)
        stop.wait(wait)
        wait, seen = min(wait * 2, 600), -1


def watch(_app=None, stop: threading.Event | None = None) -> threading.Event:
    """Follow every saved printer, through the connection the rest of the app shares."""
    from ..easy import printer
    stop, threads = stop or threading.Event(), {}

    def run():
        while not stop.is_set():
            for p in printer.list_printers():
                t = threads.get(p["name"])
                if not t or not t.is_alive():
                    threads[p["name"]] = t = threading.Thread(target=_follow, args=(p["name"], printer.link, stop), daemon=True)
                    t.start()
            stop.wait(15)
    threading.Thread(target=run, daemon=True).start()
    return stop
