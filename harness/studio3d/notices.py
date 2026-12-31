"""What people may want to hear about: prints, the printer and its filament, their own work, and the app. The web server decides who gets what
and sends it to phones (web/src/server/notify.server.ts).

`step` decides about the end of a print and `more` about everything else a printer says, both as pure functions of JSON. spools/track.py calls
them for every report. All of this has a Rust twin, which is what runs: change both (rust/printers/src/notices.rs, and rust/follow/src/told.rs for what is kept). What was known about each printer and what still has to be sent are in one file, so a
restart neither loses a notice nor sends one twice."""
from __future__ import annotations

import json
import os
import secrets
import sys
import threading
import time

from . import journal, keep, rust
from .bambu.state import BUSY, STATES
from .profiles import config_dir
from .rust import either

FILE = "notices.json"            # {"printers": {name: known}, "more": {name: known}, "started": {name: who}, "app": {kind: what}, "asked": {chat: question},
                                 #  "waiting": [notice], "waiting_more": [notice]}. An older version refuses a list with a kind it doesn't know, so only the first three are in "waiting"
FIRST = ("finished", "stopped", "paused")
PAUSED = 120                     # a slot that doesn't feed pauses the print, and the printer often goes on by itself within a minute
SETTLE = 8                       # why a print stopped can come just after the word that it did
KEPT = 12 * 3600                 # an older notice is no news
# "Printing was cancelled" in https://wiki.bambulab.com/en/hms/error-code: someone did that on purpose, and knows
CANCELED = {"0300-400C", "0500-400E"}
LOOKING = 25                     # someone who has the page open sees it there, and the page says so within this time
# the limits people can choose from. The web server knows who chose which (web/src/lib/kinds.ts)
PERCENT, MINUTES, HUMID = (25, 50, 75, 90), (60, 30, 10), (40, 50, 60)
AWAY = 180                       # a printer that is out of reach for a moment is no news
AGAIN = 3600                     # what was told is over when it has been over for this long, so a reading that goes up and down tells once
LOW, LOW_G = (10, 20), (150, 200)        # filament left, percent or grams: low from the first number down, fine again from the second up
_lock = threading.Lock()


@either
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


@either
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
    return {"kind": kind, "title": (s.get("job") or "A print")[:200], "why": _words(why) if why else None}


def _once(marks: dict, key: str, on: bool | None, now: float, hold: float = 0) -> bool:
    """True the one time this has been so for `hold` seconds. on: None when nobody can tell, or it is just beside the limit."""
    m = marks.get(key)
    if on:
        m = m or {"since": now}
        tell = not m.get("told") and now - m["since"] >= hold
        marks[key] = {"told": True} if tell or m.get("told") else m
        return tell
    if m and on is False:
        gone = m.get("gone", now)
        if m.get("told") and now - gone < AGAIN:
            marks[key] = {"told": True, "gone": gone}
        else:
            del marks[key]
    return False


def _passed(p: dict, what: str, limits: tuple, value: float | None, up: bool) -> list[int]:
    """The limits this reading has just passed. One counts only after the print was seen on its other side: what is left of the print before, or a
    value that never comes, tells nothing."""
    if value is None:
        return []
    ahead, done = p.get(what, []), p.get(what + "_done", [])
    over = [n for n in limits if (value >= n if up else value <= n)]
    new = [n for n in over if n in ahead]
    p[what] = [n for n in limits if n not in over and n not in done or n in ahead and n not in new]
    p[what + "_done"] = done + new
    return new


