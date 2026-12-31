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
from . import ams, catalog
from ..rust import either

LOW_G = 150
NEAR = 60                # how far apart two colors may be and still be the same filament: people pick a close one on the printer
RECENT = 3 * 86400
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
CREATE TABLE IF NOT EXISTS codes(code TEXT PRIMARY KEY, what TEXT NOT NULL, at REAL NOT NULL);
CREATE TABLE IF NOT EXISTS owed(
  id INTEGER PRIMARY KEY AUTOINCREMENT, printer TEXT NOT NULL, slot TEXT NOT NULL, label TEXT NOT NULL, signature TEXT NOT NULL,
  job TEXT NOT NULL, title TEXT, grams REAL NOT NULL, at REAL NOT NULL, gone INTEGER NOT NULL DEFAULT 0, UNIQUE(printer, slot, job));
"""


def db_path() -> str:
    return os.environ.get("STUDIO3D_SPOOLS_DB") or os.path.join(config_dir(), "spools.db")


def _upgrade(c):
    has = {r["name"] for r in c.execute("PRAGMA table_info(spools)")}
    if "line" not in has:
        _from_before_the_catalog(c)
    if "opened" not in has:
        _from_before_following(c)


def _from_before_the_catalog(c):
    """"See-through" and "mixed colors" were switches, and a tagged spool's line sat in its name."""
    for col in ("line TEXT", "finish TEXT NOT NULL DEFAULT 'standard'", "label TEXT"):
        c.execute(f"ALTER TABLE spools ADD COLUMN {col}")
    c.execute("UPDATE spools SET finish=CASE WHEN more_colors IS NOT NULL THEN 'split' WHEN clear=1 THEN 'clear' ELSE 'standard' END")
    for r in c.execute("SELECT * FROM spools WHERE name IS NOT NULL").fetchall():
        if L := catalog.line(r["brand"], r["name"]):
            hit = catalog.nearest(r["brand"], L["line"], r["color"])
            c.execute("UPDATE spools SET line=?, name=?, finish=CASE finish WHEN 'standard' THEN ? ELSE finish END WHERE id=?",
                      (L["line"], hit and hit["name"], (hit or L)["finish"], r["id"]))


def _from_before_following(c):
    """opened: when it was first used; none is a full, unopened one. out_at: it came out of a printer and nobody has said where it went.
    out_of: [printer, slot, signature] it was last in. guess_at: when the app itself worked out that it is in its slot."""
    for col in ("spot TEXT", "opened REAL", "out_at REAL", "out_of TEXT", "guess_at REAL"):
        c.execute(f"ALTER TABLE spools ADD COLUMN {col}")
    c.execute("ALTER TABLE prints ADD COLUMN charged TEXT")
    c.execute("UPDATE spools SET opened=created WHERE base_g<net_g OR used_jobs>0 OR used_printer>0 OR uuid IS NOT NULL OR id IN (SELECT spool_id FROM slots)"
              " OR id IN (SELECT spool_id FROM events WHERE kind IN ('placed','used','weighed','dried','taken out'))")
    # the last week's prints from slots nobody had named were not counted at all
    for r in c.execute("SELECT * FROM prints WHERE state='done' AND usage IS NOT NULL AND at>? ORDER BY id", (time.time() - 7 * 86400,)).fetchall():
        job = f"{r['printer']}/print {r['id']}"
        for slot, g in _totals(json.loads(r["usage"])).items():
            g = round(g * r["pct"] / 100, 2)
            if g < 1 or c.execute("SELECT 1 FROM events WHERE job=? AND abs(grams-?)<0.01", (job, g)).fetchone():
                continue
            named = c.execute("SELECT 1 FROM slots WHERE printer=? AND slot=? AND sure=1", (r["printer"], slot)).fetchone()
            _owe(c, r["printer"], slot, job, r["title"], g, r["at"], int(bool(named)))


@contextlib.contextmanager
def db():
    c = sqlite3.connect(db_path(), timeout=10, isolation_level=None)
    c.row_factory = sqlite3.Row
    try:
        c.execute("PRAGMA foreign_keys=ON")
        c.executescript(SCHEMA)
        c.execute("BEGIN IMMEDIATE")
        try:
            _upgrade(c)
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
        raise ValueError("color must look like #1A2B3C")
    return "#" + v


def _more_colors(v) -> str | None:
    """Extra colors of a two-tone or rainbow spool, as "#112233,#445566"."""
    v = v.split(",") if isinstance(v, str) else list(v or [])
    v = [_color(x) for x in v if str(x).strip()]
    if len(v) > 5:
        raise ValueError("at most 6 colors on one spool")
    return ",".join(v) or None


def _finish(v) -> str:
    v = str(v or "standard").strip().lower()
    if v not in catalog.FINISHES:
        raise ValueError(f"finish must be one of {', '.join(catalog.FINISHES)}")
    return v


def _span(v, what: str, lo: float, hi: float) -> list | None:
    if v in (None, "", []):
        return None
    try:
        a, b = sorted(float(x) for x in v)
    except (TypeError, ValueError):
        raise ValueError(f"{what} needs a low and a high number") from None
    if not lo <= a <= b <= hi:
        raise ValueError(f"{what} should be between {lo:g} and {hi:g}")
    return [int(x) if x == int(x) else x for x in (a, b)]


