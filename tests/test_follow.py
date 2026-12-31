"""Following the printers while the app runs: the Rust version (rust/follow) against the Python one, and both against a simulated printer."""
import json
import os
import random
import threading
import time
import types

import pytest

from studio3d import journal, notices, rust
from studio3d.easy import printer
from studio3d.spools import store, track
from test_bambu import a1_report, fake, language, spool  # noqa: F401
from test_spools import bambu, h3c, tray


def until(ok, seconds=20):
    end = time.time() + seconds
    while not ok():
        assert time.time() < end, "waited too long"
        time.sleep(0.05)


@pytest.fixture
def said(monkeypatch):
    """What reached the activity log."""
    out = []
    monkeypatch.setattr(journal, "note", lambda code, printer=None, **f: out.append(
        (code, printer, {k: type(v).__name__ if isinstance(v, Exception) else v for k, v in f.items() if v is not None})))
    return out


def prints():
    with store.db() as c:
        return [(r["title"], r["state"], r["pct"]) for r in c.execute("SELECT * FROM prints ORDER BY id")]


def test_a_print_is_followed_from_start_to_end(fake, said, monkeypatch):  # noqa: F811
    """The real loop on the real connection. Reports are looked at every ten seconds, so this takes a while."""
    fake.report = {**a1_report(ams={"ams": [{"id": "0", "tray": [bambu(0, 340)]}]}), "gcode_state": "RUNNING", "subtask_name": "tag", "mc_percent": 40, "layer_num": 9}
    monkeypatch.setattr(notices, "AWAY", 0)
    stop = track.watch()
    try:
        until(lambda: len(said) >= 3)
        assert [c for c, *_ in said] == ["printer.connected", "prints.started", "prints.report"] and {p for _, p, _ in said} == {"Small"}
        until(lambda: prints() == [("tag", "running", 40)])
        until(lambda: [s["left_g"] for s in store.overview()["spools"]] == [340])
        assert printer.link("Small").raw["ams"]["ams"][0]["tray"][0]["remain_g"] == 340 and len(fake.logins) == 1          # one connection, shared
        fake.push({"command": "push_status", "gcode_state": "FINISH", "mc_percent": 100})
        until(lambda: prints() == [("tag", "done", 100)])
        until(lambda: "prints.finished" in [c for c, *_ in said])
        assert [(n["kind"], n["title"], n["printer"]) for n in notices.waiting()] == [("finished", "tag", "Small")]
    finally:
        stop.set()
    count = threading.active_count()
    until(lambda: threading.active_count() < count or rust.on())
    before = len(said)
    fake.push({"command": "push_status", "gcode_state": "RUNNING", "subtask_name": "lid", "mc_percent": 1})
    time.sleep(1.5)
    assert len(said) == before and len(prints()) == 1                              # stopped is stopped


def test_a_printer_that_goes_away_and_one_that_is_removed(fake, said, monkeypatch):  # noqa: F811
    fake.report = {**a1_report(), "gcode_state": "RUNNING", "subtask_name": "tag", "mc_percent": 40}
    monkeypatch.setattr(notices, "AWAY", 0)
    stop = track.watch()
    try:
        until(lambda: "Small" in notices._read()["more"])
        fake.close()
        for c in list(fake.clients):
            c.close()
        printer.close_all()
        until(lambda: "printer.lost" in [c for c, *_ in said], 40)
        until(lambda: [n["kind"] for n in notices.waiting()] == ["lost"])
        assert "127.0.0.1" not in json.dumps(said)
    finally:
        stop.set()


# ---- both versions, side by side

@pytest.fixture
def sides(tmp_path, monkeypatch, said):
    """Runs something in each language, each with files of its own."""
    if os.environ.get("STUDIO3D_RUST") == "0":
        pytest.skip("compares both, so once is enough")

    def run(what, *a):
        out = []
        for on in "01":
            home = tmp_path / f"side{on}"
            home.mkdir(exist_ok=True)
            monkeypatch.setenv("STUDIO3D_RUST", on)
            monkeypatch.setenv("STUDIO3D_CONFIG", str(home))
            monkeypatch.setenv("STUDIO3D_SPOOLS_DB", str(home / "spools.db"))
            said.clear()
            r = what(*a)
            files = {}
            for f in (notices.FILE, track.SEEN):
                if (home / f).exists():
                    files[f] = json.loads((home / f).read_text())
            for n in files.get(notices.FILE, {}).get("waiting", []) + files.get(notices.FILE, {}).get("waiting_more", []):
                assert len(n.pop("id")) == 16
                n["at"] = round(n["at"])
                n.pop("after", None)
            out.append({"answer": r, "files": files, "said": sorted(map(repr, said))})
        monkeypatch.setenv("STUDIO3D_RUST", "1")
        return out
    return run


