"""Filament inventory: reading slots, tracking spools, labels and tags, the page and MCP tools."""
import json
import os
import subprocess
import sys
import threading
import urllib.error
import urllib.request
import zipfile

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from conftest import HOME
from studio3d.easy import printer  # noqa: E402
from studio3d.app.server import App  # noqa: E402
from studio3d import rust  # noqa: E402
from studio3d.spools import ams, api, catalog, store, tags, track  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
U1, U2 = "A" * 32, "B" * 32


@pytest.fixture(autouse=True, params=["python", "rust"])
def own_db(request, tmp_path, monkeypatch):
    """Every test runs against both versions: Python is the reference until it is removed."""
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not rust.on():
        pytest.skip("the Rust part is not built")
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setenv("STUDIO3D_SPOOLS_DB", str(tmp_path / "spools.db"))


def tray(i, material="", color="", uuid="0" * 32, **k):
    return {"id": str(i), "tray_type": material, "tray_color": color, "tray_uuid": uuid, "tray_info_idx": "GFX", **k}


def h3c(filled, vir=()):
    trays = [filled.get(i, {"id": str(i), "state": 160}) for i in range(9)]
    for i in filled:
        trays[i].setdefault("state", 283)
    zones = [{"zone_id": 0, "zone_slots": [5, 7], "humidity_raw": "39"},
             {"zone_id": 1, "zone_slots": [0, 1, 2, 3, 4, 6, 8], "humidity_raw": "42"}]
    return {"ams": {"ams": [{"id": "32", "tray": trays, "zone_info": zones}], "tray_exist_bits": "30000000"},
            "vir_slot": list(vir)}


def a1(filled, bits):
    return {"ams": {"ams": [{"id": "0", "humidity": "5", "tray": [filled.get(i, {"id": str(i)}) for i in range(4)]}],
                    "tray_exist_bits": bits}, "vt_tray": tray(254, "PLA", "FFFFFFFF")}