def _label(v) -> str | None:
    """What the box or spool says about printing, which beats the catalog:
    {nozzle: [{speed: [50, 100] or null, c: [230, 240]}], bed_c: [60, 70], dry: {temp_c, hours}}. Any part can be missing."""
    if isinstance(v, str):
        try:
            v = json.loads(v) if v.strip() else None
        except ValueError:
            v = [v]
    if not v:
        return None
    if not isinstance(v, dict) or not isinstance(v.get("nozzle") or [], list) or not isinstance(v.get("dry") or {}, dict):
        raise ValueError("label must be like {nozzle: [{speed: [50, 100], c: [230, 240]}], bed_c: [60, 70], dry: {temp_c: 65, hours: 8}}")
    out = {}
    rows = [{"speed": _span(n.get("speed"), "print speed", 1, 2000), "c": _span(n.get("c"), "nozzle temperature", 100, 450)}
            for n in (v.get("nozzle") or [])[:6] if isinstance(n, dict) and n.get("c")]
    if rows:
        out["nozzle"] = rows
    if bed := _span(v.get("bed_c"), "bed temperature", 0, 150):
        out["bed_c"] = bed
    d = v.get("dry") or {}
    if d.get("temp_c"):
        out["dry"] = {"temp_c": _span([d["temp_c"]] * 2, "drying temperature", 30, 150)[0],
                      "hours": _span([d["hours"]] * 2, "drying hours", 0.5, 72)[0] if d.get("hours") else None}
    return json.dumps(out) if out else None


FIELDS = {
    "material": lambda v: (_text(v, "material", 24) or "").upper() or _need("material"),
    "color": _color, "more_colors": _more_colors, "finish": _finish, "label": _label,
    "brand": lambda v: _text(v, "brand"), "line": lambda v: _text(v, "type"), "name": lambda v: _text(v, "name"),
    "location": lambda v: _text(v, "location"), "notes": lambda v: _text(v, "notes", 500),
    "spot": lambda v: _text(v, "spot", 40), "bambu_id": lambda v: _text(v, "filament id", 24),
    "net_g": lambda v: _grams(v, "full weight", False), "empty_g": lambda v: None if v in (None, "") else _grams(v, "empty spool weight"),
}


SHARED = ("bambu_id", "brand", "color", "empty_g", "finish", "label", "line", "material", "more_colors", "name", "net_g")     # what identical spools have in common


def same_kind(a, b) -> bool:
    """PA6-CF and PA-CF, or TPU and TPU-AMS, are one material to us. PETG and PETG-CF are not."""
    f = lambda m: (re.sub(r"\d+$|\+$", "", str(m or "").upper().split("-")[0].split(" ")[0]), next((x for x in ("CF", "GF") if str(m or "").upper().endswith(x)), ""))
    return bool(a) and f(a) == f(b)


def _need(what):
    raise ValueError(f"say what {what} it is")


# ---- reading

def _left(r) -> float:
    return max(0.0, round(r["base_g"] - max(r["used_jobs"], r["used_printer"]), 1))


def _kin(r) -> str:
    """The same for spools of the same filament, so they can be counted together."""
    k = [catalog.key(r[x]) for x in ("brand", "line", "material", "name")]
    return "|".join(k if r["name"] else [*k, r["color"], r["more_colors"] or ""])


def _spool(r, where=None) -> dict:
    left = _left(r)
    d = {k: r[k] for k in ("id", "key", "material", "color", "finish", "brand", "line", "name", "bambu_id", "net_g",
                           "location", "spot", "notes", "dried_at", "weighed_at")}
    d.update(stock=_kin(r), sealed=r["opened"] is None, guess=r["guess_at"] is not None, out_at=r["out_at"] if (r["out_at"] or 0) > time.time() - RECENT else None)
    d.update(empty_g=r["empty_g"] if r["empty_g"] is not None else EMPTY_SPOOL_G, empty_guessed=r["empty_g"] is None,
             more_colors=(r["more_colors"] or "").split(",") if r["more_colors"] else [], label=json.loads(r["label"]) if r["label"] else None, left_g=left, low=left < LOW_G, bambu_tag=bool(r["uuid"]), archived=bool(r["archived"]),
             in_printer=dict(where) if where else None)
    d["print"] = {**(catalog.facts(r["brand"], r["line"], r["material"]) or {}), **(d["label"] or {})}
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


@either
def get(ref) -> dict:
    with db() as c:
        r = _row(c, ref)
        ev = c.execute("SELECT at, kind, grams, job, note FROM events WHERE spool_id=? ORDER BY id DESC LIMIT 20", (r["id"],))
        return {**_spool(r, _where(c, r["id"])), "history": [dict(e) for e in ev]}


