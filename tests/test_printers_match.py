"""Reading a printer's reports in Rust (rust/printers) must give exactly what the Python version gives. Both get the same random reports."""
import copy
import json
import os
import random
import sys

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from studio3d import native, rust  # noqa: E402
from studio3d.bambu import discover, state  # noqa: E402

pytestmark = pytest.mark.skipif(not (rust.on() and native.has("Connection")), reason="the Rust part is not built")
SEEDS = int(os.environ.get("PRINTER_SEEDS", "3000"))
CODES = {"2A00210000020012": "Slot 2 feeding failed. Please scan the QR code to view the wiki.", "2A018006": "The  spool is stuck.\nTap \"Continue\".",
         "0500050000010007": "For details, scan the QR code on the screen.", "05004003": ""}


def ask(name, **a):
    kind, answer = native.module().run(json.dumps(rust.places()), name, json.dumps(a))
    assert not kind, answer
    return json.loads(answer)


def same(a, b):
    """Also the order of the keys: the text is built from it."""
    a, b = json.dumps(a), json.dumps(b)
    assert json.loads(a) == json.loads(b)
    assert a == b


def num(r, lo, hi):
    """A number the ways printers send them."""
    n = r.randint(lo, hi)
    return r.choice([n, n, str(n), str(n), None, "", "odd", " 7 ", 12.5, "12.5", True])


def tray(r, i):
    t = {"id": r.choice([str(i), i]), "tray_type": r.choice(["PLA", "PETG", "", None]), "tray_sub_brands": r.choice(["PLA Basic", ""]),
         "tray_color": r.choice(["FFFFFFFF", "042F56FF", "", None, "ab"]), "tag_uid": r.choice(["0" * 16, "A1B2", "", None]), "remain": num(r, -1, 100),
         "tray_weight": num(r, -1, 1000), "tray_info_idx": r.choice(["GFL99", ""]), "state": r.randint(0, 11)}
    keep = r.choice([.3, .9, 1])
    return {k: v for k, v in t.items() if k == "id" or r.random() < keep}


def unit(r, n):
    kind = r.randint(0, 8)
    u = {"id": r.choice([str, int])({4: 128 + n, 6: 32}.get(kind, n)), "tray": [tray(r, i) for i in range(r.choice([1, 4, 9]))], "humidity_raw": num(r, 0, 90),
         "temp": r.choice(["25.5", 31, "", None]), "dry_time": num(r, 0, 700)}
    if r.random() < .8:
        u["info"] = r.choice([hex(kind | r.randint(0, 99) << 4)[2:].upper(), hex(kind), "x"])
    if kind == 6 or r.random() < .1:
        u["zone_info"] = [{"zone_id": z, "zone_slots": s, "humidity_raw": num(r, 0, 90), "dry_time": num(r, 0, 700)} for z, s in enumerate(([0, 4, 1], [5, "7"], []))]
    return u