def bambu(i, left, uuid=U1):
    return tray(i, "PLA", "000000FF", uuid, remain=left // 10, remain_g=left, tray_weight="1000", tray_sub_brands="PLA Basic")


# ---- reading slots

def test_h3c_has_nine_slots_and_knows_which_can_dry():
    s = ams.slots(h3c({0: tray(0, "PETG", "FFFFFFFF", remain=100), 5: bambu(5, 340)}))
    assert [x["label"] for x in s] == [f"Slot {i}" for i in range(1, 10)]
    assert [x["label"] for x in s if x["can_dry"]] == ["Slot 6", "Slot 8"]
    assert s[0]["left_g"] is None                       # no Bambu tag: "100%" is made up
    assert s[5]["left_g"] == 340 and s[5]["humidity"] == 39
    assert [x["present"] for x in s].count(True) == 2


def test_h3c_spool_that_bypasses_the_ams_shows_in_its_slot():
    s = ams.slots(h3c({}, [tray(248, "TPU", "FF0000FF"), tray(255, "", "00000000")]))
    assert (s[7]["material"], s[7]["present"]) == ("TPU", True)
    assert len(s) == 9


def test_a1_uses_presence_bits_and_shows_the_external_holder():
    s = ams.slots(a1({0: tray(0, "PLA", "76D9F4FF"), 1: tray(1, "PLA", "FFF144FF")}, "1"))
    assert [x["present"] for x in s] == [True, False, False, False, True]
    assert s[1]["material"] is None and s[4]["label"] == "Spool holder"


def test_percent_is_used_when_grams_are_missing_and_unset_colour_is_none():
    t = {**bambu(0, 500), "remain": 40, "tray_color": "00000000"}
    del t["remain_g"]
    s = ams.slots(h3c({0: t}))[0]
    assert s["left_g"] == 400 and s["color"] is None


def test_silent_or_broken_reports_are_errors_and_change_nothing():
    store.sync("p", h3c({0: bambu(0, 340)}))
    with pytest.raises(RuntimeError):
        store.sync("p", {"gcode_state": "IDLE"})
    assert store.overview()["printers"][0]["slots"][0]["spool"]


# ---- Bambu-tagged spools

def test_tagged_spool_adds_itself_counts_down_and_moves_between_printers():
    new = store.sync("H3C", h3c({0: bambu(0, 340)}))["new_spools"]
    assert store.sync("H3C", h3c({0: bambu(0, 345)}))["new_spools"] == []      # wobble up is ignored
    store.sync("H3C", h3c({0: bambu(0, 300)}))
    s = store.get(new[0])
    assert (s["left_g"], s["brand"], s["line"], s["name"], s["bambu_tag"]) == (300, "Bambu Lab", "PLA Basic", "Black", True)
    store.sync("A1", a1({2: bambu(2, 300)}, "4"))
    assert store.get(new[0])["in_printer"]["printer"] == "A1"
    assert store.overview()["printers"][1]["slots"][0]["spool"] is None


def test_slicer_and_printer_do_not_both_charge_the_same_print():
    store.sync("H3C", h3c({0: bambu(0, 500)}))
    r = store.use_slots("H3C", "job1", [{"slot": "32:0", "grams": 48}])
    assert r["counted"] == [{"spool": 1, "grams": 48.0}]
    store.sync("H3C", h3c({0: bambu(0, 450)}))
    assert store.get(1)["left_g"] == 450
    store.weigh(1, left_g=440)
    store.sync("H3C", h3c({0: bambu(0, 430)}))
    assert store.get(1)["left_g"] == 420


def test_unmeasured_zero_does_not_empty_a_spool():
    store.sync("A1", a1({0: bambu(0, 0)}, "1"))
    assert store.get(1)["left_g"] == 1000
    store.sync("A1", a1({0: bambu(0, 800)}, "1"))
    store.sync("A1", a1({0: bambu(0, 0)}, "1"))
    assert store.get(1)["left_g"] == 1000               # 800 set the starting point, the 0 was ignored


# ---- spools with no tag

def test_adding_many_unknown_and_mixed_spools():
    r = store.add({"material": "petg", "color": "#ffffff", "brand": "SUNLU", "count": 6})
    assert r["added"] == [1, 2, 3, 4, 5, 6] and r["material"] == "PETG" and r["empty_guessed"]
    m = store.add({"material": "PLA", "color": "ff0000", "more_colors": ["#00ff00", "#0000ff"]})
    assert m["brand"] is None and m["more_colors"] == ["#00FF00", "#0000FF"] and m["finish"] == "split"
    store.update(1, {"empty_g": 180})
    assert store.add({"material": "PLA", "color": "#111111", "brand": "sunlu"})["empty_g"] == 180


@pytest.mark.parametrize("bad", [{"color": "#fff000"}, {"material": "PLA", "color": "red"}, {"material": "PLA", "color": "#fff000", "count": 51},
                                 {"material": "PLA", "color": "#fff000", "net_g": "nan"}, {"material": "PLA", "color": "#fff000", "left_g": -1}])
def test_bad_details_are_refused(bad):
    with pytest.raises(ValueError):
        store.add(bad)
    assert store.overview()["spools"] == []


def slot_of(i=0):
    return store.overview()["printers"][0]["slots"][i]


def see(*filled):
    """The H3C with these colors of PETG in its first slots; None is an empty one."""
    return store.sync("H3C", h3c({i: tray(i, "PETG", c) for i, c in enumerate(filled) if c}))["which_spool_is_in"]


WHITE, NAVY = "FFFFFFFF", "000080FF"


def petg(color="#FFFFFF", **k):
    return store.add({"material": "PETG", "brand": "SUNLU", "color": color, **k})["added"]


def test_a_swap_is_followed_without_asking():
    petg(left_g=600), petg("#000080", location="Shelf")
    assert see(WHITE) == [] and (slot_of()["spool"], slot_of()["guess"]) == (1, True)
    track.expect("H3C", "case", [{"slot": "32:0", "grams": 250}])
    run("RUNNING", "case", 50), run("FINISH", "case", 100)
    assert see(None) == []                                                      # White comes out with what the print left
    s = store.get(1)
    assert (s["left_g"], s["in_printer"], s["sealed"]) == (350, None, False) and s["out_at"]
    assert (s["history"][0]["kind"], s["history"][0]["grams"], s["history"][0]["note"]) == ("taken out", 350, "H3C, Slot 1")
    assert see(NAVY) == [] and slot_of()["spool"] == 2 and not store.get(2)["sealed"]
    assert see(None) == [] and see(WHITE) == [] and slot_of()["spool"] == 1     # and back
    assert store.get(1)["left_g"] == 350 and store.get(1)["out_at"] is None and store.get(2)["location"] == "Shelf"


def test_a_unit_missing_from_the_report_is_not_empty():
    petg(), see(WHITE)
    store.sync("H3C", {"vir_slot": [tray(254, "PLA", "FFFFFFFF")]})             # the printer is starting up
    assert see(WHITE) == [] and [e["kind"] for e in store.get(1)["history"]] == ["placed", "added"]


def test_two_that_could_be_it_are_asked_about():
    petg(left_g=600), petg(left_g=300)
    assert see(WHITE) == ["Slot 1"] and slot_of()["spool"] is None and slot_of()["maybe"] == [1, 2]
    store.place(2, "H3C", "Slot 1")
    assert slot_of()["spool"] == 2 and not slot_of()["guess"]
    assert see(NAVY) == ["Slot 1"] and slot_of()["spool"] is None               # nothing on the list is navy
    assert see(WHITE) == ["Slot 1"] and slot_of()["maybe"] == [2, 1]            # either could be in now; the last one first


def test_the_same_spool_stays_when_its_slot_is_set_more_exactly():
    petg()
    see(WHITE), store.place(1, "H3C", "Slot 1")
    assert see("F5F5F5FF") == [] and slot_of()["spool"] == 1 and store.get(1)["history"][0]["kind"] == "placed"


def test_an_empty_one_that_was_replaced_is_not_taken_for_the_new_one():
    petg(left_g=40), petg()
    see(WHITE)
    assert slot_of()["spool"] == 1                                              # the opened one before the unopened one
    see(None)
    assert see(WHITE) == ["Slot 1"] and slot_of()["maybe"] == [1, 2]
    store.archive(1)
    assert see(WHITE) == [] and slot_of()["spool"] == 2


def test_a_wrong_guess_is_put_right_with_what_it_printed():
    petg(), petg("#FFFFFF", name="Other", brand="ELEGOO", left_g=500)
    store.archive(2), see(WHITE), store.archive(2, False)
    assert slot_of()["guess"]
    store.use_slots("H3C", "j", [{"slot": "32:0", "grams": 30}])
    store.place(2, "H3C", "Slot 1")
    a, b = store.get(1), store.get(2)
    assert (a["left_g"], a["sealed"], b["left_g"]) == (1000, True, 470)
    assert [e["kind"] for e in a["history"]] == ["added"]


def test_a_print_from_a_slot_without_a_name_comes_off_once_it_has_one():
    see(WHITE)
    track.expect("H3C", "pen case", [{"slot": "32:0", "grams": 67}])
    run("RUNNING", "pen case", 50), run("FINISH", "pen case", 100)
    assert slot_of()["owed"][0]["grams"] == 67 and slot_of()["owed"][0]["title"] == "pen case"
    s = store.adopt("H3C", "32:0", {"brand": "SUNLU"})
    assert s["left_g"] == 933 and slot_of()["owed"] == []
    # the amount somebody reads off the spool now already has that print in it
    store.take_out(s["id"]), store.use_slots("H3C", "k", [{"slot": "32:0", "grams": 20}])
    assert store.adopt("H3C", "32:0", {"left_g": 800})["left_g"] == 800


def test_a_print_whose_spool_left_without_a_name_is_asked_about():
    see(WHITE), store.use_slots("H3C", "a", [{"slot": "32:0", "grams": 9}]), store.use_slots("H3C", "b", [{"slot": "32:0", "grams": 5}])
    see(None), petg()
    a, b = store.overview()["unclaimed"]
    assert (a["grams"], a["label"], a["material"], a["maybe"]) == (9, "Slot 1", "PETG", [1])
    api.run("claim", {"owed": a["id"], "spool": 1}), api.run("claim", {"owed": b["id"]})
    assert store.get(1)["left_g"] == 991 and store.overview()["unclaimed"] == []
    with pytest.raises(ValueError, match="already"):
        store.claim(a["id"], 1)


def test_a_swap_in_the_middle_of_a_print_is_shared_out():
    petg(left_g=100), petg(name="B", left_g=900)
    see(WHITE), store.place(1, "H3C", "Slot 1")
    track.expect("H3C", "big", [{"slot": "32:0", "grams": 200}])
    run("RUNNING", "big", 40)
    see(None), see(WHITE), store.place(2, "H3C", "Slot 1")
    run("FINISH", "big", 100)
    assert (store.get(1)["left_g"], store.get(2)["left_g"]) == (20, 780)


def test_what_a_person_takes_out_is_not_put_back_by_the_app():
    petg(), see(WHITE)
    store.take_out(1, "Shelf")
    assert see(WHITE) == ["Slot 1"] and store.get(1)["location"] == "Shelf" and store.get(1)["out_at"] is None
    see(None)
    assert see(WHITE) == [] and slot_of()["spool"] == 1


def test_stock_counts_each_filament_and_state():
    petg(count=5, location="Closet"), petg("#000080")
    see(WHITE)
    a, b = store.overview()["stock"]
    assert (a["in_printer"], a["open"], a["sealed"], a["left_g"], len(a["spools"])) == (1, 0, 4, 5000, 5) and b["sealed"] == 1
    store.weigh(3, left_g=400)
    assert store.count(1, 6)["sealed"][:3] == [2, 4, 5]
    a = store.overview()["stock"][0]
    assert (a["in_printer"], a["open"], a["sealed"]) == (1, 1, 6) and store.get(a["spools"][-1])["location"] == "Closet"
    assert store.count(1, 1, "Garage")["sealed"] == [2] and store.get(2)["location"] == "Garage" and store.get(3)["location"] == "Closet"
    for bad in (-1, 201, "x"):
        with pytest.raises(ValueError):
            store.count(1, bad)


def test_changing_one_or_all_identical_spools():
    petg(count=3)
    store.update(2, {"left_g": 640, "location": "Shelf", "spot": "top row"})
    s = store.get(2)
    assert (s["left_g"], s["sealed"], s["location"], s["spot"]) == (640, False, "Shelf", "top row")
    store.update(1, {"name": "Snow", "color": "#FEFEFE", "net_g": 750, "location": "Drawer", "all": True})
    assert [(store.get(i)["name"], store.get(i)["left_g"], store.get(i)["location"]) for i in (1, 2, 3)] == [("Snow", 750, "Drawer"), ("Snow", 640, "Shelf"), ("Snow", 750, None)]
    assert store.update(2, {"location": "Drawer"})["spot"] is None
    store.remove(3)
    assert len(store.overview()["spools"]) == 2
    with pytest.raises(ValueError, match="no spool 3"):
        store.get(3)


def test_wrong_material_warns_and_tagged_slots_cannot_be_overruled():
    store.add({"material": "PETG", "color": "#FFFFFF"})
    store.sync("H3C", h3c({0: tray(0, "PLA", "FFFFFFFF"), 1: bambu(1, 500)}))
    assert "PETG" in store.place(1, "H3C", "32:0")["warning"]
    with pytest.raises(ValueError, match="Bambu tag"):
        store.place(1, "H3C", "32:1")
    with pytest.raises(ValueError, match="does not see that tag"):
        store.place(2, "H3C", "32:0")


def test_adopt_starts_from_what_the_printer_knows():
    store.sync("A1", a1({0: tray(0, "PLA", "76D9F4FF")}, "1"))
    s = store.adopt("A1", "0:0", {"brand": "ELEGOO", "left_g": ""})
    assert (s["material"], s["color"], s["brand"], s["left_g"]) == ("PLA", "#76D9F4", "ELEGOO", 1000)
    with pytest.raises(ValueError, match="already"):
        store.adopt("A1", "0:0", {})
    with pytest.raises(ValueError, match="empty"):
        store.adopt("A1", "0:2", {})


def test_weighing_using_and_enough_for_a_print():
    store.add({"material": "PLA", "color": "#111111", "empty_g": 200})
    assert store.weigh(1, scale_g=500)["left_g"] == 300
    assert store.use(1, 160, job="x")["counted"] and not store.use(1, 160, job="x")["counted"]
    assert store.get(1)["left_g"] == 140 and store.overview()["low"] == [1]
    assert store.overview("pla", 140)["spools"] and not store.overview("pla", 141)["spools"]
    with pytest.raises(ValueError, match="empty spool"):
        store.weigh(1, scale_g=100)


def test_finished_file_is_charged_by_filament_and_share_done(tmp_path):
    f = tmp_path / "print.gcode.3mf"
    with zipfile.ZipFile(f, "w") as z:
        z.writestr("Metadata/slice_info.config", '<config><plate><metadata key="index" value="1"/>'
                   '<filament id="1" type="PLA" color="#000000" used_m="3" used_g="10.0"/>'
                   '<filament id="2" type="PETG" color="#FFFFFF" used_m="6" used_g="20.0"/></plate></config>')
    store.sync("H3C", h3c({0: tray(0, "PLA", "000000FF"), 1: tray(1, "PETG", "FFFFFFFF")}))
    store.adopt("H3C", "32:0"), store.adopt("H3C", "32:1")
    d = {"file": str(f), "printer": "H3C", "slots": {"1": "32:0", "2": "32:1"}, "done": 0.5}
    api.run("use-file", d), api.run("use-file", d)
    assert [store.get(i)["left_g"] for i in (1, 2)] == [995, 990]
    with pytest.raises(ValueError, match="filament 2"):
        api.run("use-file", {**d, "slots": {"1": "32:0"}})


# ---- labels and tags

def test_tag_starts_with_the_link_and_says_what_it_fits():
    s = store.add({"material": "PLA", "color": "#FFAABB"})
    with pytest.raises(ValueError, match="address"):
        tags.tag(1)
    for bad in ("http://localhost:8765", "javascript:alert(1)", "http://a.local/x", "ftp://a"):
        with pytest.raises(ValueError):
            tags.link_base(bad)
    tags.link_base("http://my-mac.local:8765/")
    t = tags.tag(1)
    raw, url = bytes.fromhex(t["ndef_hex"]), f"my-mac.local:8765/s/{s['key']}"
    assert raw[:5] == bytes([0x91, 1, len(url) + 1]) + b"U\x03" and raw[5:5 + len(url)].decode() == url
    rest = raw[5 + len(url):]
    assert rest[0] == 0x52 and json.loads(rest[3 + rest[1]:])["color_hex"] == "FFAABB"
    assert "NTAG215" in t["fits"] and "NTAG213" not in t["fits"] and "NTAG213" in t["link_only_fits"]


# ---- following prints

def run(state, title="hook", pct=0, active=("32:0",), printer="H3C"):
    track.observe(printer, {"gcode_state": state, "subtask_name": title, "mc_percent": pct}, list(active))


def white_petg(left=1000):
    store.sync("H3C", h3c({0: tray(0, "PETG", "FFFFFFFF")}))
    return store.adopt("H3C", "32:0", {"left_g": left})["id"]


def test_our_own_print_is_counted_once_when_it_ends():
    s = white_petg()
    run("FINISH")                                       # what the printer still says from last time
    track.expect("H3C", "hook", [{"slot": "32:0", "grams": 40}])
    run("FINISH"), run("PREPARE"), run("RUNNING", pct=50)
    assert store.get(s)["left_g"] == 1000
    run("FINISH", pct=100), run("FINISH", pct=100)
    assert store.get(s)["left_g"] == 960 and track.questions() == []
    assert (store.get(s)["history"][0]["kind"], store.get(s)["history"][0]["note"]) == ("used", "hook")


def test_a_stopped_print_counts_only_what_was_printed():
    s = white_petg()
    track.expect("H3C", "hook", [{"slot": "32:0", "grams": 40}])
    run("RUNNING", pct=25), run("FAILED", pct=25)
    assert store.get(s)["left_g"] == 990


def test_a_print_that_ends_while_the_app_is_away_is_counted():
    """An update or a crash in the middle: nothing about a print is only in memory."""
    s = white_petg()
    track.expect("H3C", "hook", [{"slot": "32:0", "grams": 40}])
    run("RUNNING", pct=30)
    subprocess.run([sys.executable, "-c", "from studio3d.spools import track; track.observe('H3C', {'gcode_state': 'FINISH', 'subtask_name': 'hook', 'mc_percent': 100}, [])"],
                   env={**os.environ, "PYTHONPATH": os.path.join(os.path.dirname(__file__), "..", "harness")}, check=True)
    assert store.get(s)["left_g"] == 960 and track.questions() == []


def test_print_from_elsewhere_asks_instead_of_guessing():
    s = white_petg()
    track.expect("H3C", "never-started", [{"slot": "32:0", "grams": 500}])
    run("RUNNING", "benchy", 10), run("FINISH", "benchy", 100)
    q = track.questions()
    assert (q[0]["title"], q[0]["spools"], q[0]["done"]) == ("benchy", [s], 1) and store.get(s)["left_g"] == 1000
    api.run("print-used", {"print": q[0]["print"], "grams": {str(s): 12}})
    assert store.get(s)["left_g"] == 988 and track.questions() == []
    with pytest.raises(ValueError):
        api.run("print-used", {"print": q[0]["print"], "grams": {str(s): 12}})


def test_no_question_for_a_bambu_tagged_spool():
    store.sync("H3C", h3c({0: bambu(0, 500)}))
    run("RUNNING"), run("FINISH")
    assert track.questions() == []


class FakeLink:
    online = True

    def __init__(self, raw):
        self.raw, self.version = raw, 1

    def summary(self):
        return {"filaments": [{"unit": 32, "slot": 0, "active": True}]}

    def wait_change(self, seen, timeout=25):
        if self.version == seen:
            threading.Event().wait(0.01)
        return self.version


def test_watching_uses_the_shared_link_and_stops(monkeypatch):
    link = FakeLink({**h3c({0: bambu(0, 340)}), "gcode_state": "IDLE"})
    monkeypatch.setattr(printer, "list_printers", lambda: [{"name": "H3C"}])
    monkeypatch.setattr(printer, "link", lambda name: link)
    stop = track.watch()
    for _ in range(300):
        if store.overview()["spools"]:
            break
        stop.wait(0.01)
    stop.set()
    assert store.overview()["spools"][0]["left_g"] == 340
    assert link.raw["ams"]["ams"][0]["tray"][0]["remain_g"] == 340


# ---- app and tools

@pytest.fixture
def page(tmp_path):
    s = App(0, str(tmp_path / "out"), str(tmp_path))
    threading.Thread(target=s.serve_forever, daemon=True).start()

    def req(path, body=None, person="test"):
        r = urllib.request.Request(f"http://127.0.0.1:{s.server_address[1]}{path}", headers={**HOME, "X-Engine-Secret": s.secret},
                                   data=None if body is None else json.dumps(body).encode())
        if person:
            r.add_header("X-Person", person)
        try:
            with urllib.request.urlopen(r, timeout=30) as x:
                return x.status, json.loads(x.read())
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read())
    yield req
    s.shutdown()
    s.server_close()