@either
def overview(material=None, need_g=None, archived=False) -> dict:
    with db() as c:
        where = {r["spool_id"]: r for r in c.execute("SELECT * FROM slots")}
        every = [_spool(r, {k: where[r["id"]][k] for k in ("printer", "slot", "sure")} if r["id"] in where else None)
                 for r in c.execute("SELECT * FROM spools ORDER BY material, id")]
        owed = c.execute("SELECT * FROM owed ORDER BY id").fetchall()
        printers = []
        for p in c.execute("SELECT * FROM printers ORDER BY name"):
            view = json.loads(p["slots"])
            held = {r["slot"]: r for r in where.values() if r["printer"] == p["name"]}
            for s in view:
                h = held.get(s["slot"])
                s["spool"] = h["spool_id"] if h and h["sure"] else None
                s["guess"] = any(x["guess"] for x in every if x["id"] == s["spool"])
                s["maybe"] = _likely(every, s, h) if s["present"] and not s["spool"] else []
                s["owed"] = [{k: o[k] for k in ("id", "title", "grams", "at")} for o in owed if not o["gone"] and (o["printer"], o["slot"]) == (p["name"], s["slot"])]
            printers.append({"name": p["name"], "seen": p["seen"], "slots": view})
    unclaimed = []
    for o in owed:
        if o["gone"]:
            head, color = o["signature"].rsplit("|", 1)
            material_ = head.split("|", 2)[2]
            seen = {"material": material_ or None, "color": color or None}
            unclaimed.append({**{k: o[k] for k in ("id", "printer", "label", "title", "grams", "at")}, **seen, "maybe": _likely(every, seen, None)})
    spools = [s for s in every if s["archived"] == bool(archived)]
    if material:
        spools = [s for s in spools if s["material"] == str(material).strip().upper()]
    if need_g is not None:
        need = _grams(need_g, "amount needed")
        spools = [s for s in spools if s["left_g"] >= need]
    return {"spools": spools, "printers": printers, "places": places(), "low": [s["id"] for s in spools if s["low"]],
            "stock": _stock(spools), "unclaimed": unclaimed}


def _likely(every, s, h) -> list[int]:
    """Up to three spools that could be the one in a slot, the last known one first and then the nearest color. Of identical unopened ones, just one."""
    free = [x for x in every if not x["archived"] and not x["bambu_tag"] and same_kind(x["material"], s["material"])
            and (x["in_printer"] is None or not x["in_printer"]["sure"])]
    free.sort(key=lambda x: (not (h and x["id"] == h["spool_id"]), catalog.distance(x["color"], s["color"]) if s["color"] else 0))
    out, had = [], set()
    for x in free:
        if not (x["sealed"] and x["stock"] in had):
            out.append(x["id"])
        if x["sealed"]:
            had.add(x["stock"])
    return out[:3]


def _stock(spools) -> list[dict]:
    """How much there is of each filament, and in what state."""
    out = {}
    for s in spools:
        g = out.setdefault(s["stock"], {"stock": s["stock"], "spools": [], "in_printer": 0, "open": 0, "sealed": 0, "left_g": 0.0})
        g["spools"].append(s["id"])
        g["in_printer" if s["in_printer"] and s["in_printer"]["sure"] else "sealed" if s["sealed"] else "open"] += 1
        g["left_g"] = round(g["left_g"] + s["left_g"], 1)
    return list(out.values())


# ---- changing

def _log(c, spool_id, kind, grams=None, job=None, note=None, at=None):
    c.execute("INSERT INTO events(spool_id, at, kind, grams, job, note) VALUES(?,?,?,?,?,?)",
              (spool_id, at or time.time(), kind, grams, job, note))


def _known(d: dict) -> dict:
    """Fill the gaps in what was said from the code on the box, or from the catalog by brand, type and color name."""
    d = {k: v for k, v in d.items() if v not in (None, "")}
    look = find(d["code"]) if d.get("code") else {}
    hits = look["found"] if look.get("sure") else []        # "probably" is for a person to confirm
    said = lambda h: all(catalog.key(d[k]) == catalog.key(h[k]) for k in ("brand", "line", "name") if d.get(k))
    hit = next(filter(said, hits), None) if len(hits) == 1 or d.get("name") else None
    hit = hit or catalog.named(d.get("brand"), d.get("line"), d.get("name"))
    if not hit and (L := catalog.line(d.get("brand"), d.get("line"))):
        hit = {"material": L["material"], "finish": L["finish"]}
    if hit and "color" in d:                    # their color, so not the catalog's second one
        hit = {k: v for k, v in hit.items() if k != "more_colors"}
    return {**(hit or {}), **d}


def _insert(c, d: dict, left_g=None, uuid=None, printer_low=None) -> int:
    if d.get("more_colors") and not d.get("finish"):
        d = {**d, "finish": "split"}
    f = {k: fix(d.get(k)) for k, fix in FIELDS.items() if k not in ("net_g", "empty_g")}
    f["net_g"] = FIELDS["net_g"](d["net_g"] if d.get("net_g") not in (None, "") else 1000)
    f["empty_g"] = FIELDS["empty_g"](d.get("empty_g"))
    if f["empty_g"] is None and f["brand"]:      # what was last used for this brand and type, then the catalog, then the brand
        seen = "SELECT empty_g FROM spools WHERE brand=? COLLATE NOCASE AND empty_g IS NOT NULL"
        k = c.execute(f"{seen} AND line IS ? ORDER BY id DESC LIMIT 1", (f["brand"], f["line"])).fetchone() if f["line"] else None
        L = catalog.line(f["brand"], f["line"])
        k = k or (L if L and L["empty_g"] else c.execute(f"{seen} ORDER BY id DESC LIMIT 1", (f["brand"],)).fetchone())
        f["empty_g"] = k["empty_g"] if k else EMPTY_SPOOL_G if f["brand"].lower().startswith("bambu") else None
    f["base_g"] = f["net_g"] if left_g is None else _grams(left_g, "amount left")
    f.update(uuid=uuid, printer_low=printer_low, key=secrets.token_hex(5) + "k", created=time.time())
    f["opened"] = f["created"] if f["base_g"] < f["net_g"] or uuid else None
    cur = c.execute(f"INSERT INTO spools({','.join(f)}) VALUES({','.join('?' * len(f))})", list(f.values()))
    _log(c, cur.lastrowid, "added", f["base_g"])
    return cur.lastrowid


