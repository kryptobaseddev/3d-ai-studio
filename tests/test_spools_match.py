"""The Rust filament records (rust/spools) must answer exactly as the Python ones do, and leave the same file behind."""
import json
import os
import random
import sqlite3
import sys
import time

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from studio3d import rust  # noqa: E402
from studio3d.spools import ams, api, catalog, store, tags, track  # noqa: E402
from test_spools import U1, U2, a1, bambu, h3c, tray  # noqa: E402

pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
REFUSED = (ValueError, KeyError, RuntimeError, FileNotFoundError)


class Both:
    """The same calls to each version, each with its own file."""

    def __init__(self, folder, monkeypatch):
        self.set, self.files = monkeypatch.setenv, {w: str(folder / f"{w}.db") for w in ("python", "rust")}
        self.crashed = 0

    def one(self, which, fn, *a):
        self.set("STUDIO3D_RUST", "0" if which == "python" else "1")
        self.set("STUDIO3D_SPOOLS_DB", self.files[which])
        assert rust.on() == (which == "rust")
        try:
            return "ok", json.loads(json.dumps(fn(*a)))
        except REFUSED as e:
            return "no", str(e)
        except Exception as e:            # noqa: BLE001  Python tripped over nonsense; the app shows "Something went wrong"
            return "crash", repr(e)

    def same(self, fn, *a):
        p, r = self.one("python", fn, *a), self.one("rust", fn, *a)
        self.share_keys()
        if p[0] == "crash":
            self.crashed += 1
            assert r[0] != "ok", (a, p, r)            # Rust refuses it too, mostly in plain words
            return None
        assert steady(p) == steady(r), a
        return p[1] if p[0] == "ok" else None

    def share_keys(self):
        """Each version made its own random keys for new spools. Give both the same, so later answers can be compared."""
        if not all(map(os.path.exists, self.files.values())):
            return
        with sqlite3.connect(self.files["rust"]) as c:
            c.execute("ATTACH ? AS p", (self.files["python"],))
            c.execute("UPDATE spools SET key=(SELECT key FROM p.spools x WHERE x.id=spools.id) WHERE key NOT IN (SELECT key FROM p.spools)")
        c.close()

    def files_match(self):
        def dump(f):
            c = sqlite3.connect(f)
            c.row_factory = sqlite3.Row
            out = {t: [dict(r) for r in c.execute(f"SELECT * FROM {t} ORDER BY rowid")] for t in ("spools", "events", "slots", "printers", "prints", "meta", "codes", "owed")}
            layout = [tuple(r) for r in c.execute("SELECT type, name, sql FROM sqlite_master ORDER BY name")]
            c.close()
            return steady(out), layout
        assert dump(self.files["python"]) == dump(self.files["rust"])


TIMES = {"at", "seen", "created", "dried_at", "weighed_at", "opened", "out_at", "guess_at"}
DATA = {"slots", "usage", "what", "label", "v", "out_of", "charged"}


def steady(x):
    """Without what differs from one moment to the next: the clock and the random keys. Kept JSON is compared as data."""
    if isinstance(x, dict):
        return {k: bool(v) if k in TIMES else len(v) if k == "key" else
                steady(json.loads(v)) if k in DATA and isinstance(v, str) and v[:1] in ("[", "{") else steady(v) for k, v in x.items()}
    if isinstance(x, (list, tuple)):
        return [steady(v) for v in x]
    return (type(x).__name__, x)                      # 1 and 1.0 are not the same answer


@pytest.fixture
def both(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path))
    return Both(tmp_path, monkeypatch)


ODD = [None, "", " ", "x" * 81, "y" * 501, 0, 1, -1, 1.5, 2.25, True, False, "nan", "inf", " 12 ", "7", [], {}, "#fff", "#12ab9F", "é ü 名", "O'Brien",
       'say "hi"', "Grey PETG", ["#ff0000", "00ff00"], "#111111,#222222", [1, 2], {"a": 1}, 20000, 20001, "3", "PETG-CF", "PA6-CF"]
MATERIALS = ["PLA", "petg", "PETG-CF", "PLA+", "TPU-AMS", "ABS"]
LABELS = [None, {}, "", "{", "[1]", [1], {"nozzle": [{"speed": [50, 100], "c": [240, 230]}, {"c": ["200", 210.5]}, 3]}, {"bed_c": [60, 70]}, {"bed_c": 5},
          {"bed_c": [60, 700]}, {"dry": {"temp_c": 65, "hours": 8}}, {"dry": {"temp_c": 65.5}}, {"dry": 4}, {"nozzle": 4}, {"nozzle": [{"c": [20, 30]}]},
          '{"bed_c": [55, 45]}', {"dry": {"temp_c": 60, "hours": 100}}, {"nozzle": [{"c": [200, 210], "speed": [0, 5]}]}]


