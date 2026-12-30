"""The spool inventory: one SQLite file, safe to share between the page, CLI and MCP server.

How much is left is `base - max(slicer total, printer total)`, counted since the last weighing.
A Bambu-tagged spool can be measured by both the slicer's estimate and the printer's own
countdown; taking the larger avoids charging the same print twice.
"""
from __future__ import annotations

import contextlib
import json
import os
import re
import secrets
import sqlite3
import time

from ..profiles import config_dir
from . import ams

LOW_G = 150
EMPTY_SPOOL_G = 250      # typical Bambu spool; other brands differ, so people can change it

SCHEMA = """
CREATE TABLE IF NOT EXISTS spools(
  id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT UNIQUE NOT NULL, material TEXT NOT NULL,
  color TEXT NOT NULL, brand TEXT, name TEXT, bambu_id TEXT, uuid TEXT UNIQUE,
  more_colors TEXT, clear INTEGER NOT NULL DEFAULT 0, net_g REAL NOT NULL, empty_g REAL, base_g REAL NOT NULL,
  used_jobs REAL NOT NULL DEFAULT 0, used_printer REAL NOT NULL DEFAULT 0, printer_low REAL,
  location TEXT, notes TEXT, dried_at REAL, weighed_at REAL, created REAL NOT NULL, archived INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS events(
  id INTEGER PRIMARY KEY AUTOINCREMENT, spool_id INTEGER NOT NULL REFERENCES spools(id), at REAL NOT NULL,
  kind TEXT NOT NULL, grams REAL, job TEXT, note TEXT);
CREATE UNIQUE INDEX IF NOT EXISTS one_charge_per_job ON events(spool_id, job) WHERE job IS NOT NULL;
CREATE TABLE IF NOT EXISTS slots(
  printer TEXT NOT NULL, slot TEXT NOT NULL, spool_id INTEGER UNIQUE NOT NULL REFERENCES spools(id),
  signature TEXT NOT NULL, sure INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(printer, slot));
CREATE TABLE IF NOT EXISTS printers(name TEXT PRIMARY KEY, seen REAL NOT NULL, slots TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS prints(
  id INTEGER PRIMARY KEY AUTOINCREMENT, printer TEXT NOT NULL, title TEXT NOT NULL, state TEXT NOT NULL,
  usage TEXT, slots TEXT NOT NULL, pct REAL NOT NULL DEFAULT 0, at REAL NOT NULL);
CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
"""


def db_path() -> str:
    return os.environ.get("STUDIO3D_SPOOLS_DB") or os.path.join(config_dir(), "spools.db")


@contextlib.contextmanager
def db():
    c = sqlite3.connect(db_path(), timeout=10, isolation_level=None)
    c.row_factory = sqlite3.Row
    try:
        c.execute("PRAGMA foreign_keys=ON")
        c.executescript(SCHEMA)
        c.execute("BEGIN IMMEDIATE")
        try:
            yield c
        except BaseException:
            c.execute("ROLLBACK")
            raise
        c.execute("COMMIT")
    finally:
        c.close()


# ---- checking what people type

def _text(v, what: str, limit: int = 80) -> str | None:
    v = str(v if v is not None else "").strip()
    if len(v) > limit:
        raise ValueError(f"{what} is too long")
    return v or None


def _grams(v, what: str, zero_ok: bool = True) -> float:
    try:
        g = float(v)
    except (TypeError, ValueError):
        raise ValueError(f"{what} must be a number of grams") from None
    if not (0 <= g <= 20000) or (g == 0 and not zero_ok):
        raise ValueError(f"{what} must be between {0 if zero_ok else 1} and 20000 grams")
    return g


def _color(v) -> str:
    v = str(v or "").strip().lstrip("#").upper()
    if not re.fullmatch(r"[0-9A-F]{6}", v):
        raise ValueError("colour must look like #1A2B3C")
    return "#" + v


def _more_colors(v) -> str | None:
    """Extra colours of a two-tone or rainbow spool, as "#112233,#445566"."""
    v = v.split(",") if isinstance(v, str) else list(v or [])
    v = [_color(x) for x in v if str(x).strip()]
    if len(v) > 5:
        raise ValueError("at most 6 colours on one spool")
    return ",".join(v) or None