@either
def add(d: dict) -> dict:
    """Add one spool, or `count` identical ones. Each gets its own number, so each can be tracked."""
    try:
        n = int(d.get("count") or 1)
    except (TypeError, ValueError):
        n = 0
    if not 1 <= n <= 50:
        raise ValueError("add between 1 and 50 spools at a time")
    d = _known(d)
    with db() as c:
        ids = [_insert(c, d, d.get("left_g") if d.get("left_g") not in (None, "") else None) for _ in range(n)]
        _learn(c, d.get("code"), ids[0])
    return {**get(ids[0]), "added": ids}


# ---- places to keep spools

@either
def places() -> list[str]:
    """The person's own list first, then any place a spool already names."""
    with db() as c:
        r = c.execute("SELECT v FROM meta WHERE k='places'").fetchone()
        used = [x["location"] for x in c.execute("SELECT DISTINCT location FROM spools WHERE location IS NOT NULL ORDER BY location")]
    kept = json.loads(r["v"]) if r else []
    return kept + [u for u in used if u not in kept]


@either
def set_place(name=None, new=None) -> dict:
    """Add a place (new), rename one (name and new) or remove one (name). Spools follow a rename, and lose a removed place."""
    name, new = _text(name, "place"), _text(new, "place", 40)
    if not name and not new:
        _need("place")
    now = places()
    if name and name not in now:
        raise ValueError(f"there is no place called {name!r}")
    if new and any(p.lower() == new.lower() for p in now if p != name):
        raise ValueError(f"you already have a place called {new!r}")
    now = [*now, new] if not name else [new if p == name else p for p in now if new or p != name]
    if len(now) > 100:
        raise ValueError("that is more than 100 places")
    with db() as c:
        c.execute("INSERT OR REPLACE INTO meta VALUES('places',?)", (json.dumps(now),))
        if name:
            c.execute("UPDATE spools SET location=?, spot=CASE WHEN ? IS NULL THEN NULL ELSE spot END WHERE location=?", (new, new, name))
    return {"places": now}


# ---- codes on the box

@either
def find(code) -> dict:
    """Which filament a barcode, product number or tag number stands for. `found` is empty when nobody has said yet."""
    from . import tags
    code = _text(code, "code", 300) or _need("code")
    if ref := tags.key_in(code):                # one of our own labels
        with db() as c:
            r = c.execute("SELECT id FROM spools WHERE key=?", (ref,)).fetchone()
        return {"code": code, "found": [], "spool": r["id"] if r else None, "sure": True}
    with db() as c:
        r = c.execute("SELECT what FROM codes WHERE code=?", (catalog.code_key(code),)).fetchone()
        s = catalog.stem(code)
        kin = [json.loads(x["what"]) for x in c.execute("SELECT code, what FROM codes WHERE code LIKE ? ORDER BY at DESC", (f"{s}%Z",))
               if s == catalog.stem(x["code"])] if s and not r else []
    if found := [json.loads(r["what"])] if r else catalog.by_code(code):
        return {"code": code, "found": found, "spool": None, "sure": True}
    kin = {tuple(catalog.key(h[k]) for k in ("brand", "line", "name")): h for h in [*kin, *(catalog.by_stem(s) if s else [])]}
    return {"code": code, "found": list(kin.values()), "spool": None, "sure": False}


def find_photo(data: bytes) -> dict:
    codes = catalog.read_photo(data)
    if not codes:
        raise ValueError("no barcode found in that photo; get closer, with the whole code in the picture and in focus")
    every = [find(x) for x in codes if len(x) <= 300]
    every.sort(key=lambda f: not f["sure"])
    return next((f for f in every if f["found"] or f["spool"]), next((f for f in every if _learnable(f["code"])), {"code": None, "found": [], "spool": None, "sure": False}))


def _learnable(code) -> bool:
    """A web address is printed on every box of a brand, so it says nothing about one filament."""
    return 4 <= len(catalog.code_key(code)) <= 40 and "://" not in str(code)


def _learn(c, code, spool_id):
    if not code or not _learnable(code):
        return
    r = c.execute("SELECT * FROM spools WHERE id=?", (spool_id,)).fetchone()
    same = lambda h: all(catalog.key(h[k]) == catalog.key(r[k]) for k in ("brand", "line", "name", "material"))
    if any(same(h) for h in catalog.by_code(code)):
        c.execute("DELETE FROM codes WHERE code=?", (catalog.code_key(code),))
        return
    what = {k: r[k] for k in ("brand", "line", "material", "name", "color", "finish", "net_g", "empty_g", "bambu_id")}
    what.update(more_colors=(r["more_colors"] or "").split(",") if r["more_colors"] else [], label=json.loads(r["label"]) if r["label"] else None)
    c.execute("INSERT OR REPLACE INTO codes VALUES(?,?,?)", (catalog.code_key(code), json.dumps(what), time.time()))


