"""The Rust print settings (rust/settings) must answer exactly as the Python ones do, and write the same files."""
import json
import os
import random
import sys

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "scripts"))
import print_tables  # noqa: E402

from studio3d import rust  # noqa: E402
from studio3d.easy import brands, options, settings  # noqa: E402
from studio3d.spools import store  # noqa: E402
from newer import older

STUDIO = settings.profiles_dir()
pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
studio = pytest.mark.skipif(not STUDIO, reason="needs Bambu Studio's own profiles")
REFUSED = (ValueError, KeyError, RuntimeError, FileNotFoundError)


def test_the_tables_rust_reads_are_up_to_date():
    with open(print_tables.PATH, encoding="utf-8") as f:
        assert f.read() == print_tables.tables(), "run scripts/print_tables.py"


@pytest.fixture
def both(tmp_path, monkeypatch):
    """Ask each version the same thing, each with its own settings folder. Returns the answer, or None when both refuse."""
    def one(which, fn, *a, **k):
        monkeypatch.setenv("STUDIO3D_RUST", "0" if which == "python" else "1")
        monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / which))
        try:
            return "ok", json.loads(json.dumps(fn(*a, **k)))
        except REFUSED as e:
            return "no", str(e)
        except Exception as e:                       # noqa: BLE001  Python tripped over nonsense
            return "crash", repr(e)

    def same(fn, *a, **k):
        p, r = one("python", fn, *a, **k), one("rust", fn, *a, **k)
        if p[0] == "crash" or p[0] == "no" and p[1].startswith(("could not convert", "[Errno")):       # Python's own words, not ours
            assert r[0] != "ok", (a, k, p, r)
            return None
        assert older(steady(p)) == older(steady(r)), (a, k)
        return p[1] if p[0] == "ok" else None
    same.one = one
    return same


def steady(x):
    """Without the clock."""
    if isinstance(x, dict):
        return {k: steady(v) for k, v in x.items() if k != "saved" or isinstance(v, list)}
    return [steady(v) for v in x] if isinstance(x, (list, tuple)) else x


PRINTERS = ["h3c", "a1"]
NAMES = [f"{x['brand']} {x['line']}" for x in brands.table()]
BRANDS = [None, "", "SUNLU", "ELEGOO", "Bambu", "Bambu Lab", "Bambu PLA Basic", "Bambu PLA Palette", "Bambu PETG HF", "Prusament", "sunlu petg", "ELEGOO PLA plus", "x, spool 9", *NAMES]


def test_every_goal_material_and_filament_builds_the_same(both):
    n = 0
    for printer in (*PRINTERS, "Bambu Lab H3C", "x1", None):
        for material in (*settings.MATERIALS, "pla", "TPU"):
            for goal in (*settings.GOALS, "nope") if printer in PRINTERS else ("everyday",):
                n += both(settings.build, printer, material, goal) is not None
    for printer in PRINTERS:
        for brand in BRANDS:
            for material in settings.MATERIALS:
                n += both(settings.build, printer, material, "everyday", brand) is not None
        both(settings.model_id, printer)
    assert n > 1000


ODD = ["", "abc", None, True, False, 0, 1, -1, 3.7, "50%", "0", "yes", "off", [], {}, 1e9, "nan", " 12 ", "0.123456789", "101%", "auto"]


def _change(r, s):
    """A change to one setting: usually sensible, sometimes not."""
    kind = r.choice(options.KINDS)
    key = r.choice(list(options.EASY[kind] or options.catalog()[kind]) if r.random() < 0.5 else list(options.catalog()[kind]))
    e = options.catalog()[kind][key]
    if r.random() < 0.15:
        v = r.choice(ODD)
    elif e["type"] == "yes_no":
        v = r.choice([True, False, "1", "0", "on", 1])
    elif e["type"] == "choice":
        v = r.choice(e["choices"] or ["x"])
    else:
        lo, hi = 0, 100
        if s:
            try:
                lo, hi = s.limits(kind, key)
            except TypeError:
                pass
        v = r.choice([lo, hi, lo - 1, hi + 1, round(r.uniform(lo, hi), 3), int((lo + hi) / 2), f"{int((lo + hi) / 2)}%", str(round(r.uniform(lo, hi), 1))])
    if r.random() < 0.03:
        kind = r.choice(["process", "filament", "nope"])
    return kind, key, v