def test_app_reads_printers_through_the_shared_link(page, monkeypatch):
    monkeypatch.setattr(printer, "list_printers", lambda: [{"name": "H3C"}, {"name": "A1"}])

    def link(name):
        if name == "A1":
            raise RuntimeError("could not reach the printer")
        return FakeLink(h3c({0: bambu(0, 340)}))
    monkeypatch.setattr(printer, "link", link)
    code, r = page("/api/spools/sync", {})
    assert code == 200 and r["refreshed"][0]["printer"] == "H3C" and r["problems"][0]["printer"] == "A1"
    code, r = page("/api/spools")
    assert code == 200 and r["spools"][0]["bambu_tag"] and r["questions"] == []


def test_app_refuses_strangers_and_file_paths(page):
    assert page("/api/spools/add", {"material": "PLA", "color": "#111111"}, person=None)[0] == 401
    assert page("/api/spools", person=None)[0] == 401
    assert page("/api/spools/use-file", {"file": "/etc/passwd"})[0] == 400
    assert store.overview()["spools"] == []


def test_mcp_tools_add_place_and_list(tmp_path):
    from studio3d.app.agents import Call
    from studio3d.app.server import Workspace
    ws = Workspace(str(tmp_path / "out"))
    calls = [("spools_save", {"material": "PETG", "color": "#ffffff", "brand": "SUNLU", "count": 2}),
             ("spools_log", {"spool": "2", "event": "weighed", "left_g": 90}), ("spools_list", {"need_g": 100})]
    out = [json.loads(ws.agents.call(n, a, Call(ws, "test"))[0]["text"]) for n, a in calls]
    assert out[0]["added"] == [1, 2] and out[1]["low"] and [s["id"] for s in out[2]["spools"]] == [1]