def reports(r):
    """What a printer may say, sensible and not."""
    def t(i):
        return r.choice([lambda: bambu(i, r.choice([0, 340, 335, 500, 900]), r.choice([U1, U2])),
                         lambda: tray(i, r.choice(["PLA", "PETG", "PA6-CF", ""]), r.choice(["FFFFFFFF", "000080FF", "76D9F4FF", "00000000", "zz", "123456"]),
                                      cols=r.choice([None, ["FFFFFFFF", "000000FF", "112233FF"]]), state=r.choice([None, 3, 10, 11, "11"])),
                         lambda: tray(i, "PLA", "E24585FF", U2, tray_sub_brands=r.choice(["PLA Basic", "PLA Palette", "PLA Unheard Of", ""]),
                                      remain=r.choice([-1, 40, 101, "55", None]), tray_weight=r.choice(["1000", "0", 750, None, "x"]))])()
    spots = r.sample(range(9), r.randint(0, 5))
    few = [i % 4 for i in spots]
    return r.choice([h3c({i: t(i) for i in spots}, [tray(r.choice([248, 254, 255]), r.choice(["TPU", ""]), "FF0000FF")] * r.randint(0, 2)),
                     a1({i: t(i) for i in few}, r.choice(["0", "1", "f", "zz", None])),
                     {"ams": {"ams": [{"id": u, "humidity_raw": "33", "tray": [t(0), t(1)]} for u in r.sample([0, 1, 7, 27, 128, "3", "x"], 3)]}},
                     {"gcode_state": "IDLE"}, {"ams": 4, "vir_slot": "no"}, {"vt_tray": tray(254, "PLA", "FFFFFFFF")}])


def step(r, both):
    odd = lambda *good: r.choice(ODD) if r.random() < 0.12 else r.choice(good)                       # noqa: E731
    some = lambda **k: {n: v for n, v in k.items() if r.random() < 0.5}                              # noqa: E731
    b = r.choice(BRANDS)
    x = r.choice(b["lines"])
    c = r.choice(x["colors"])
    what = {"material": odd(*MATERIALS), "color": odd("#1a2b3c", "FFFFFF"), **some(
        brand=odd(b["brand"], b["brand"].lower(), "Prusament"), line=odd(x["line"], x["line"].upper(), "Nothing"), name=odd(c["name"], "My own"),
        code=odd(*CODES), label=r.choice(LABELS), net_g=odd(1000, "750", 250.0), left_g=odd(500, "33.3", None, ""), empty_g=odd(180, 201.5, None),
        more_colors=odd([], ["#00ff00"], "#00ff00,#0000ff"), finish=odd("matte", "Silk", None), count=odd(1, 2, "3"), location=odd("Shelf", "Dry box"),
        notes=odd("hello", None), bambu_id=odd("GFA00", None), spot=odd("Top", None))}
    if r.random() < 0.3:
        what = {k: v for k, v in what.items() if k not in ("material", "color")}
    spool, printer, slot = odd(1, 2, "3", 4, 5, 99), odd("H3C", "A1"), odd("32:0", "Slot 1", "0:0", "0:1", "Slot 2", "ext:254", "32:5")
    said = {"weigh": some(scale_g=odd(500, 100, "300"), left_g=odd(400, 10)), "use": {"grams": odd(12, 5.55, "3"), **some(job=odd("a", "b"), note=odd("n"))},
            "take-out": some(location=odd("Shelf", None)), "tag": {}, "dried": {}, "archive": {}, "restore": {}, "get": {}, "update": {**what, **some(all=odd(True, False))},
            "remove": {}, "count": some(sealed=odd(0, 1, 3, "2"), location=odd("Shelf", None))}
    act = r.choice(list(said))
    pick = r.random()
    if pick < 0.17:
        return both.same(api.run, "add", what)
    if pick < 0.30:
        rep = reports(r)
        both.same(ams.slots, rep)
        return both.same(store.sync, printer, rep)
    if pick < 0.36:
        return both.same(api.run, "adopt", {"printer": printer, "slot": slot, **what})
    if pick < 0.44:
        return both.same(api.run, "place", {"spool": spool, "printer": printer, "slot": slot})
    if pick < 0.50:
        return both.same(api.run, "find", {"code": odd(*CODES)})
    if pick < 0.54:
        return both.same(api.run, "place-names", some(name=odd("Shelf", "Dry box", "New"), new=odd("New", "shelf", "Attic")))
    if pick < 0.58:
        return both.same(api.run, "address", {"address": odd("http://my-mac.local:8765/", "https://[::1]", "http://localhost", "ftp://x", "http://a/b", "HTTP://Pi", None)})
    if pick < 0.62:
        return both.same(track.expect, "H3C", r.choice(["hook", "tag"]), r.choice([[{"slot": "32:0", "grams": 40}], [{"slot": "32:0", "grams": 4.5}, {"slot": "32:1", "grams": 9}], []]))
    if pick < 0.74:
        rep = {"gcode_state": r.choice(["RUNNING", "FINISH", "FAILED", "PREPARE", "IDLE", "PAUSE", "", None]), "subtask_name": r.choice(["hook", "tag", None]),
               "gcode_file": r.choice(["f.gcode", None]), "mc_percent": r.choice([0, 25, "50", 100, 140, None, "x"])}
        return both.same(track.observe, "H3C", rep, r.choice([[], ["32:0"], ["32:1", "32:0"]]))
    if pick < 0.78:
        for q in both.same(track.questions) or []:
            both.same(track.answer, q["print"], r.choice([None, {str(q["spools"][0]): odd(12, 0)}]))
        for o in (both.same(store.overview) or {}).get("unclaimed", []):
            both.same(api.run, "claim", {"owed": o["id"], **some(spool=odd(*(o["maybe"] or [1])))})
        return both.same(track.answer, 999, None)
    if pick < 0.82:
        return both.same(store.use_slots, "H3C", odd("j1", "j2"), [{"slot": r.choice(["32:0", "32:1", "0:0"]), "grams": odd(5, 7.77)} for _ in range(3)], r.choice([1, 0.5, 0.333, 2]))
    if pick < 0.86:
        return both.same(store.overview, odd(None, "pla"), odd(None, 400), r.random() < 0.3)
    return both.same(api.run, act, {"spool": spool, **said[act]})