FIELDS = {
    "material": lambda v: (_text(v, "material", 24) or "").upper() or _need("material"),
    "color": _color, "more_colors": _more_colors, "clear": lambda v: int(v in (True, 1, "1", "true", "yes", "on")),
    "brand": lambda v: _text(v, "brand"), "name": lambda v: _text(v, "name"),
    "location": lambda v: _text(v, "location"), "notes": lambda v: _text(v, "notes", 500),
    "bambu_id": lambda v: _text(v, "filament id", 24),
    "net_g": lambda v: _grams(v, "full weight", False), "empty_g": lambda v: None if v in (None, "") else _grams(v, "empty spool weight"),
}


def _need(what):
    raise ValueError(f"say what {what} it is")


# ---- reading

def _left(r) -> float:
    return max(0.0, round(r["base_g"] - max(r["used_jobs"], r["used_printer"]), 1))


def _spool(r, where=None) -> dict:
    left = _left(r)
    d = {k: r[k] for k in ("id", "key", "material", "color", "brand", "name", "bambu_id", "net_g",
                           "location", "notes", "dried_at", "weighed_at")}
    d.update(empty_g=r["empty_g"] if r["empty_g"] is not None else EMPTY_SPOOL_G, empty_guessed=r["empty_g"] is None,
             more_colors=(r["more_colors"] or "").split(",") if r["more_colors"] else [], clear=bool(r["clear"]), left_g=left, low=left < LOW_G, bambu_tag=bool(r["uuid"]), archived=bool(r["archived"]),
             in_printer=dict(where) if where else None)
    return d


def _row(c, ref):
    """A spool by number, or by the key in its tag or label."""
    s = str(ref if ref is not None else "").strip()
    q = ("id", int(s)) if s.isdigit() and len(s) < 12 else ("key", s)
    r = c.execute(f"SELECT * FROM spools WHERE {q[0]}=?", (q[1],)).fetchone()
    if not r:
        raise ValueError(f"there is no spool {s or '(none given)'}")
    return r


def _where(c, spool_id):
    return c.execute("SELECT printer, slot, sure FROM slots WHERE spool_id=?", (spool_id,)).fetchone()


def get(ref) -> dict:
    with db() as c:
        r = _row(c, ref)
        ev = c.execute("SELECT at, kind, grams, job, note FROM events WHERE spool_id=? ORDER BY id DESC LIMIT 20", (r["id"],))
        return {**_spool(r, _where(c, r["id"])), "history": [dict(e) for e in ev]}


def _distance(a, b) -> float:
    if not a or not b:
        return 200.0
    x, y = ([int(h[i:i + 2], 16) for i in (1, 3, 5)] for h in (a, b))
    return sum((p - q) ** 2 for p, q in zip(x, y)) ** 0.5


def overview(material=None, need_g=None, archived=False) -> dict:
    with db() as c:
        where = {r["spool_id"]: r for r in c.execute("SELECT * FROM slots")}
        every = [_spool(r, {k: where[r["id"]][k] for k in ("printer", "slot", "sure")} if r["id"] in where else None)
                 for r in c.execute("SELECT * FROM spools ORDER BY material, id")]
        printers = []
        for p in c.execute("SELECT * FROM printers ORDER BY name"):
            view = json.loads(p["slots"])
            held = {r["slot"]: r for r in where.values() if r["printer"] == p["name"]}
            for s in view:
                h = held.get(s["slot"])
                s["spool"] = h["spool_id"] if h and h["sure"] else None
                s["maybe"] = []
                if s["present"] and not s["spool"]:
                    free = [x for x in every if not x["archived"] and not x["bambu_tag"] and x["material"] == s["material"]
                            and (x["in_printer"] is None or not x["in_printer"]["sure"])]
                    free.sort(key=lambda x: (not (h and x["id"] == h["spool_id"]), _distance(x["color"], s["color"])))
                    s["maybe"] = [x["id"] for x in free[:3]]
            printers.append({"name": p["name"], "seen": p["seen"], "slots": view})
    spools = [s for s in every if s["archived"] == bool(archived)]
    if material:
        spools = [s for s in spools if s["material"] == str(material).strip().upper()]
    if need_g is not None:
        need = _grams(need_g, "amount needed")
        spools = [s for s in spools if s["left_g"] >= need]
    return {"spools": spools, "printers": printers, "low": [s["id"] for s in spools if s["low"]]}