# ---- catalog, codes and labels

CERAMIC = {"brand": "SUNLU", "line": "PETG", "name": "Ceramic"}


def test_catalog_files_are_sound():
    n = 0
    for b in catalog.brands().values():
        assert b["brand"] in ("SUNLU", "ELEGOO", "Bambu Lab")
        for x in b["lines"].values():
            assert x["finish"] in catalog.FINISHES and 50 < x["empty_g"] < 400 and x["colors"], x["line"]
            for c in x["colors"].values():
                n += 1
                assert all(store._color(h) == h for h in c["hex"]) and c.get("finish", "standard") in catalog.FINISHES, c
    assert n > 1000
    assert len(json.dumps(catalog.public())) < 400_000


def test_a_known_code_fills_in_the_spool_whichever_way_it_is_written():
    for code in ("6933582319984", "06933582319984", "6933 5823 19984"):
        hit, = store.find(code)["found"]
        assert (hit["brand"], hit["line"], hit["name"], hit["color"], hit["net_g"]) == ("SUNLU", "PETG", "Ceramic", "#F4F9FF", 1000)
    assert store.find("18200")["found"][0]["line"] == "PLA Palette"
    s = store.add({"code": "18200"})
    assert (s["brand"], s["material"], s["name"], s["color"], s["empty_g"]) == ("Bambu Lab", "PLA", "Magenta", "#E24585", 250)
    s = store.add(CERAMIC)
    assert (s["material"], s["color"], s["finish"]) == ("PETG", "#F4F9FF", "standard")