@studio
@pytest.mark.parametrize("seed", range(int(os.environ.get("SETTINGS_SEEDS", 8))))
def test_any_change_is_checked_listed_and_built_the_same(both, seed, monkeypatch, tmp_path):
    r = random.Random(seed)
    who = r.choice(PRINTERS), r.choice(list(settings.MATERIALS)), r.choice(list(settings.GOALS)), r.choice([None, *r.sample(BRANDS, 3)])
    monkeypatch.setenv("STUDIO3D_RUST", "0")
    limits = options.Setup(*who)
    fine = {}
    for _ in range(60):
        kind, key, v = _change(r, limits)
        if both(lambda c: options.check(options.Setup(*who), c), {kind: {key: v}}) and r.random() < 0.5:
            fine.setdefault(kind, {})[key] = v
    assert fine
    got = both(lambda c: options.check(options.Setup(*who), c), fine)
    assert got["said"]
    preset = both(settings.build, *who, fine)
    assert preset["changed"] == got["changes"]
    for search, every, kind in (("", False, None), ("", True, None), ("Speed wall", False, None), ("support_", False, "process"), ("", False, "fins"), ("zzz", True, None)):
        both(lambda: options.listing(options.Setup(*who), fine, every, search, kind))
    both(lambda: options.listing(options.Setup(*who), None, False, "", "nope"))
    files = {}
    for w in ("python", "rust"):
        (tmp_path / "job" / w).mkdir(parents=True)
        files[w] = both.one(w, settings.write_slicer_profiles, who[0], preset, str(tmp_path / "job" / w))[1]
        files[w].update(enumerate(both.one(w, settings.write_filaments, who[0], [preset, preset], ["#FF0000", "#00FF00"], str(tmp_path / "job" / w))[1]))
    for k in ("machine", "process", "filament", 0, 1):
        a, b = (json.load(open(files[w][k], encoding="utf-8")) for w in ("python", "rust"))
        assert a == b, k


@studio
def test_saving_undoing_and_forgetting_leave_the_same_file(both, tmp_path):
    r = random.Random(3)
    for i in range(120):
        name = r.choice(["Vase", " a  b ", "O'Brien", "é ü", "", "x" * 70])
        do = r.random()
        if do < 0.5:
            both(options.save, name, r.choice(PRINTERS), r.choice(["PLA", "petg"]), r.choice(["everyday", "strong"]),
                 {"process": {"wall_loops": r.randint(1, 6)}}, r.choice([None, "", "SUNLU"]))
        else:
            both(r.choice([options.undo, options.recall, options.forget]), name) if do < 0.95 else both(options.saved)
    a, b = (json.loads((tmp_path / w / "studio3d" / "print-settings.json").read_text("utf-8")) for w in ("python", "rust"))
    assert a and steady(a) == steady(b)


def test_what_is_in_each_slot_is_named_the_same(both):
    spools = [{"brand": "SUNLU", "line": "PETG", "material": "PETG"}, {"brand": "Bambu Lab", "line": "PLA Palette", "material": "PLA"}, {"brand": "Acme", "material": "PLA"},
              {"brand": "Acme", "line": "Fancy", "material": "PLA", "label": {"nozzle": [{"speed": [50, 100], "c": [200, 210]}, {"c": [205, 230]}], "bed_c": [45, 50]}},
              {"material": "PETG"}, {"brand": "ELEGOO", "line": "Unheard Of", "material": "PLA", "bambu_id": "GFA00"},
              {"brand": "SUNLU", "line": "PETG", "material": "PETG", "label": {"nozzle": [{"speed": [100, 200], "c": [240, 260]}, {"speed": [50, 100], "c": [230, 240]}], "dry": {"temp_c": 60}}}]
    trays = [{"id": str(i), "tray_type": s["material"], "tray_color": "808080FF", "state": 3} for i, s in enumerate(spools)]
    raw = {"ams": {"ams": [{"id": str(u), "tray": [{**t, "id": str(i)} for i, t in enumerate(trays[u * 4:u * 4 + 4])]} for u in (0, 1)]}, "vt_tray": {"id": "254", "tray_type": "PLA"}}
    for w in ("python", "rust"):
        both.one(w, store.sync, "P", raw)
        for i, s in enumerate(spools):
            assert both.one(w, store.add, {"color": "#808080", **s})[0] == "ok"
            assert both.one(w, store.place, i + 1, "P", f"{i // 4}:{i % 4}")[0] == "ok"
    slots = [{"unit": u, "slot": i, "loaded": (u, i) != (1, 3), "material": trays[(u * 4 + i) % 7]["tray_type"], "filament_id": "GFA00"} for u in (0, 1) for i in range(4)]
    slots.append({"unit": 254, "slot": 0, "loaded": True, "material": "PLA", "filament_id": "GFA20"})
    for model in PRINTERS:
        named = both(brands.on_printer, "P", model, slots)
        for s in named:
            if s["filament"]:
                for m in ("PLA", "PETG"):
                    both(settings.build, model, m, "everyday", s["filament"])