# ---- changing

def _log(c, spool_id, kind, grams=None, job=None, note=None):
    c.execute("INSERT INTO events(spool_id, at, kind, grams, job, note) VALUES(?,?,?,?,?,?)",
              (spool_id, time.time(), kind, grams, job, note))


def _insert(c, d: dict, left_g=None, uuid=None, printer_low=None) -> int:
    f = {k: fix(d.get(k)) for k, fix in FIELDS.items() if k not in ("net_g", "empty_g")}
    f["net_g"] = FIELDS["net_g"](d["net_g"] if d.get("net_g") not in (None, "") else 1000)
    f["empty_g"] = FIELDS["empty_g"](d.get("empty_g"))
    if f["empty_g"] is None and f["brand"]:      # reuse what we learned from this brand's last weighed spool
        k = c.execute("SELECT empty_g FROM spools WHERE brand=? COLLATE NOCASE AND empty_g IS NOT NULL "
                      "ORDER BY id DESC LIMIT 1", (f["brand"],)).fetchone()
        f["empty_g"] = k["empty_g"] if k else EMPTY_SPOOL_G if f["brand"].lower().startswith("bambu") else None
    f["base_g"] = f["net_g"] if left_g is None else _grams(left_g, "amount left")
    f.update(uuid=uuid, printer_low=printer_low, key=secrets.token_hex(5) + "k", created=time.time())
    cur = c.execute(f"INSERT INTO spools({','.join(f)}) VALUES({','.join('?' * len(f))})", list(f.values()))
    _log(c, cur.lastrowid, "added", f["base_g"])
    return cur.lastrowid


def add(d: dict) -> dict:
    """Add one spool, or `count` identical ones. Each gets its own number, so each can be tracked."""
    try:
        n = int(d.get("count") or 1)
    except (TypeError, ValueError):
        n = 0
    if not 1 <= n <= 50:
        raise ValueError("add between 1 and 50 spools at a time")
    with db() as c:
        ids = [_insert(c, d, d.get("left_g") if d.get("left_g") not in (None, "") else None) for _ in range(n)]
    return {**get(ids[0]), "added": ids}


def update(ref, d: dict) -> dict:
    f = {k: FIELDS[k](v) for k, v in d.items() if k in FIELDS}
    if not f:
        raise ValueError(f"nothing to change; you can change {sorted(FIELDS)}")
    with db() as c:
        r = _row(c, ref)
        c.execute(f"UPDATE spools SET {','.join(k + '=?' for k in f)} WHERE id=?", [*f.values(), r["id"]])
    return get(r["id"])


def archive(ref, archived: bool = True) -> dict:
    with db() as c:
        r = _row(c, ref)
        c.execute("DELETE FROM slots WHERE spool_id=?", (r["id"],))
        c.execute("UPDATE spools SET archived=? WHERE id=?", (int(archived), r["id"]))
        _log(c, r["id"], "archived" if archived else "restored")
    return get(r["id"])


def weigh(ref, scale_g=None, left_g=None) -> dict:
    """Set what is left, from a kitchen scale (spool included) or as a known amount."""
    if (scale_g is None) == (left_g is None):
        raise ValueError("give either the weight on the scale or the grams left")
    with db() as c:
        r = _row(c, ref)
        if scale_g is not None:
            empty = r["empty_g"] if r["empty_g"] is not None else EMPTY_SPOOL_G
            left = _grams(scale_g, "scale weight") - empty
            if left < 0:
                raise ValueError(f"that is less than the empty spool ({empty:g} g); check the empty spool weight")
        else:
            left = _grams(left_g, "amount left")
        c.execute("UPDATE spools SET base_g=?, used_jobs=0, used_printer=0, weighed_at=? WHERE id=?",
                  (left, time.time(), r["id"]))
        _log(c, r["id"], "weighed", left)
    return get(r["id"])