def test_a_code_two_filaments_share_is_not_guessed():
    assert len(store.find("6933582315306")["found"]) == 2
    with pytest.raises(ValueError):
        store.add({"code": "6933582315306"})
    assert store.add({"code": "6933582315306", "line": "High Speed Matte PLA", "name": "White"})["material"] == "PLA"


def test_an_unknown_code_is_learned_once_and_a_web_address_never():
    code = "1-2609-0918"
    assert store.find(code)["found"] == []
    store.add({"material": "PLA", "color": "#808080", "brand": "ELEGOO", "line": "PLA", "name": "My gray", "code": code})
    hit, = store.find("126090918")["found"]
    assert (hit["brand"], hit["name"]) == ("ELEGOO", "My gray")
    assert store.add({"code": code})["name"] == "My gray"
    store.add({"material": "PLA", "color": "#808080", "code": "https://www.example.com/spools"})
    assert store.find("https://www.example.com/spools")["found"] == []


def test_a_photo_of_a_barcode_is_read():
    import io
    import zxingcpp
    from PIL import Image
    code = Image.fromarray(zxingcpp.write_barcode_to_image(zxingcpp.create_barcode("6933582319984", zxingcpp.BarcodeFormat.EAN13), scale=3))
    page = Image.new("L", (1200, 900), 200)
    page.paste(code, (300, 300))
    out = io.BytesIO()
    page.rotate(8, fillcolor=200).save(out, "JPEG", quality=70)
    assert store.find_photo(out.getvalue())["found"][0]["name"] == "Ceramic"
    for bad in (b"not a picture", b""):
        with pytest.raises(ValueError):
            store.find_photo(bad)