def test_what_is_kept_is_the_same(sides, tmp_path):
    r, start = random.Random(int(os.environ.get("FOLLOW_SEED", 3))), round(time.time()) - 9000
    pick = lambda *a: r.choice(a)                                                  # noqa: E731
    now = start
    for _ in range(400):
        now += pick(1, 5, 30, 70)
        p, home = pick("H3C", "A1", "é"), pick("main", "abcdefgh12")
        job = pick("tag", "lid", None)
        s = {"state": pick(*["RUNNING"] * 5, "PAUSE", "PREPARE", "FINISH", "FAILED", "IDLE", "odd"), "job": job, "layer": pick(0, 1, 2, None), "progress_percent": pick(0, 3, 30, 60, None), "minutes_left": pick(5, 40, 100, None),
             "problems": pick([], [], [{"code": pick("A", "0300-400C"), "level": pick("print error", "serious"), "help": "Look."}])}
        what = pick(*[("look", p, s, now)] * 6, *[("also", p, pick(s, s, None), now)] * 6, ("started", p, "tag", home, "tag-1"), ("app", "backup", pick("failed", None)), ("ready", home, "Tag", pick("a", "b")),
                    ("seen", home, pick("job:a", "job:b", "chat:c", "odd", "job:")), ("removed", p), ("begin",), ("forget", home), ("sent", ["x"]), ("asking", "c"),
                    ("asks", {"root": str(tmp_path / "none"), "ask": "0123456789abcdef"}, p, None, pick("c", None), "0123456789abcdef", True), ("waiting",))

        def do():
            out = getattr(notices, what[0])(*what[1:])
            return [{**n, "id": 0, "at": round(n["at"])} for n in out] if what[0] == "waiting" else out
        a, b = sides(do)
        for d in (a, b):                                                           # added "now", so a second may lie between them
            for n in [*(d["files"].get(notices.FILE) or {}).get("waiting_more", []), *(d["answer"] if what[0] == "waiting" else [])]:
                if n["kind"] in ("ready", "yes", "backup"):
                    n["at"] = 0
        assert a == b, what


def test_what_a_report_leads_to_is_the_same(sides):
    r = random.Random(int(os.environ.get("FOLLOW_SEED", 5)))
    pick = lambda *a: r.choice(a)                                                  # noqa: E731
    percent = 0
    for i in range(300):
        percent = min(100, percent + r.randrange(6))
        state, job = pick(*["RUNNING"] * 6, "PAUSE", "PREPARE", "SLICING", "FINISH", "FAILED", "IDLE", "", "odd"), pick(*["tag"] * 6, "lid", None)
        if r.random() < .1:
            percent = 0
        trays = {k: pick(bambu(k, pick(900, 340)), tray(k, "PETG", pick("FFFFFFFF", "112233FF"))) for k in range(pick(0, 1, 3))}
        raw = {**(h3c(trays) if r.random() < .9 else {}), "gcode_state": state, "subtask_name": job, "mc_percent": pick(percent, None, "x"), "vir_slot": pick([], [{}], [{}, {}])}
        for k in ("layer_num", "total_layer_num", "mc_remaining_time"):
            if r.random() < .6:
                raw[k] = pick(3, None)
        for u in (raw.get("ams") or {}).get("ams") or []:
            u.update(pick({}, {"humidity_raw": "20"}, {"zone_info": [{"dry_time": 3}, {"humidity_raw": None}]}, {"zone_info": []}))
        s = {"state": state, "job": job, "layer": raw.get("layer_num"), "minutes_left": pick(9, None), "progress_percent": percent,
             "problems": [{"code": pick("A", "B", "0300-400C"), "level": pick("serious", "print error"), "help": "x"} for _ in range(pick(0, 0, 1, 2))],
             "filaments": [{"unit": pick(32, 32, 254), "slot": k, "loaded": pick(True, True, False), "active": pick(True, False), "label": "Slot", "remaining_percent": pick(None, None, 50)} for k in range(3)]}
        link = types.SimpleNamespace(raw=raw, summary=lambda: json.loads(json.dumps(s)))

        def do():
            if not i:
                store.sync("H3C", h3c({0: tray(0, "PETG", "FFFFFFFF")}))
                store.place(store.add({"material": "PETG", "color": "#ffffff", "brand": "SUNLU", "left_g": 90})["id"], "H3C", "Slot 1")
            if i % 40 == 39:
                notices.begin() if rust.on() else track.begin()                    # the second would also clear what Python remembers
            try:
                wrong = track.look("H3C", link)
            except Exception as e:  # noqa: BLE001
                wrong = type(e).__name__
            return wrong, prints(), [(x["id"], x["left_g"]) for x in store.overview()["spools"]], track._counted("H3C", raw, link.summary())
        a, b = sides(do)
        assert a == b, (i, raw, s)