def dried(ref) -> dict:
    with db() as c:
        r = _row(c, ref)
        c.execute("UPDATE spools SET dried_at=? WHERE id=?", (time.time(), r["id"]))
        _log(c, r["id"], "dried")
    return get(r["id"])


def _charge(c, spool_id, grams, job, note) -> bool:
    try:
        _log(c, spool_id, "used", grams, job, note)
    except sqlite3.IntegrityError:
        return False                         # this job was already counted
    c.execute("UPDATE spools SET used_jobs=used_jobs+? WHERE id=?", (grams, spool_id))
    return True


def use(ref, grams, job=None, note=None) -> dict:
    g = _grams(grams, "amount used", False)
    with db() as c:
        r = _row(c, ref)
        counted = _charge(c, r["id"], g, _text(job, "job", 200), _text(note, "note", 200))
    return {**get(r["id"]), "counted": counted}


def use_slots(printer: str, job: str, usage: list[dict], done: float = 1.0) -> dict:
    """Charge a finished print. usage: [{"slot": "32:0", "grams": 12.3}]; done: share printed, 0-1.

    Safe to call again for the same job. Slots with no confirmed spool are listed, not guessed.
    """
    job = _text(job, "job", 200) or _need("job")
    if not 0 <= float(done) <= 1:
        raise ValueError("done must be between 0 and 1")
    totals: dict[str, float] = {}
    for u in usage:
        totals[u["slot"]] = totals.get(u["slot"], 0) + _grams(u["grams"], "amount used") * float(done)
    counted, unknown = [], []
    with db() as c:
        for slot, g in totals.items():
            r = c.execute("SELECT spool_id FROM slots WHERE printer=? AND slot=? AND sure=1", (printer, slot)).fetchone()
            if not r:
                unknown.append({"slot": slot, "grams": round(g, 1)})
            elif g > 0 and _charge(c, r["spool_id"], round(g, 2), f"{printer}/{job}", None):
                counted.append({"spool": r["spool_id"], "grams": round(g, 1)})
    return {"counted": counted, "no_spool_known": unknown}


# ---- slots

def _view(c, printer) -> list[dict]:
    p = c.execute("SELECT slots FROM printers WHERE name=?", (printer,)).fetchone()
    if not p:
        raise ValueError(f"no slots known for {printer!r} yet; refresh that printer first")
    return json.loads(p["slots"])


def _slot(c, printer, slot) -> dict:
    s = next((s for s in _view(c, printer) if slot in (s["slot"], s["label"])), None)
    if not s:
        raise ValueError(f"{printer} has no slot {slot!r}")
    return s


def _put(c, printer, s: dict, spool_id: int):
    c.execute("DELETE FROM slots WHERE spool_id=? OR (printer=? AND slot=?)", (spool_id, printer, s["slot"]))
    c.execute("INSERT INTO slots VALUES(?,?,?,?,1)", (printer, s["slot"], spool_id, ams.signature(s)))


def place(ref, printer: str, slot: str) -> dict:
    """Say which spool is in a slot. This is a note for us; it changes nothing on the printer."""
    with db() as c:
        r, s = _row(c, ref), _slot(c, printer, slot)
        if r["archived"]:
            raise ValueError("that spool is archived; restore it first")
        if s["uuid"] and s["uuid"] != r["uuid"]:
            raise ValueError(f"the printer read a Bambu tag in {s['label']}, so it already knows which spool that is")
        if r["uuid"] and s["present"] and s["uuid"] != r["uuid"]:
            raise ValueError(f"spool {r['id']} has a Bambu tag, and the printer does not see that tag in {s['label']}")
        _put(c, printer, s, r["id"])
        _log(c, r["id"], "placed", note=f"{printer}, {s['label']}")
        out = {"spool": r["id"], "printer": printer, "slot": s["slot"], "label": s["label"]}
        if s["material"] and s["material"] != r["material"]:
            out["warning"] = (f"the printer thinks {s['label']} holds {s['material']}, but this spool is {r['material']}. "
                              "Change the slot on the printer or in Bambu Studio, or it will print at the wrong temperature.")
        elif not s["present"]:
            out["warning"] = f"the printer last saw {s['label']} empty; refresh once the spool is in"
    return out