def test_the_start_of_a_sunlu_number_only_suggests():
    for code, line, name in (("02860311Z", "PLA Twinkling", "Twinkling Blue"), ("1136 0408 Z", "PLA Rainbow", "02"), ("10660407z", "Silk PLA+ Dual-Color", "Black Purple")):
        r = store.find(code)
        assert not r["sure"] and [(h["line"], h["name"]) for h in r["found"]] == [(line, name)]
    with pytest.raises(ValueError):
        store.add({"code": "02860311Z"})                      # nobody confirmed it
    store.add({"brand": "SUNLU", "line": "PLA Twinkling", "name": "Twinkling Blue", "code": "02860311Z"})
    assert store.find("02860311Z")["sure"] and not store.find("02860912Z")["sure"]
    store.add({"brand": "SUNLU", "line": "PETG", "name": "Midnight", "code": "77770101Z"})
    assert [h["name"] for h in store.find("77770202Z")["found"]] == ["Midnight"]
    assert store.find("88880202Z")["found"] == [] and store.find("77770202")["found"] == []


def test_places_are_the_persons_own():
    s = store.add({**CERAMIC, "location": "Dry box"})
    assert store.set_place(new="Shelf")["places"] == ["Dry box", "Shelf"]
    store.set_place("Dry box", "Big dry box")
    assert store.get(s["id"])["location"] == "Big dry box" and store.overview()["places"] == ["Big dry box", "Shelf"]
    for bad in ((None, "shelf"), ("Attic", None), (None, None)):
        with pytest.raises(ValueError):
            store.set_place(*bad)
    store.set_place("Big dry box")
    assert store.get(s["id"])["location"] is None and store.places() == ["Shelf"]