def report(r):
    p = {"gcode_state": r.choice(["IDLE", "PREPARE", "SLICING", "RUNNING", "PAUSE", "FINISH", "FAILED", "running", "ODD", "", None]),
         "mc_percent": num(r, 0, 100), "mc_remaining_time": num(r, 0, 2000), "layer_num": num(r, 0, 300), "total_layer_num": num(r, 0, 300),
         "subtask_name": r.choice(["thing", "", "Été 日本", None]), "gcode_file": r.choice(["/a.3mf", ""]), "spd_lvl": num(r, 0, 5),
         "nozzle_diameter": r.choice(["0.4", 0.6, "", None]), "wifi_signal": "-50dBm", "nozzle_temper": r.choice([25.0, 219.5, 220.5, "30", None]),
         "nozzle_target_temper": r.choice([0, 0.0, 220, None]), "bed_temper": r.choice([24.96, "60"]), "bed_target_temper": num(r, 0, 100),
         "chamber_temper": r.choice([5, 31.5, None]), "print_error": r.choice([0, 0, 0x2A018006, 0x05004003, "83902467", None]),
         "hms": [{"attr": r.choice([0x2A002100, 0x05000500, num(r, 0, 9)]), "code": r.choice([0x00020012, 0x00010007, 0x00090001, num(r, 0, 9)])}
                 for _ in range(r.randint(0, 2))],
         "lights_report": [{"node": n, "mode": m} for n, m in r.choice([[], [("work_light", "x"), ("chamber_light", "on")], [("chamber_light", "off")]])],
         "sdcard": r.choice([True, False, "HAS_SDCARD_NORMAL", None]), "home_flag": r.choice([0x100, 0x300, 0x200, -1066965872, "768"]),
         "fun": r.choice(["3EC1AFFF9CFF", "41AFF0000", "", "x"]), "fun2": r.choice(["19F833B7F", "2", ""]),
         "ipcam": r.choice([{"rtsp_url": "disable"}, {"rtsp_url": "rtsps://x"}, {}]), "xcam": r.choice([{"buildplate_marker_detector": True}, {}]),
         "vt_tray": tray(r, 254), "vir_slot": [tray(r, 255)] * r.randint(0, 1),
         "ams": {"tray_now": num(r, 0, 255), "tray_exist_bits": r.choice([hex(r.getrandbits(44))[2:], "", "0x1F", None]),
                 "ams": [unit(r, n) for n in range(r.randint(0, 3))]}}
    e = r.randint(0, 1)
    p["device"] = {"extruder": {"state": e << 4 | 1, "info": [{"id": i, "temp": num(r, 0, 1 << 25), "snow": r.choice([0x2005, 0xFF, 0xFEFF, 0x8000, None])}
                                                              for i in range(r.randint(0, 2))]},
                   "nozzle": {"info": [{"id": r.choice([0, 16, 19, "20", None]), "diameter": r.choice(["0.4", 0.6, 0, "x"])} for _ in range(3)]}}
    if r.random() < .5:
        p["device"] |= {"bed": {"info": {"temp": num(r, 0, 1 << 25)}}, "ctc": {"info": {"temp": num(r, 0, 1 << 25)}}}
    keep = r.choice([.2, .8, 1])
    return {k: v for k, v in p.items() if r.random() < keep}


def test_random_reports_read_the_same(tmp_path, monkeypatch):
    (tmp_path / "hms").mkdir()
    (tmp_path / "hms" / "hms_en_32X.json").write_text(json.dumps({"data": {k: {"en": [{"ecode": c, "intro": t} for c, t in CODES.items() if (len(c) > 8) == (k == "device_hms")]}
                                                                           for k in ("device_hms", "device_error")}}))
    monkeypatch.setenv("STUDIO3D_BBL_PROFILES", str(tmp_path / "profiles" / "BBL"))
    for seed in range(SEEDS):
        r, raw = random.Random(seed), {}
        try:
            for _ in range(3):
                new = report(r)
                both = state.merge(copy.deepcopy(raw), new)
                same(ask("state.merge", old=raw, new=new), both)
                raw, serial = both, r.choice(["32X0000", "0390000", "ab", "", None])
                s = state.summary(raw, serial)
                same(ask("state.summary", p=raw, serial=serial), s)
                assert ask("state.describe_filaments", s=s) == state.describe_filaments(s)
                for f in s["filaments"]:
                    same(ask("state.print_slot", f=f), state.print_slot(f))
        except Exception as e:
            raise AssertionError(f"seed {seed}: {e}") from e


def test_random_announcements_read_the_same():
    keys = ["NT", "ST", "USN", "Location", "DevModel.bambu.com", "DevName.bambu.com", "DevConnect.bambu.com", "x"]
    values = ["urn:bambulab-com:device:3dprinter:1", "upnp:rootdevice", "32X123", "039ABC", "N10", "N2S", "C11", "", "Büro: 2", "cloud", "lan"]
    for seed in range(SEEDS):
        r = random.Random(seed)
        lines = ["NOTIFY * HTTP/1.1", *(f"{r.choice([str, str.lower])(k)}:{r.choice(['', ' '])}{r.choice(values)}" for k in r.sample(keys, r.randint(3, 8)))]
        if r.random() < .7:
            lines += ["NT: " + values[0], "USN: 32X123"]
        data = r.choice(["\r\n", "\n"]).join(lines)
        same(ask("discover.parse", data=data, sender="10.0.0.5"), discover.parse(data.encode(), "10.0.0.5"))