@either
def update(ref, d: dict) -> dict:
    """Change a spool. all: what identical spools have in common changes on every one of them. left_g sets what is left."""
    f = {k: FIELDS[k](v) for k, v in d.items() if k in FIELDS}
    left = _grams(d["left_g"], "amount left") if d.get("left_g") not in (None, "") else None
    if not f and left is None:
        raise ValueError(f"nothing to change; you can change {sorted(FIELDS)}")
    with db() as c:
        r = _row(c, ref)
        if "location" in f and "spot" not in f and f["location"] != r["location"]:
            f["spot"] = None
        for x in c.execute("SELECT * FROM spools WHERE archived=? ORDER BY id", (r["archived"],)).fetchall() if d.get("all") else [r]:
            g = f if x["id"] == r["id"] else {k: v for k, v in f.items() if k in SHARED} if _kin(x) == _kin(r) else {}
            if not g:
                continue
            c.execute(f"UPDATE spools SET {','.join(k + '=?' for k in g)} WHERE id=?", [*g.values(), x["id"]])
            if "net_g" in g and x["opened"] is None:
                c.execute("UPDATE spools SET base_g=net_g WHERE id=?", (x["id"],))
        if "location" in f:
            c.execute("UPDATE spools SET out_at=NULL WHERE id=?", (r["id"],))
        if left is not None and abs(left - _left(_row(c, r["id"]))) > 0.05:
            _set_left(c, r["id"], left)
    return get(r["id"])


def _set_left(c, spool_id, left):
    c.execute("UPDATE spools SET base_g=?, used_jobs=0, used_printer=0, weighed_at=?, opened=CASE WHEN ?<net_g THEN COALESCE(opened,?) ELSE opened END WHERE id=?",
              (left, time.time(), left, time.time(), spool_id))
    _log(c, spool_id, "weighed", left)


@either
def archive(ref, archived: bool = True) -> dict:
    with db() as c:
        r = _row(c, ref)
        _let_go(c, r["id"])
        c.execute("UPDATE spools SET archived=?, out_at=NULL, guess_at=NULL WHERE id=?", (int(archived), r["id"]))
        _log(c, r["id"], "archived" if archived else "restored")
    return get(r["id"])


@either
def remove(ref) -> dict:
    """Take a spool off the list for good, with its history: for one added by mistake."""
    with db() as c:
        r = _row(c, ref)
        _let_go(c, r["id"])
        c.execute("DELETE FROM events WHERE spool_id=?", (r["id"],))
        c.execute("DELETE FROM spools WHERE id=?", (r["id"],))
    return {"removed": r["id"]}


@either
def count(ref, sealed=None, location=None) -> dict:
    """How many unopened spools there are of the same filament as this one, and where they are kept. Adds or takes away spools to match."""
    try:
        want = None if sealed is None else int(sealed)
    except (TypeError, ValueError):
        want = -1
    if want is not None and not 0 <= want <= 200:
        raise ValueError("say how many unopened spools there are, from 0 to 200")
    place = _text(location, "location")
    with db() as c:
        r = _row(c, ref)
        kin = [x for x in c.execute("SELECT * FROM spools WHERE archived=0 ORDER BY id").fetchall() if _kin(x) == _kin(r)]
        have = [x for x in kin if x["opened"] is None]
        if want is not None:
            for x in have[want:]:
                c.execute("DELETE FROM events WHERE spool_id=?", (x["id"],))
                c.execute("DELETE FROM spools WHERE id=?", (x["id"],))
            like = (have or kin or [r])[-1]
            f = {k: like[k] for k in FIELDS if k != "notes"}
            for _ in range(want - len(have)):
                f.update(base_g=like["net_g"], key=secrets.token_hex(5) + "k", created=time.time())
                cur = c.execute(f"INSERT INTO spools({','.join(f)}) VALUES({','.join('?' * len(f))})", list(f.values()))
                _log(c, cur.lastrowid, "added", f["base_g"])
        if location is not None:
            for x in c.execute("SELECT * FROM spools WHERE archived=0 AND opened IS NULL").fetchall():
                if _kin(x) == _kin(r):
                    c.execute("UPDATE spools SET location=?, spot=NULL WHERE id=?", (place, x["id"]))
        n = [x["id"] for x in c.execute("SELECT * FROM spools WHERE archived=0 AND opened IS NULL ORDER BY id").fetchall() if _kin(x) == _kin(r)]
    return {"sealed": n}


@either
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
        _set_left(c, r["id"], left)
    return get(r["id"])


@either
def dried(ref) -> dict:
    with db() as c:
        r = _row(c, ref)
        c.execute("UPDATE spools SET dried_at=?, opened=COALESCE(opened,?) WHERE id=?", (time.time(), time.time(), r["id"]))
        _log(c, r["id"], "dried")
    return get(r["id"])


def _charge(c, spool_id, grams, job, note) -> bool:
    try:
        _log(c, spool_id, "used", grams, job, note)
    except sqlite3.IntegrityError:
        return False                         # this job was already counted
    c.execute("UPDATE spools SET used_jobs=used_jobs+?, opened=COALESCE(opened,?) WHERE id=?", (grams, time.time(), spool_id))
    return True