def test_our_own_label_opens_its_spool():
    s = store.add(CERAMIC)
    assert store.find(f"http://my-mac.local:8765/s/{s['key']}")["spool"] == s["id"]


def test_what_the_box_says_beats_the_catalog():
    usual = catalog.facts("SUNLU", "PETG", "PETG")
    label = {"nozzle": [{"speed": [50, 100], "c": [240, 230]}, {"speed": [100, 200], "c": [240, 260]}], "dry": {"temp_c": 65, "hours": 8}}
    s = store.add({**CERAMIC, "label": label})
    assert s["print"]["nozzle"][0] == {"speed": [50, 100], "c": [230, 240]} and s["print"]["bed_c"] == usual["bed_c"]
    assert store.update(s["id"], {"label": None})["print"]["nozzle"] == usual["nozzle"]
    for bad in ({"nozzle": [{"c": [20, 30]}]}, {"bed_c": [1]}, {"dry": {"temp_c": 900}}, [1]):
        with pytest.raises(ValueError):
            store.update(s["id"], {"label": bad})


def test_near_names_for_a_material_still_match():
    same = store.same_kind
    assert same("PA6-CF", "PA-CF") and same("TPU", "TPU-AMS") and same("PLA+", "PLA")
    assert not same("PETG", "PETG-CF") and not same("PLA", "PETG") and not same(None, None)