def take_out(ref, location=None) -> dict:
    with db() as c:
        r = _row(c, ref)
        c.execute("DELETE FROM slots WHERE spool_id=?", (r["id"],))
        if location is not None:
            c.execute("UPDATE spools SET location=? WHERE id=?", (_text(location, "location"), r["id"]))
        _log(c, r["id"], "taken out", note=_text(location, "location"))
    return get(r["id"])


def adopt(printer: str, slot: str, d: dict | None = None) -> dict:
    """Add the spool sitting in a slot, starting from what the printer already knows about it."""
    with db() as c:
        s = _slot(c, printer, slot)
        if not s["present"]:
            raise ValueError(f"{s['label']} is empty")
        if c.execute("SELECT 1 FROM slots WHERE printer=? AND slot=? AND sure=1", (printer, s["slot"])).fetchone():
            raise ValueError(f"{s['label']} already has a spool")
        seen = {k: s[k] for k in ("material", "color", "more_colors", "bambu_id", "name") if s[k]}
        d = {**seen, **{k: v for k, v in (d or {}).items() if v not in (None, "")}}
        sid = _insert(c, d, d.get("left_g") if d.get("left_g") not in (None, "") else None)
        _put(c, printer, s, sid)
    return get(sid)


def sync(printer: str, report: dict) -> dict:
    """Take in a printer's report: recognise Bambu tags, count them down, notice swaps."""
    view = ams.slots(report)
    new, check = [], []
    with db() as c:
        c.execute("INSERT OR REPLACE INTO printers VALUES(?,?,?)", (printer, time.time(), json.dumps(view)))
        held = {r["slot"]: r for r in c.execute("SELECT * FROM slots WHERE printer=?", (printer,))}
        for gone in set(held) - {s["slot"] for s in view if s["present"]}:
            c.execute("DELETE FROM slots WHERE printer=? AND slot=?", (printer, gone))
        for s in view:
            if not s["present"]:
                continue
            h = held.get(s["slot"])
            if s["uuid"]:
                r = c.execute("SELECT * FROM spools WHERE uuid=?", (s["uuid"],)).fetchone()
                if r:
                    sid = r["id"]
                    if r["archived"]:
                        c.execute("UPDATE spools SET archived=0 WHERE id=?", (sid,))
                    _countdown(c, r, s["left_g"])
                else:
                    # 0 on first sight usually means "not measured", so assume a full spool
                    left = s["left_g"] or None
                    sid = _insert(c, {"material": s["material"] or "UNKNOWN", "color": s["color"] or "#808080",
                                      "brand": "Bambu Lab", "name": s["name"], "more_colors": s["more_colors"], "bambu_id": s["bambu_id"],
                                      "net_g": s["net_g"]}, left, s["uuid"], left)
                    new.append(sid)
                _put(c, printer, s, sid)
            elif h and h["sure"] and h["signature"] != ams.signature(s):
                c.execute("UPDATE slots SET sure=0 WHERE printer=? AND slot=?", (printer, s["slot"]))
                check.append(s["label"])
            elif not h or not h["sure"]:
                check.append(s["label"])
    return {"printer": printer, "new_spools": new, "which_spool_is_in": check}


def _countdown(c, r, now_g):
    """The printer's estimate wobbles, so only a new low counts as use."""
    if now_g is None:
        return
    low = r["printer_low"]
    if low is None:
        if now_g > 0:
            c.execute("UPDATE spools SET printer_low=? WHERE id=?", (now_g, r["id"]))
        return
    if now_g >= low or (now_g == 0 and low > 0.1 * r["net_g"]):   # a sudden 0 is "not measured"
        return
    c.execute("UPDATE spools SET used_printer=used_printer+?, printer_low=? WHERE id=?", (low - now_g, now_g, r["id"]))


# ---- small settings

def meta(k: str, v: str | None = None) -> str | None:
    with db() as c:
        if v is not None:
            c.execute("INSERT OR REPLACE INTO meta VALUES(?,?)", (k, v))
        r = c.execute("SELECT v FROM meta WHERE k=?", (k,)).fetchone()
    return r["v"] if r else None