@either
def use(ref, grams, job=None, note=None) -> dict:
    g = _grams(grams, "amount used", False)
    with db() as c:
        r = _row(c, ref)
        counted = _charge(c, r["id"], g, _text(job, "job", 200), _text(note, "note", 200))
    return {**get(r["id"]), "counted": counted}


@either
def use_slots(printer: str, job: str, usage: list[dict], done: float = 1.0, note: str | None = None) -> dict:
    """Charge a finished print. usage: [{"slot": "32:0", "grams": 12.3}]; done: share printed, 0-1.

    Safe to call again for the same job. Slots with no known spool are listed, and the grams come off as soon as it has a name.
    """
    job = _text(job, "job", 200) or _need("job")
    if not 0 <= float(done) <= 1:
        raise ValueError("done must be between 0 and 1")
    totals: dict[str, float] = {}
    for u in usage:
        totals[u["slot"]] = totals.get(u["slot"], 0) + _grams(u["grams"], "amount used") * float(done)
    note = _text(note, "note", 200)
    counted, unknown = [], []
    with db() as c:
        for slot, g in totals.items():
            r = c.execute("SELECT spool_id FROM slots WHERE printer=? AND slot=? AND sure=1", (printer, slot)).fetchone()
            if not r:
                unknown.append({"slot": slot, "grams": round(g, 1)})
                if round(g, 2) > 0:
                    _owe(c, printer, slot, f"{printer}/{job}", note, round(g, 2))
            elif g > 0 and _charge(c, r["spool_id"], round(g, 2), f"{printer}/{job}", note):
                counted.append({"spool": r["spool_id"], "grams": round(g, 1)})
    return {"counted": counted, "no_spool_known": unknown}


def _totals(usage) -> dict:
    out: dict[str, float] = {}
    for u in usage or []:
        out[u["slot"]] = out.get(u["slot"], 0) + u["grams"]
    return out


# ---- grams used by a spool nobody has named yet

def _owe(c, printer, slot, job, title, grams, at=None, gone=0):
    p = c.execute("SELECT slots FROM printers WHERE name=?", (printer,)).fetchone()
    s = next((s for s in json.loads(p["slots"]) if s["slot"] == slot), None) if p else None
    c.execute("INSERT OR REPLACE INTO owed(printer, slot, label, signature, job, title, grams, at, gone) VALUES(?,?,?,?,?,?,?,?,?)",
              (printer, slot, s["label"] if s else slot, ams.signature(s or {}), job, title, grams, at or time.time(), gone))


def _settle(c, printer, slot, spool_id) -> float:
    """The spool in this slot has a name now, so it pays. Not if what is left was set after that print."""
    r, paid = _row(c, spool_id), 0.0
    for o in c.execute("SELECT * FROM owed WHERE printer=? AND slot=? AND gone=0 ORDER BY id", (printer, slot)).fetchall():
        if not r["uuid"] and (r["weighed_at"] or 0) <= o["at"] and _charge(c, spool_id, o["grams"], o["job"], o["title"]):
            paid += o["grams"]
        c.execute("DELETE FROM owed WHERE id=?", (o["id"],))
    return round(paid, 1)


@either
def claim(owed, spool=None) -> dict:
    """Which spool a print used, when that spool had left its slot before anyone named it. No spool: forget it."""
    with db() as c:
        o = c.execute("SELECT * FROM owed WHERE id=?", (int(owed),)).fetchone()
        if not o:
            raise ValueError("that print has already been counted")
        if spool is not None:
            _charge(c, _row(c, spool)["id"], o["grams"], o["job"], o["title"])
        c.execute("DELETE FROM owed WHERE id=?", (o["id"],))
    return {"grams": o["grams"] if spool is not None else 0.0}


# ---- slots

@either
def in_slots(printer: str) -> dict:
    """{slot: spool number} for the slots a person or a Bambu tag has confirmed."""
    with db() as c:
        return {r["slot"]: r["spool_id"] for r in c.execute("SELECT slot, spool_id FROM slots WHERE printer=? AND sure=1", (printer,))}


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


def _put(c, printer, s: dict, spool_id: int, guess: bool = False) -> float:
    """This spool is in this slot now. Whatever was there has come out. Gives the grams it owed to earlier prints."""
    here = c.execute("SELECT * FROM slots WHERE printer=? AND slot=?", (printer, s["slot"])).fetchone()
    if here and here["spool_id"] == spool_id:
        c.execute("UPDATE slots SET signature=?, sure=1 WHERE spool_id=?", (ams.signature(s), spool_id))
        if not guess:
            c.execute("UPDATE spools SET guess_at=NULL WHERE id=?", (spool_id,))
        return _settle(c, printer, s["slot"], spool_id)
    if here:
        old = _row(c, here["spool_id"])
        if old["guess_at"] is not None and not guess:
            _was_wrong(c, old, spool_id)
        else:
            _leave(c, here, s["label"])
    if there := c.execute("SELECT * FROM slots WHERE spool_id=?", (spool_id,)).fetchone():
        _part(c, there["printer"], there["slot"])
        c.execute("DELETE FROM slots WHERE spool_id=?", (spool_id,))
    now = time.time()
    c.execute("INSERT INTO slots VALUES(?,?,?,?,1)", (printer, s["slot"], spool_id, ams.signature(s)))
    c.execute("UPDATE spools SET opened=COALESCE(opened,?), out_at=NULL, out_of=NULL, guess_at=? WHERE id=?", (now, now if guess else None, spool_id))
    _log(c, spool_id, "placed", note=f"{printer}, {s['label']}", at=now)
    c.execute("DELETE FROM meta WHERE k=?", (f"ask:{printer}:{s['slot']}",))
    return _settle(c, printer, s["slot"], spool_id)