@either
def more(was: dict | None, s: dict | None, now: float, away: float = AWAY) -> tuple[dict | None, list[dict]]:
    """Like step, for every other kind. `s` is None while the printer can't be reached.

    A value the printer doesn't give is None here, and its kinds stay silent. A print that was already going at the first look is not told as started."""
    first = was is None
    k = {"print": was and was["print"] and dict(was["print"]), "ended": was["ended"] if was else None, "marks": dict(was["marks"]) if was else {}, "dry": dict(was["dry"]) if was else {}}
    marks, p, out = k["marks"], k["print"], []

    def tell(kind: str, title: str | None, **also) -> None:
        out.append({"kind": kind, "title": ("A print" if title is None else title)[:200], "why": None, **also})
    if s is None:
        if p and _once(marks, "lost", True, now, away):
            tell("lost", p["job"])
        return (None if first else k), out
    state, job = s.get("state") or "", s.get("job")
    if state not in STATES:
        return was, []                                        # it has not said yet
    _once(marks, "lost", False, now)
    if state in BUSY:
        layer, percent, left = s.get("layer"), s.get("progress_percent"), s.get("minutes_left")
        # one that ran and now gets ready, or is back at its beginning, is another print, also when nobody saw the end and the name is the same.
        # Another name alone is not: it was renamed
        back = p and p.get("ran") and (state in ("PREPARE", "SLICING") or percent is not None and percent + 10 <= p.get("far", 0)
                                       or p["job"] != job and p.get("layer") == "over" and layer is not None and layer <= 1)
        if not p or back or p["job"] != job and not p.get("ran"):
            p = k["print"] = {"job": job, "started": first}
        p["job"] = job
        if state == "RUNNING":                                # before that it still says things about the last print
            p["ran"] = True
            if percent is not None:
                p["far"] = max(p.get("far", 0), percent // 5 * 5)
            # well under way when first seen: too late to say so. It may also be what is left of the last print, and then it starts from the beginning soon
            if not p["started"] and (percent or 0) < 5 and (layer or 0) <= 1:
                p["started"] = True
                tell("started", job)
            if layer is not None and layer <= 1 and not p.get("layer"):
                p["layer"] = "first"
            elif layer is not None and layer > 1 and p.get("layer") == "first":
                p["layer"] = "over"
                tell("layer", job)
            if (new := _passed(p, "percent", PERCENT, percent, True)) and percent < 100:
                tell("percent", job, passed=new, value=percent)
            if (new := _passed(p, "minutes", MINUTES, left or None, False)):
                tell("minutes", job, passed=new, value=left)
    elif p:
        k.update(print=None, ended=now)
        marks.pop("lost", None)
        p = None
    here = set()

    def once(key: str, on: bool | None, hold: float = 0) -> bool:
        here.add(key)
        return _once(marks, key, on, now, hold)
    # one that comes with a print, or with its end, is told as that
    with_print, bad = bool(p) or k["ended"] is not None and now - k["ended"] < 300, []
    for x in s.get("problems") or []:
        if x["level"] in ("fatal", "serious"):
            key = f"problem {x['code']}"
            here.add(key)
            if with_print:
                marks[key] = {"told": True}                   # and stays so until the print is over, however often it comes and goes
            elif once(key, True, 30):
                bad.append(x)
    if bad:
        tell("problem", "", why=_words(bad[0]))
    for f in s.get("filaments") or []:
        if not f.get("loaded"):
            continue
        percent, grams = f.get("remaining_percent"), f.get("left_g")
        left, limits = (percent or None, LOW) if percent is not None else (grams, LOW_G)              # a sudden 0 percent is "not measured"
        on = None if left is None else True if left <= limits[0] else False if left >= limits[1] else None
        if once(f"low {f['unit']}:{f['slot']} {f.get('spool') or f.get('material')} {f.get('color')}", on):
            tell("low", f"{f['label']}, {f.get('name') or f.get('material') or 'filament'}, {f'{percent}%' if percent is not None else f'about {round(grams)} g'} left")
    for u in s.get("filament_units") or []:
        for n, z in enumerate(u["zones"]):
            at, h, left = f"{u['unit']}:{n}", z.get("humidity_percent"), z.get("drying_minutes_left")
            where = f"slots {' and '.join(map(str, z['slots']))}" if z.get("slots") else u["name"]
            # drying drives the water out of the filament and into the air
            new = [x for x in HUMID if once(f"damp {at} {x}", None if h is None or left else True if h >= x else False if h <= x - 5 else None, 600)]
            if new:
                tell("humidity", f"{h}% in {where}", passed=new)
            if left:
                end = now + left * 60
                if abs(k["dry"].get(at, 0) - end) > 300:
                    k["dry"][at] = end
            elif left == 0 and at in k["dry"] and now >= k["dry"].pop(at) - 600:              # else someone stopped it
                tell("dried", where)
    for key in [x for x in marks if x != "lost" and x not in here and not (with_print and x.startswith("problem "))]:
        _once(marks, key, False, now)
    return k, out


def _words(problem: dict) -> str | None:
    return None if problem["help"].startswith("http") else problem["help"][:300]


def _path() -> str:
    return os.path.join(config_dir(), FILE)


def _read() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            d = json.load(f)
    except (OSError, ValueError):
        d = {}
    d = {k: d.get(k) or none for k, none in (("printers", {}), ("more", {}), ("started", {}), ("app", {}), ("asked", {}), ("waiting", []), ("waiting_more", []))}
    d["waiting"] = sorted(d["waiting"] + d.pop("waiting_more"), key=lambda n: n["at"])       # one list for everything here; _write takes it apart
    return d


def _write(d: dict) -> None:
    left = [n for n in d["waiting"] if time.time() - n["at"] < KEPT]
    keep.write_json(_path(), {**d, "waiting": [n for n in left if n["kind"] in FIRST], "waiting_more": [n for n in left if n["kind"] not in FIRST]}, 0o600)


@either
def started(printer: str, title: str, home: str, job: str) -> None:
    """Someone is starting this print from the app, so its notices are theirs."""
    with _lock:
        d = _read()
        d["started"][printer] = {"title": title[:200], "home": home, "job": job}
        _write(d)


def look(printer: str, s: dict, now: float | None = None) -> str | None:
    """Returns what is new for the activity log. spools/track.py writes it down."""
    now = now or time.time()
    if rust.on():
        return rust.ask("notices.look", {"printer": printer, "s": s, "now": now})
    with _lock:
        d = _read()
        was = d["printers"].get(printer)
        known, notice = step(was, s, now)
        if known == was and not notice:
            return None
        d["printers"][printer] = known
        if notice:
            _of_printer(d, printer, notice, now)
        _write(d)
    return news(was, known, notice, s)


def also(printer: str, s: dict | None, now: float | None = None) -> None:
    """Everything `look` doesn't tell. s: None while the printer can't be reached."""
    _also(printer, s, now or time.time(), AWAY)


@either
def _also(printer: str, s: dict | None, now: float, away: float) -> None:
    with _lock:
        d = _read()
        was = d["more"].get(printer)
        known, told = more(was, s, now, away)
        if s is not None and s.get("state") in STATES:
            left = [n for n in d["waiting"] if n["kind"] != "lost" or n["printer"] != printer]
            if len(left) < len(d["waiting"]):                 # it is back before anyone was told
                d["waiting"] = left
                known["marks"].pop("lost", None)
                was = None
        if known == was and not told:
            return
        d["more"][printer] = known
        for n in told:
            _of_printer(d, printer, n, now)
        _write(d)


def begin() -> None:
    """The app has started. How long a printer was out of reach before that says nothing: nobody was looking since."""
    def go(d):
        for k in d["more"].values():
            if k and not k["marks"].get("lost", {}).get("told"):
                k["marks"].pop("lost", None)
    _safely("begin", go)


def removed(printer: str) -> None:
    """No longer a saved printer. Another one may get its name."""
    def go(d):
        for k in ("printers", "more", "started"):
            d[k].pop(printer, None)
        d["waiting"] = [n for n in d["waiting"] if n["kind"] != "lost" or n["printer"] != printer]
    _safely("removed", go, printer=printer)


OF_PRINT = ("finished", "stopped", "paused", "started", "layer", "percent", "minutes", "lost")


def _of_printer(d: dict, printer: str, notice: dict, now: float) -> None:
    who = d["started"].get(printer) or {}
    mine = notice["kind"] in OF_PRINT and who.get("title") == notice["title"]        # else it was started elsewhere, and is anyone's
    _add(d, {"at": now, "printer": printer, **notice, "home": who["home"] if mine else None, "job": who["job"] if mine else None})


def _add(d: dict, n: dict) -> None:
    d["waiting"].append({"id": secrets.token_hex(8), "at": time.time(), "printer": None, "title": "", "why": None, "home": None, "job": None, **n})


# ---- what doesn't come from a printer. None of these may stop what they are about

def _safely(name: str, fn, **given) -> None:
    """fn is the Python version of the Rust function `name`, which gets what is `given`."""
    try:
        if rust.on():
            rust.ask(f"notices.{name}", given)
            return
        with _lock:
            d = _read()
            if fn(d) is not False:
                _write(d)
    except Exception as e:  # noqa: BLE001
        journal.note("notifications.unnoted", error=e)
        print(f"a notice was not written down: {type(e).__name__}: {e}", file=sys.stderr)


def app(kind: str, what: str | None) -> None:
    """For admins: told once until `what` is another. None: it is over, and no news any more."""
    def go(d):
        if d["app"].get(kind) == what:
            return False
        d["app"][kind] = what
        if what:
            _add(d, {"kind": kind})
        else:
            d["waiting"] = [n for n in d["waiting"] if n["kind"] != kind]
    _safely("app", go, kind=kind, what=what)


def ready(home: str, title: str, job: str) -> None:
    """Something this person asked for is made. Not sent when they have it on screen."""
    _put({"kind": "ready", "title": title[:200], "home": home, "job": job, "after": time.time() + LOOKING})


def _put(notice: dict) -> None:
    _safely("put", lambda d: _add(d, notice), notice=notice)


def asks(still: dict, printer: str | None = None, job: str | None = None, chat: str | None = None, ask: str | None = None, paid: bool = False) -> None:
    """Something waits for a person's yes. still: how to see that it still does, for _open."""
    home = journal.home.get() or "main"

    def go(d):
        from .easy import about
        title = about.read(still["folder"])["name"][:200] if job else ""
        _add(d, {"kind": "yes", "title": title, "printer": printer, "home": home, "job": job, "chat": chat, "ask": ask, "paid": paid,
                 "still": still, "after": time.time() + LOOKING})
        if chat:
            d["asked"] = {c: q for c, q in d["asked"].items() if _open(q) is not False} | {chat: still}
    _safely("asks", go, still=still, printer=printer, home=home, job=job, chat=chat, ask=ask, paid=paid, looking=LOOKING)


@either
def asking(chat: str) -> bool:
    """Does this chat wait for a yes? Then that is what its person hears, and not also that it has answered."""
    with _lock:
        still = _read()["asked"].get(chat)
    return bool(still) and _open(still) is not False


def _open(still: dict) -> bool | None:
    """Does it still wait? None when nobody can tell now."""
    try:
        return _waits(still)
    except Exception:  # noqa: BLE001  (one that can't be read must not hold up the others)
        return None


def _waits(still: dict) -> bool:
    if "folder" in still:
        from .easy import printer
        return (printer.waiting(still["folder"]) or {}).get("ticket") == still["ticket"]
    from .maker import asks as questions
    return questions.state(still["root"], still["ask"]) == "waiting"


def seen(home: str, what: str) -> None:
    """This person has it on screen: "job:...", "chat:..." or "ask:..."."""
    key, _, it = what.partition(":")

    def go(d):
        left = [n for n in d["waiting"] if not ("after" in n and n["home"] == home and n.get(key) == it)] if key in ("job", "chat", "ask") else d["waiting"]
        if len(left) == len(d["waiting"]):
            return False
        d["waiting"] = left
    _safely("seen", go, home=home, what=what)


def forget(home: str) -> None:
    """An account was removed."""
    def go(d):
        d["waiting"] = [n for n in d["waiting"] if n["home"] != home]
        d["asked"] = {c: q for c, q in d["asked"].items() if _open(q) is not False}
        d["started"] = {k: v for k, v in d["started"].items() if v.get("home") != home}
    _safely("forget", go, home=home)


@either
def waiting() -> list[dict]:
    """What has not been sent yet, oldest first."""
    now = time.time()
    with _lock:
        d = _read()
        old = [n for n in d["waiting"] if now - n["at"] >= KEPT or n.get("still") and n["after"] <= now and _open(n["still"]) is False]
        if old:
            d["waiting"] = [n for n in d["waiting"] if n not in old]
            _write(d)
    return [{k: v for k, v in n.items() if k not in ("still", "after")} for n in d["waiting"]
            if n.get("after", 0) <= now and not (n.get("still") and _open(n["still"]) is None)]


@either
def sent(ids: list[str]) -> None:
    with _lock:
        d = _read()
        d["waiting"] = [n for n in d["waiting"] if n["id"] not in ids]
        _write(d)
