"""Reading a printer's reports in Rust (rust/printers) must give exactly what the Python version gives. Both get the same random reports."""
import copy
import json
import os
import random
import sys
import time
import zipfile

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from studio3d import native, rust  # noqa: E402
from studio3d.bambu import discover, state  # noqa: E402
from studio3d.easy import printer  # noqa: E402
from test_bambu import FakePrinter, save  # noqa: E402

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


# ---- controls and print requests, on two connections to one simulated printer

COLORS = ["#ffffff", "#000000", "#042f56", "#fafafa", "#ff0000", "", None]


def machine(r):
    """A report a printer could send."""
    kind = r.choice([1, 3, 6, 6, 4, 2])
    uid = {4: 128, 6: 32}.get(kind, 0)
    n = {4: 1, 6: 9}.get(kind, 4)
    trays = [{"id": str(i), "tray_type": r.choice(["PLA", "PETG", "PETG", "ABS", ""]), "tray_color": r.choice(["FFFFFFFF", "042F56FF", "000000FF", "FF0000FF", ""]),
              "tag_uid": "0" * 16, "tray_info_idx": r.choice(["GFL99", "GFG99", ""]), "tray_sub_brands": "", "remain": 0} for i in range(n)]
    zones = [{"zone_id": 0, "zone_slots": [0, 1, 2, 3, 4, 6, 8]}, {"zone_id": 1, "zone_slots": [5, 7]}] if kind == 6 else []
    now = r.choice([255, 0, 1, 254])
    return {"gcode_state": r.choice(["IDLE"] * 5 + ["FINISH", "RUNNING", "RUNNING", "PAUSE"]), "subtask_name": "thing", "nozzle_diameter": r.choice(["0.4"] * 9 + ["0.6"]),
            "hms": r.choice([[]] * 6 + [[{"attr": 0x05000500, "code": 0x00010007}]]), "print_error": 0, "sdcard": r.choice([True] * 6 + [False]), "home_flag": r.choice([256] * 6 + [0x300]),
            "fun": r.choice([hex(r.getrandbits(8) << 32)[2:]] * 9 + ["20000000"]), "fun2": r.choice(["0", "0", "1"]),
            "ams": {"tray_now": str(now), "tray_exist_bits": hex(r.getrandbits(9) | r.getrandbits(9) << 16 | r.getrandbits(9) << 28)[2:],
                    "ams": [{"id": str(uid), "info": hex(kind)[2:], "tray": trays, "zone_info": zones}]},
            "vt_tray": {"id": "254", "tray_type": r.choice(["", "", "PETG", "PLA"]), "tray_color": "112233FF", "tag_uid": "0"},
            "device": {"airduct": r.choice([{}, {"modeCur": 0}]), "extruder": r.choice([{}, {"state": r.choice([0, 1, 0x11]), "info": []}]),
                       "nozzle": {"info": [{"id": 16 + i, "diameter": r.choice(["0.4"] * 5 + ["0.6"])} for i in range(9)]}}}


def deed(r, uid):
    """Something to ask, as a function of the job folder."""
    unit, slot = r.choice([uid, uid, 254, 5]), r.randint(0, 8)
    control = ("control", r.choice([("pause", None), ("resume", None), ("cancel", None), ("speed", r.choice([*state.SPEEDS.values(), "warp", None])), ("light", r.choice(["on", "off", True])),
                                    ("dry", r.choice(["PETG", "stop", "PLA"])), ("gcode", "G28")]))
    move = {"axis": r.choice(["X", "Y", "Z", "E"]), "mm": r.choice([1, -1, 10, -10, 5, 1.0])}
    hands = ("hands_on", r.choice([("nozzle", r.choice([0, 200, 220.7, 300, 301, -1, True, "200", None])), ("bed", r.choice([0, 60, 100, 110, 121])), ("home", None), ("move", move), ("move", None),
                                   ("fan", {"fan": r.choice(["part", "side", "chamber", "x"]), "percent": r.choice([0, 25, 35, 50, 99.5, 100, 101, True, None])}), ("fan", None),
                                   ("load", [unit, slot]), ("load", None), ("unload", None), ("calibrate", None), ("melt", 1)]))
    slot_ = ("set_filament", (unit, slot, r.choice(["pla", "PETG", "ABS"]), r.choice(["#aabbcc", "AABBCC", "red", "##aabbc"])))
    return r.choice([control, control, hands, hands, slot_, ("request_start", None), ("request_start", None), ("request_start", None)])