BRANDS = catalog.public()["brands"]
CODES = ["18200", "6933582319984", "06933582319984", "6933582315306", "1-2609-0918", "02860311Z", "1136 0408 z", "77770101Z", "77770202Z",
         "https://www.example.com/x", "http://a.local/s/0123456789k", "http://a.local/s/0123456789ak", "ab", "4711"]


@pytest.mark.parametrize("seed", range(int(os.environ.get("SPOOL_SEEDS", 12))))
def test_any_order_of_calls_gives_the_same_answers_and_the_same_file(both, seed):
    r = random.Random(seed)
    done = 0
    for _ in range(150):
        done += step(r, both) is not None
    both.same(store.overview)
    both.same(store.overview, None, None, True)
    both.same(store.in_slots, "H3C")
    both.files_match()
    assert done > 30 and both.crashed < 15         # most of it was real work, not refusals


def test_the_catalog_and_every_code_in_it(both):
    both.same(catalog.public)
    codes = {c for b in catalog.brands().values() for x in b["lines"].values() for col in x["colors"].values() for c in [*col["codes"], *(s + "0101Z" for s in col.get("stems", ()))]}
    assert len(codes) > 500
    for code in random.Random(1).sample(sorted(codes), 150):
        both.same(store.find, code)


def test_the_persons_own_catalog_is_read_and_a_broken_one_is_named(both, tmp_path):
    mine = tmp_path / "studio3d" / "filament-catalog.json"
    mine.parent.mkdir(exist_ok=True)
    mine.write_text(json.dumps({"brand": "sunlu", "lines": [{"line": "petg", "empty_g": 111, "colors": [{"name": "Mine", "hex": ["#010203", "#040506"], "codes": {"99887766": 500}},
                                                                                                     {"name": "Ceramic", "drop": True}]},
                                                            {"line": "Odd+Thing", "colors": [{"name": "Plain"}]}]}))
    both.same(catalog.public)
    assert both.same(store.find, "99887766")["found"][0]["net_g"] == 500
    mine.write_text("{")
    os.utime(mine, (1, 1))
    for which in ("python", "rust"):
        kind, why = both.one(which, catalog.public)
        assert kind == "no" and "filament-catalog.json is not valid JSON" in why