def _leave(c, h, label):
    """A spool came out of its slot: remember how much was left and where it was."""
    _part(c, h["printer"], h["slot"])
    c.execute("DELETE FROM slots WHERE spool_id=?", (h["spool_id"],))
    c.execute("UPDATE spools SET out_at=?, out_of=?, guess_at=NULL WHERE id=?",
              (time.time(), json.dumps([h["printer"], h["slot"], h["signature"]]), h["spool_id"]))
    _log(c, h["spool_id"], "taken out", _left(_row(c, h["spool_id"])), note=f"{h['printer']}, {label}")


def _let_go(c, spool_id):
    """A person says this spool is not in its slot. Until the slot has been empty, don't work out by ourselves what is in it."""
    if h := c.execute("SELECT * FROM slots WHERE spool_id=?", (spool_id,)).fetchone():
        _part(c, h["printer"], h["slot"])
        c.execute("DELETE FROM slots WHERE spool_id=?", (spool_id,))
        c.execute("INSERT OR REPLACE INTO meta VALUES(?,'1')", (f"ask:{h['printer']}:{h['slot']}",))
    return h


def _was_wrong(c, old, spool_id):
    """We had the wrong spool in a slot: the right one pays for what was printed since."""
    for e in c.execute("SELECT * FROM events WHERE spool_id=? AND kind='used' AND at>=? ORDER BY id", (old["id"], old["guess_at"])).fetchall():
        c.execute("DELETE FROM events WHERE id=?", (e["id"],))
        c.execute("UPDATE spools SET used_jobs=max(0,used_jobs-?) WHERE id=?", (e["grams"], old["id"]))
        _charge(c, spool_id, e["grams"], e["job"], e["note"])
    c.execute("DELETE FROM events WHERE spool_id=? AND kind='placed' AND at>=?", (old["id"], old["guess_at"]))
    c.execute("DELETE FROM slots WHERE spool_id=?", (old["id"],))
    c.execute("UPDATE spools SET opened=CASE WHEN opened=guess_at THEN NULL ELSE opened END, guess_at=NULL WHERE id=?", (old["id"],))


def _part(c, printer, slot):
    """A spool leaves in the middle of a print: it pays for the part it printed, the next one for the rest."""
    p = c.execute("SELECT * FROM prints WHERE printer=? AND state='running' AND usage IS NOT NULL", (printer,)).fetchone()
    h = c.execute("SELECT spool_id FROM slots WHERE printer=? AND slot=? AND sure=1", (printer, slot)).fetchone()
    if not p or not h:
        return
    paid = json.loads(p["charged"] or "{}")
    g = round(_totals(json.loads(p["usage"])).get(slot, 0) * p["pct"] / 100 - paid.get(slot, 0), 2)
    if g > 0 and _charge(c, h["spool_id"], g, f"{printer}/print {p['id']} at {p['pct']:g}%", p["title"]):
        c.execute("UPDATE prints SET charged=? WHERE id=?", (json.dumps({**paid, slot: round(paid.get(slot, 0) + g, 2)}), p["id"]))


def _fits(r, s) -> bool:
    """Could this be the spool the printer describes?"""
    return not r["uuid"] and same_kind(r["material"], s["material"]) and (not s["color"] or catalog.distance(r["color"], s["color"]) <= NEAR)


def _recognize(c, printer, s) -> int | None:
    """Which spool was just put in this slot, when the list leaves only one answer. None: a person has to say."""
    if c.execute("SELECT 1 FROM meta WHERE k=?", (f"ask:{printer}:{s['slot']}",)).fetchone():
        return None
    free = [r for r in c.execute("SELECT * FROM spools WHERE archived=0 AND uuid IS NULL AND id NOT IN (SELECT spool_id FROM slots WHERE sure=1) ORDER BY id") if _left(r) > 0]
    last = [printer, s["slot"], ams.signature(s)]
    order = lambda r: c.execute("SELECT max(id) m FROM events WHERE spool_id=? AND kind='taken out'", (r["id"],)).fetchone()["m"] or 0
    if back := max((r for r in free if r["out_of"] and json.loads(r["out_of"]) == last), key=order, default=None):
        # nearly empty, and there is another: then it was more likely replaced than put back
        return None if _left(back) < LOW_G and any(_kin(r) == _kin(back) and r["id"] != back["id"] for r in free) else back["id"]
    near = [r for r in free if s["color"] and _fits(r, s)]
    started = [r for r in near if r["opened"] is not None]
    if len({_kin(r) for r in near}) != 1 or len(started) > 1:
        return None
    return (started or near)[0]["id"]


@either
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
        owed = _put(c, printer, s, r["id"])
        out = {"spool": r["id"], "printer": printer, "slot": s["slot"], "label": s["label"], "owed": owed}
        if s["material"] and not same_kind(s["material"], r["material"]):
            out["warning"] = (f"the printer thinks {s['label']} holds {s['material']}, but this spool is {r['material']}. "
                              "Change the slot on the printer, or it will print at the wrong temperature.")
        elif not s["present"]:
            out["warning"] = f"the printer last saw {s['label']} empty; refresh once the spool is in"
    return out