def make(r, folder, model, uid):
    os.makedirs(folder)
    material, several = r.choice(["PLA", "PETG", "PETG"]), r.random() < .6
    plan = {"printer": r.choice([model.upper()] * 9 + ["A1" if model == "h3c" else "H3C"]), "material": material, "tuned_for": r.choice([None, "SUNLU PETG", "Generic PETG"]), "name": r.choice(["model", "Été"])}
    spot = lambda: r.choice([[uid, r.randint(0, 8)], [254, 0]])  # noqa: E731
    slot, slots = r.choice([None, spot(), [str(uid), "1"]]), None
    if several:
        ids = sorted(r.sample(range(1, 5), r.randint(1, 3)))
        plan |= {"filaments_in_file": 4, "colors": [{"filament": i, "color": r.choice(COLORS), "material": material, "slot": r.choice([None, None, spot()]), "tuned_for": r.choice([None, "SUNLU PETG"])} for i in ids]}
        slots = r.choice([None, None, {str(r.choice([*ids, *ids, 9])): spot() for _ in range(2)}])
    with open(os.path.join(folder, "plan.json"), "w") as f:
        json.dump(plan, f)
    if r.random() < .95:
        used = "".join(f'<filament id="{i}" type="{material}" used_g="{r.choice(["2", "5.25", ""])}"/>' for i in range(1, 5))
        with zipfile.ZipFile(os.path.join(folder, "print.gcode.3mf"), "w") as z:
            z.writestr(zipfile.ZipInfo("Metadata/slice_info.config"), r.choice([f'<config><plate><metadata key="index" value="1"/>{used}</plate></config>'] * 6 + ["<config/>", "<!DOCTYPE x><config/>"]))
    return slot, slots


def outcome(fn):
    try:
        return "ok", json.loads(json.dumps(fn()))
    except Exception as e:  # noqa: BLE001  (the kind and the words must be the same)
        return type(e).__name__, str(e)


def test_random_controls_and_requests_do_the_same(tmp_path, monkeypatch):
    from studio3d.spools import store
    fake = FakePrinter(tmp_path, serial="32XTESTCAMERA01")
    ways, last, done = ("0", "1"), [0, 0], set()
    try:
        for seed in range(int(os.environ.get("DEED_SEEDS", "1500"))):
            r = random.Random(seed)
            model, report = r.choice(["h3c", "h3c", "a1"]), machine(r)
            save(fake, "Big", model=model, serial="32XTESTCAMERA01", allow_start=r.random() < .95)
            fake.report = report                            # also for a connection that is opened again in between
            links = []
            for n, way in enumerate(ways):
                monkeypatch.setenv("STUDIO3D_RUST", way)
                links.append(printer.link("Big"))
                last[n] = links[n].version
            assert [type(x).__name__ for x in links] == ["Link", "RustLink"]
            fake.push({"command": "push_status", **report})
            for n, link in enumerate(links):
                assert link.wait_change(last[n], 5) != last[n], seed
            uid = int(report["ams"]["ams"][0]["id"])
            name, args = deed(r, uid)
            state_of_r, got = r.getstate(), []
            for way in ways:
                monkeypatch.setenv("STUDIO3D_RUST", way)
                r.setstate(state_of_r)
                fake.got.clear(), fake.files.clear()
                folder = str(tmp_path / way / f"job-{seed}")
                said = []
                if name != "request_start":
                    said.append(outcome(lambda: getattr(printer, name)("Big", *args)))
                else:
                    slot, slots = make(r, folder, model, uid)
                    said.append(outcome(lambda: printer.request_start("Big", folder, slot, slots)))
                    ticket = said[0][1].pop("ticket") if said[0][0] == "ok" else "none"
                    said.append(outcome(lambda: printer.waiting(folder)))
                    if said[1][1]:
                        assert said[1][1].pop("ticket") == ticket
                    said.append(outcome(lambda: printer.start(folder)))
                    said.append(outcome(lambda: printer.approve(folder, r.choice([ticket, ticket, ticket, "x"]))))
                    said.append(outcome(lambda: printer.start(folder)))
                    said.append(os.path.exists(os.path.join(folder, "ticket.json")))
                    if said[4][0] == "ok":
                        with store.db() as c:
                            said.append([(*x[:3], json.loads(x[3])) for x in c.execute("SELECT printer, title, state, usage FROM prints")])
                for file in ("sending.json", "cooling.json"):           # what a restart would find
                    path = os.path.join(printer.config_dir(), file)
                    kept = json.load(open(path)) if os.path.exists(path) else {}
                    said.append({k: sorted(v) for k, v in kept.items()})
                orders = [{k: v for k, v in g.items() if k not in ("sequence_id", "project_id", "task_id", "subtask_id")} for g in fake.got]
                got.append([said, orders, [(k, len(v)) for k, v in fake.files.items()]])
                done.add((name, args[0] if name in ("control", "hands_on") else "", said[0][0] if name != "request_start" else said[4][0]))
                printer.hold(False)
            for a, b in zip(*(["\n".join(map(json.dumps, [*g[0], *g[1], g[2]])).split("\n") for g in got]), strict=True):
                assert a == b, f"seed {seed}: {name} {args}"
            printer.unfinished()
        # it must have tried the things that matter, not only refusals
        assert {("request_start", "", "ok"), ("control", "pause", "ok"), ("hands_on", "nozzle", "ok"), ("set_filament", "", "ok")} <= done
    finally:
        for way in ways:
            monkeypatch.setenv("STUDIO3D_RUST", way)
            printer.close_all()
        while printer._cooling:
            printer._cooling.popitem()[1].cancel()
        printer._sent = 0.0
        fake.close()