def test_color_codes_from_bambu_studio(both, tmp_path, monkeypatch):
    f = tmp_path / "BBL" / "filament"
    f.mkdir(parents=True)
    (f / "filaments_color_codes.json").write_text(json.dumps({"data": [
        {"fila_color_code": "90001", "fila_color": ["#aabbccFF", "#112233FF"], "fila_type": "PLA Basic", "fila_color_name": {"en": "Two"}, "fila_id": "GFA00"},
        {"fila_color_code": "90002", "fila_color": ["AABBCC"], "fila_type": "PEEK Super", "fila_color_name": None}, {"fila_color_code": "90003"}]}))
    monkeypatch.setenv("STUDIO3D_BBL_PROFILES", str(tmp_path / "BBL"))
    found = [len(both.same(store.find, c)["found"]) for c in ("90001", "90002", "90003", "90004")]
    assert found == [1, 1, 0, 0]
    both.same(store.add, {"code": "90001"})


def test_printing_advice_for_any_name(both):
    names = [(b["brand"], x["line"]) for b in BRANDS for x in b["lines"]]
    names += [("Bambu Lab", "PLA plus"), ("bambu", ""), ("SUNLU", "PLA+ 2.0"), ("SUNLU", "PLA Plus"), (None, None), ("ELEGOO", "Rapid  PETG!"), ("elegoo", None)]
    for brand, line in names:
        for m in ("PLA", "PETG", "ABS"):
            both.same(store.add, {"brand": brand, "line": line, "material": m, "color": "#123456"})


def test_an_old_file_is_carried_over_the_same(both):
    for f in both.files.values():
        c = sqlite3.connect(f)
        c.executescript(store.SCHEMA)
        row = "INSERT INTO spools(key,material,color,brand,name,more_colors,clear,net_g,base_g,created) VALUES(?,?,?,?,?,?,?,1000,1000,1)"
        for i, (color, brand, name, more, clear) in enumerate([("#000000", "Bambu Lab", "PLA Basic", None, 0), ("#112233", None, "Ocean", None, 1),
                                                                ("#112233", None, None, "#445566", 0), ("#808080", "sunlu", "petg", None, 0), ("#E24585", "Bambu Lab", "PLA Palette", None, 1)]):
            c.execute(row, (str(i), "PLA", color, brand, name, more, clear))
        usage = json.dumps([{"slot": "32:5", "grams": 67.1}, {"slot": "32:0", "grams": 5}])
        c.execute("INSERT INTO prints(printer,title,state,usage,slots,pct,at) VALUES('H3C','case','done',?,'[]',100,?)", (usage, time.time() - 60))
        c.execute("INSERT INTO prints(printer,title,state,usage,slots,pct,at) VALUES('H3C','old','done',?,'[]',100,1)", (usage,))
        c.execute("INSERT INTO slots VALUES('H3C','32:0',1,'x',1)")
        c.commit()
        c.close()
    assert [o["grams"] for o in both.same(store.overview)["unclaimed"]] == [5.0]         # another spool may have printed that one
    both.files_match()
    assert both.same(tags.link_base, None) is None


@pytest.mark.parametrize("seed", range(int(os.environ.get("SPOOL_SEEDS", 12))))
def test_a_printer_followed_for_a_while(both, seed):
    """Only sensible calls, so spools really move, are recognized, corrected and charged."""
    colors = ["FFFFFFFF", "000080FF", "111111FF"]
    r = random.Random(seed)
    inside, known = {}, []
    for _ in range(60):
        do = r.random()
        if do < 0.15 or not known:
            both.same(api.run, "add", {"material": "PETG", "brand": "SUNLU", "color": "#" + r.choice(colors)[:6], "count": r.randint(1, 3), "left_g": r.choice([None, 120, 600])})
        elif do < 0.5:
            i = r.choice([0, 1, 5])
            if i in inside and r.random() < 0.7:
                del inside[i]
            else:
                inside[i] = r.choice(colors)
            both.same(store.sync, "H3C", h3c({k: tray(k, "PETG", v) for k, v in inside.items()}))
        elif do < 0.6:
            both.same(track.expect, "H3C", "hook", [{"slot": "32:0", "grams": 40}, {"slot": "32:5", "grams": 7.5}])
            both.same(track.observe, "H3C", {"gcode_state": "RUNNING", "subtask_name": "hook", "mc_percent": 5}, ["32:0"])
        elif do < 0.75:
            both.same(track.observe, "H3C", {"gcode_state": r.choice(["RUNNING", "FINISH", "FAILED"]), "subtask_name": "hook", "mc_percent": r.choice([20, 55, 90])}, ["32:0"])
        elif do < 0.9 and inside:
            both.same(api.run, "place", {"spool": r.choice(known)["id"], "printer": "H3C", "slot": f"32:{r.choice(list(inside))}"})
        else:
            both.same(api.run, r.choice(["take-out", "archive", "remove"]), {"spool": r.choice(known)["id"]})
        known = both.same(store.overview)["spools"]
    both.files_match()