@either
def take_out(ref, location=None) -> dict:
    to = _text(location, "location")
    with db() as c:
        r = _row(c, ref)
        h = _let_go(c, r["id"])
        c.execute("UPDATE spools SET out_at=?, guess_at=NULL WHERE id=?", (time.time() if h and location is None else None, r["id"]))
        if location is not None:
            c.execute("UPDATE spools SET spot=CASE WHEN location IS ? THEN spot ELSE NULL END, location=? WHERE id=?", (to, to, r["id"]))
        _log(c, r["id"], "taken out", _left(_row(c, r["id"])), note=to)
    return get(r["id"])


@either
def adopt(printer: str, slot: str, d: dict | None = None) -> dict:
    """Add the spool sitting in a slot, starting from what the printer already knows about it."""
    d = _known(d or {})
    with db() as c:
        s = _slot(c, printer, slot)
        if not s["present"]:
            raise ValueError(f"{s['label']} is empty")
        if c.execute("SELECT 1 FROM slots WHERE printer=? AND slot=? AND sure=1", (printer, s["slot"])).fetchone():
            raise ValueError(f"{s['label']} already has a spool")
        seen = {k: s[k] for k in ("material", "color", "more_colors", "bambu_id") if s[k]}
        if s["name"] and not d.get("line") and not d.get("brand"):
            seen["line"] = s["name"]
        if d.get("color"):
            seen.pop("more_colors", None)
        d = {**seen, **d}
        sid = _insert(c, d, d.get("left_g"))
        # an amount that isn't a full spool is what is there now, after the prints it was in
        c.execute("UPDATE spools SET weighed_at=CASE WHEN base_g=net_g THEN NULL ELSE ? END WHERE id=?", (time.time(), sid))
        _put(c, printer, s, sid)
        _learn(c, d.get("code"), sid)
    return get(sid)


@either
def sync(printer: str, report: dict) -> dict:
    """Take in a printer's report: recognize Bambu tags, count them down, notice what came out and work out what went in."""
    view = ams.slots(report)
    new, check = [], []
    with db() as c:
        held = {r["slot"]: r for r in c.execute("SELECT * FROM slots WHERE printer=? ORDER BY slot", (printer,)).fetchall()}
        was = c.execute("SELECT slots FROM printers WHERE name=?", (printer,)).fetchone()
        labels = {s["slot"]: s["label"] for s in (json.loads(was["slots"]) if was else [])}
        # a unit that is missing from the report is starting up or unplugged, not empty; a spool holder is only named while it is in use
        full, known = {s["slot"] for s in view if s["present"]}, {s["slot"] for s in view}
        empty = lambda slot: slot not in full and (slot in known or slot.startswith("ext:"))
        tags = {s["uuid"] for s in view if s["present"] and s["uuid"]}
        for h in held.values():
            if empty(h["slot"]) and _row(c, h["spool_id"])["uuid"] not in tags:         # a tag seen elsewhere only moved
                _leave(c, h, labels.get(h["slot"], h["slot"]))
        c.execute("INSERT OR REPLACE INTO printers VALUES(?,?,?)", (printer, time.time(), json.dumps(view)))
        for o in c.execute("SELECT * FROM owed WHERE printer=? AND gone=0", (printer,)).fetchall():
            if empty(o["slot"]):
                c.execute("UPDATE owed SET gone=1 WHERE id=?", (o["id"],))
        ask = f"ask:{printer}:"
        for m in c.execute("SELECT k FROM meta WHERE substr(k,1,?)=?", (len(ask), ask)).fetchall():
            if empty(m["k"][len(ask):]):
                c.execute("DELETE FROM meta WHERE k=?", (m["k"],))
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
                    hit = catalog.nearest("Bambu Lab", s["name"], s["color"]) or catalog.line("Bambu Lab", s["name"]) or {}
                    sid = _insert(c, {"material": s["material"] or "UNKNOWN", "color": s["color"] or "#808080",
                                      "brand": "Bambu Lab", "line": s["name"], "name": hit.get("name"), "finish": hit.get("finish"),
                                      "more_colors": s["more_colors"], "bambu_id": s["bambu_id"],
                                      "net_g": s["net_g"]}, left, s["uuid"], left)
                    new.append(sid)
                _put(c, printer, s, sid)
                continue
            if h and h["sure"]:
                if h["signature"] == ams.signature(s):
                    continue
                if _fits(_row(c, h["spool_id"]), s):         # someone only set the slot more exactly
                    c.execute("UPDATE slots SET signature=? WHERE spool_id=?", (ams.signature(s), h["spool_id"]))
                    continue
            if sid := _recognize(c, printer, s):
                _put(c, printer, s, sid, guess=True)
                continue
            if h and h["sure"]:
                c.execute("UPDATE slots SET sure=0 WHERE printer=? AND slot=?", (printer, s["slot"]))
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

@either
def meta(k: str, v: str | None = None) -> str | None:
    with db() as c:
        if v is not None:
            c.execute("INSERT OR REPLACE INTO meta VALUES(?,?)", (k, v))
        r = c.execute("SELECT v FROM meta WHERE k=?", (k,)).fetchone()
    return r["v"] if r else None