def test_a_list_made_before_the_catalog_is_carried_over():
    import sqlite3
    c = sqlite3.connect(store.db_path())
    c.executescript(store.SCHEMA)
    row = "INSERT INTO spools(key,material,color,brand,name,more_colors,clear,net_g,base_g,created) VALUES(?,?,?,?,?,?,?,1000,1000,1)"
    c.execute(row, ("a", "PLA", "#000000", "Bambu Lab", "PLA Basic", None, 0))
    c.execute(row, ("b", "PETG", "#112233", None, "Ocean", None, 1))
    c.execute(row, ("c", "PLA", "#112233", None, None, "#445566", 0))
    c.commit(), c.close()
    b, a, m = store.overview()["spools"]
    assert (a["line"], a["name"]) == ("PLA Basic", "Black")
    assert (b["finish"], b["name"], b["line"]) == ("clear", "Ocean", None) and m["finish"] == "split"


def test_getting_ready_uses_nothing():
    """A real H3C still named the last job's slot, and said 55%, before the first layer."""
    s = white_petg()
    run("PREPARE", "tag", 55), run("RUNNING", "tag", 60, ("32:2",)), run("FINISH", "tag", 100, ())
    assert track.questions() == [] and store.get(s)["left_g"] == 1000
    track.expect("H3C", "hook", [{"slot": "32:0", "grams": 40}])
    run("PREPARE", pct=55), run("FAILED", pct=55)
    assert store.get(s)["left_g"] == 1000
