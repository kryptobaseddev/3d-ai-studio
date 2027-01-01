"""Printer link, tested against a small simulated printer: real TLS, MQTT, FTPS and camera traffic."""
import hashlib
import json
import os
import socket
import ssl
import struct
import subprocess
import sys
import threading
import time
import zipfile
import urllib.request

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from conftest import HOME
from studio3d import native, rust  # noqa: E402
from studio3d.bambu import state  # noqa: E402
from studio3d.bambu import discover as finder  # noqa: E402
from studio3d.bambu.discover import parse  # noqa: E402
from studio3d.bambu.link import CAM, FTPS, MQTT, PrinterError  # noqa: E402
from studio3d.easy import printer  # noqa: E402
from studio3d.app.server import App  # noqa: E402

SERIAL, CODE = "039TESTSERIAL01", "s3cretcode"


@pytest.fixture(autouse=True, params=["rust", "python"])
def language(request, monkeypatch):
    """Everything here must hold for both versions of the connection."""
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not (rust.on() and native.has("Connection")):
        pytest.skip("the Rust part is not built")
    return request.param


JPEG = b"\xff\xd8" + b"picture" * 900 + b"\xff\xd9"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def spool(i, kind="PLA", color="FFFFFFFF", **k):
    return {"id": str(i), "tray_type": kind, "tray_color": color, "tag_uid": "0" * 16, "remain": 0, **k}


def a1_report(**k):
    return {"gcode_state": "IDLE", "nozzle_temper": 25.0, "nozzle_target_temper": 0, "bed_temper": 24.0,
            "bed_target_temper": 0, "nozzle_diameter": "0.4", "spd_lvl": 2, "hms": [], "print_error": 0,
            "lights_report": [{"node": "chamber_light", "mode": "off"}],
            "ams": {"tray_now": "255", "tray_exist_bits": "3", "ams": [{"id": "0", "tray": [
                spool(0), spool(1, "PETG", "112233FF"), {"id": "2"}, {"id": "3"}]}]}, **k}


class FakePrinter:
    """Just enough of a printer. `signed_only` acts like one without Developer Mode."""

    def __init__(self, tmp, serial=SERIAL, code=CODE):
        self.code, self.report, self.got, self.files, self.signed_only = code, a1_report(), [], {}, False
        self.answers = {}                                   # command: what to answer, None for nothing; or a function that gives it
        self.one = threading.Lock()
        self.logins, self.slow, self.full, self.rude, self.dies = [], 0, False, False, False
        cert, key = str(tmp / f"{serial}.pem"), str(tmp / f"{serial}.key")
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", cert,
                        "-days", "2", "-subj", f"/CN={serial}"], check=True, capture_output=True)
        self.ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.ctx.load_cert_chain(cert, key)
        self.serial, self.clients, self.ports, self.socks = serial, [], {}, []
        for port, fn in ((MQTT, self.mqtt), (FTPS, self.ftp), (CAM, self.cam)):
            s = socket.create_server(("127.0.0.1", 0))
            self.socks.append(s)
            self.ports[port] = s.getsockname()[1]
            threading.Thread(target=self.serve, args=(s, fn), daemon=True).start()

    def serve(self, srv, fn):
        def one(raw):
            time.sleep(self.slow)
            try:
                with self.ctx.wrap_socket(raw, server_side=True) as c:
                    fn(c)
            except (OSError, EOFError):
                pass
        while True:
            try:
                raw, _ = srv.accept()
            except OSError:
                return
            threading.Thread(target=one, args=(raw,), daemon=True).start()

    @staticmethod
    def exact(c, n):
        b = b""
        while len(b) < n:
            x = c.recv(n - len(b))
            if not x:
                raise EOFError
            b += x
        return b

    def push(self, body, kind="print"):
        t = f"device/{self.serial}/report".encode()
        data = struct.pack(">H", len(t)) + t + json.dumps({kind: body}).encode()
        n, head = len(data), b"\x30"
        while True:
            n, d = n >> 7, n & 127
            head += bytes([d | (128 if n else 0)])
            if not n:
                break
        for c in list(self.clients):
            try:
                with self.one:                       # a test and the printer may both have something to say; never mix their bytes
                    c.sendall(head + data)
            except OSError:
                self.clients.remove(c)

    def mqtt(self, c):
        while True:
            t, n, shift = self.exact(c, 1)[0], 0, 0
            while True:
                b = self.exact(c, 1)[0]
                n |= (b & 127) << shift
                shift += 7
                if b < 128:
                    break
            d = self.exact(c, n)
            if t >> 4 == 1:
                self.logins.append(d)
                ok = self.code.encode() in d
                c.sendall(b"\x20\x02\x00" + (b"\x00" if ok else b"\x05"))
                if not ok:
                    return
            elif t >> 4 == 8:
                self.clients.append(c)
                c.sendall(b"\x90\x03" + d[:2] + b"\x00")
            elif t >> 4 == 12:
                with self.one:
                    c.sendall(b"\xd0\x00")
            elif t >> 4 == 14:
                return
            elif t >> 4 == 3:
                tl = struct.unpack(">H", d[:2])[0]
                rest = d[2 + tl:]
                if self.dies and b"pushall" not in rest:
                    self.got.append(rest)
                    return
                if t & 6:
                    with self.one:
                        c.sendall(b"\x40\x02" + rest[:2])
                    rest = rest[2:]
                (kind, body), = json.loads(rest).items()
                if body["command"] == "pushall":
                    self.push({"command": "push_status", **self.report})
                else:
                    self.got.append(body)
                    bad = {"result": "failed", "reason": "mqtt message verify failed"} if self.signed_only else {"result": "success"}
                    bad = self.answers.get(body["command"], bad)
                    if bad := bad() if callable(bad) else bad:
                        self.push({**body, **bad}, kind)

    def ftp(self, c):
        say = lambda x: c.sendall((x + "\r\n").encode())  # noqa: E731
        say("220 hi")
        f, data = c.makefile("r"), None
        for line in f:
            cmd, _, arg = line.strip().partition(" ")
            if cmd == "PASS":
                say("230 ok" if arg == self.code else "530 no")
            elif cmd == "PASV":
                data = socket.create_server(("127.0.0.1", 0))
                p = data.getsockname()[1]
                say(f"227 ok (127,0,0,1,{p >> 8},{p & 255})")
            elif cmd == "STOR" and self.full:
                data.accept()[0].close()
                say("553 Could not create file.")
            elif cmd == "STOR":
                raw, _ = data.accept()
                say("150 go")
                with self.ctx.wrap_socket(raw, server_side=True) as d:
                    if not d.session_reused:                 # as strict as a real one
                        say("522 SSL connection failed: session reuse required")
                        continue
                    buf = b""
                    try:
                        while x := d.recv(65536):
                            buf += x
                        if not self.rude:
                            d.unwrap()
                    except ssl.SSLEOFError:                  # a real H3C refuses a file that ends without a goodbye
                        say("426 Failure reading network stream.")
                        continue
                self.files[arg] = buf
                say("226 done")
            elif cmd == "SIZE":
                say(f"213 {len(self.files[arg])}" if arg in self.files else "550 no such file")
            elif cmd == "CWD":
                folder = arg.rstrip("/") + "/"
                say("250 ok" if arg == "/" or any(p.startswith(folder) for p in self.files) else "550 no such folder")
            elif cmd in ("LIST", "RETR"):
                here = [(p[len(folder):], b) for p, b in self.files.items() if p.startswith(folder)] if cmd == "LIST" else []
                text = "".join(f"-rw-r--r--    1 0        0        {len(b):>9} Dec 30 12:00 {n}\r\n" for n, b in here if "/" not in n)
                raw, _ = data.accept()
                say("150 go")
                with self.ctx.wrap_socket(raw, server_side=True) as d:
                    d.sendall(text.encode() if cmd == "LIST" else self.files[arg])
                    d.unwrap()
                say("226 done")
            elif cmd == "DELE":
                say("250 gone" if self.files.pop(arg, None) is not None else "550 no such file")
            else:
                say({"USER": "331 pw"}.get(cmd, "200 ok"))

    def cam(self, c):
        h = self.exact(c, 16)
        if h[:8] == struct.pack("<2I", 16, 0x0101013F):
            return self.storage(c)
        h += self.exact(c, 64)
        assert struct.unpack("<4I", h[:16]) == (0x40, 0x3000, 0, 0)
        if h[48:].rstrip(b"\0").decode() != self.code:
            return
        while True:
            c.sendall(struct.pack("<4I", len(JPEG), 0, 1, 0) + JPEG)
            time.sleep(0.02)

    def storage(self, c):
        """The file service: a login, a setup, then an upload in parts with one answer at the end."""
        def say(d):
            b = json.dumps(d).encode()
            c.sendall(struct.pack("<4I", len(b), 0x0002013F, 0, 0) + b)

        def hear():
            n, kind, _, _ = struct.unpack("<4I", self.exact(c, 16))
            assert kind == 0x0102013F
            j, _, data = self.exact(c, n).partition(b"\n\n")
            return json.loads(j), data
        assert self.exact(c, 16) == struct.pack("<8s8s", b"bblp", self.code.encode())
        c.sendall(struct.pack("<4I", 4, 0x0001013F, 0, 0) + b"\0" * 4)
        assert hear()[0]["mtype"] == 12291
        say({"mtype": 12291, "sequence": 0, "result": 0, "reply": {}})
        while True:
            m, _ = hear()
            q, r = m["sequence"], m["req"]
            say({"cmdtype": 256, "notify": {}})                    # a notice in between is normal
            if m["cmdtype"] == 7:
                say({"sequence": q, "result": 0, "reply": {"storage": ["emmc", "udisk"]}})
            elif m["cmdtype"] == 1:
                say({"sequence": q, "result": 0, "reply": {"file_lists": [{"name": n, "path": "/userdata/" + n, "size": len(b), "time": 1} for n, b in self.files.items()]}})
            elif self.full:
                say({"sequence": q, "result": 20})
            else:
                say({"sequence": q, "result": 1, "reply": {"chunk_size": 255, "offset": 0}})
                buf = b""
                while len(buf) < r["total"]:
                    p, data = hear()
                    assert (p["sequence"], p["req"]["offset"], p["req"]["size"]) == (q, len(buf), len(data))
                    buf += data
                assert p["req"]["file_md5"] == hashlib.md5(buf).hexdigest()
                self.files[r["path"]] = buf
                say({"sequence": q, "result": 0})

    def close(self):
        for s in self.socks:
            s.close()


@pytest.fixture
def fake(tmp_path, monkeypatch):
    f = FakePrinter(tmp_path)
    save(f)
    yield f
    printer._sent = 0.0
    while printer._cooling:                                 # a timer left behind would hold up the update tests
        printer._cooling.popitem()[1].cancel()
    printer.close_all()
    f.close()


def save(f, name="Small", model="a1", code=CODE, allow_start=True, serial=SERIAL):
    printer.save_printer(name, model, "127.0.0.1", serial, code, allow_start=allow_start)
    cfg = printer.load_config()
    cfg["printers"][name]["ports"] = f.ports
    printer._write(cfg)


def job(tmp_path, model="A1", material="PLA"):
    j = tmp_path / "jobs" / "thing"
    j.mkdir(parents=True)
    (j / "print.gcode.3mf").write_bytes(b"sliced" * 50_000)
    (j / "plan.json").write_text(json.dumps({"printer": model, "material": material}))
    return j


# ---- reading reports

def test_partial_reports_merge_and_emptied_slots_clear():
    s = state.merge(a1_report(), {"mc_percent": 5, "ams": {"tray_exist_bits": "2", "ams": [{"id": "0", "tray": [{"id": "0"}]}]}})
    f = state.summary(s)["filaments"]
    assert [x["loaded"] for x in f] == [False, True, False, False]
    assert f[1]["material"] == "PETG" and f[1]["color"] == "#112233" and f[1]["remaining_percent"] is None
    assert "material" not in f[0]


def test_unknown_weights_and_finished_prints_read_plainly():
    r = a1_report(gcode_state="FINISH")
    r["ams"]["tray_now"] = "0"
    r["ams"]["ams"][0]["tray"][0]["tray_weight"] = "-1"
    s = state.summary(r)
    assert s["filaments"][0]["active"] and s["filaments"][0]["spool_grams"] is None
    assert "last used" in state.describe_filaments(s)
    assert "in use" in state.describe_filaments(state.summary({**r, "gcode_state": "RUNNING"}))


def h3c_report(**k):
    trays = [spool(i, "PETG" if i in (0, 1, 5) else "PLA") for i in range(9)]
    return {"gcode_state": "RUNNING", "mc_percent": 40, "mc_remaining_time": 95, "layer_num": 3, "total_layer_num": 90,
         "device": {"extruder": {"state": 1, "info": [{"id": 0, "temp": (245 << 16) | 244, "snow": (32 << 8) | 5}]},
                    "bed": {"info": {"temp": (70 << 16) | 69}}, "ctc": {"info": {"temp": 31}}},
         "ams": {"tray_exist_bits": hex(0b011111111 << 28)[2:], "ams": [{"id": "32", "info": "E06", "tray": trays, "zone_info": [
             {"zone_id": 0, "zone_slots": [0, 1, 2, 3, 4, 6, 8], "humidity_raw": "41", "dry_time": 0},
             {"zone_id": 1, "zone_slots": [5, 7], "humidity_raw": "20", "dry_time": 600}]}]}, **k}


def test_h3c_nine_slots_zones_and_packed_temperatures():
    s = state.summary(h3c_report())
    assert s["temps"] == {"nozzle": [244, 245], "bed": [69, 70], "chamber": [31, 0]}
    assert len(s["filaments"]) == 9 and not s["filaments"][8]["loaded"]
    assert [f["label"] for f in s["filaments"] if f["active"]] == ["Slot 6"]
    assert s["filament_units"][0]["zones"][1]["slots"] == [6, 8]
    assert "Drying slots 6, 8: 600 minutes left" in state.describe_filaments(s)
    assert "about 1h 35m left, layer 3 of 90" in s["text"]


def test_the_last_jobs_layer_is_not_shown_while_getting_ready():
    s = state.summary(h3c_report(gcode_state="PREPARE", layer_num=278, total_layer_num=18))
    assert s["layer"] is None and "278" not in s["text"]
    assert state.summary(h3c_report(layer_num=278, total_layer_num=18))["layer"] is None


def test_problem_codes_link_to_bambus_page():
    p = state.problems({"hms": [{"attr": 0x05000500, "code": 0x00010007}], "print_error": 0x05004003})
    assert p[1]["code"] == "0500_0500_0001_0007" and p[1]["level"] == "fatal"
    assert p[0]["code"] == "0500-4003"


def test_problems_are_told_in_bambus_words(tmp_path, monkeypatch):
    (tmp_path / "hms").mkdir()
    (tmp_path / "hms" / "hms_en_32X.json").write_text(json.dumps({"data": {
        "device_hms": {"en": [{"ecode": "2A00210000020012", "intro": "Slot 2 feeding failed. Please scan the QR code to view the wiki for troubleshooting."}]},
        "device_error": {"en": [{"ecode": "2A018006", "intro": "The spool is stuck. Then tap \"Continue\"."}]}}}))
    monkeypatch.setenv("STUDIO3D_BBL_PROFILES", str(tmp_path / "profiles" / "BBL"))
    r = {"gcode_state": "PAUSE", "hms": [{"attr": 0x2A002100, "code": 0x00020012}], "print_error": 0x2A018006}
    assert [x["help"] for x in state.problems(r, "32X000000000000000")] == ['The spool is stuck. Then tap "Continue".', "Slot 2 feeding failed."]
    assert "Read the message" in state.problems(r, "039000000000000")[0]["help"] and state.problems(r)[1]["help"].startswith("http")
    assert "The spool is stuck" in state.summary(r, "32X000000000000000")["text"]


def test_empty_report_does_not_crash():
    assert state.summary({})["state_text"] == "Unknown"


def test_discovery_reads_announcements_only():
    msg = (b"NOTIFY * HTTP/1.1\r\nNT: urn:bambulab-com:device:3dprinter:1\r\nUSN: 32X123\r\nLocation: 10.0.0.9\r\n"
           b"DevModel.bambu.com: N10\r\nDevName.bambu.com: Big One\r\nDevConnect.bambu.com: cloud\r\n")
    assert parse(msg, "10.0.0.5") == {"name": "Big One", "serial": "32X123", "host": "10.0.0.5", "model": "h3c",
                                      "model_code": "N10", "network_mode": "cloud"}
    assert parse(b"NOTIFY * HTTP/1.1\r\nNT: upnp:rootdevice\r\nUSN: x\r\n", "10.0.0.5") is None


def test_an_address_is_enough_to_identify_a_printer(fake, monkeypatch):
    before = len(fake.logins)
    p = finder.identify("127.0.0.1", fake.ports[MQTT])
    assert (p["serial"], p["model"]) == (SERIAL, "a1") and len(fake.logins) == before
    with socket.create_server(("127.0.0.1", 0)) as other:
        assert finder.identify("127.0.0.1", other.getsockname()[1], 0.5) is None
    with pytest.raises(ValueError, match="home network"):
        finder.at("8.8.8.8")
    with pytest.raises(ValueError, match="looks like"):
        finder.at("printer; rm")


def test_a_slow_printer_with_a_long_serial_is_found_and_connects(tmp_path):
    """The first real H3C has an 18-character serial number; the first real A1 took over a second to introduce itself."""
    long = "32X" + "A9A99A9A9999999"
    f = FakePrinter(tmp_path, serial=long)
    f.slow = 1.3
    try:
        p = finder.identify("127.0.0.1", f.ports[MQTT], reach=1.0)
        assert (p["serial"], p["model"]) == (long, "h3c")
        save(f, "Long", "h3c", serial=p["serial"])
        assert printer.read("Long", "status")
    finally:
        printer.close_all()
        f.close()


def test_finding_works_without_announcements(monkeypatch, language):
    if language == "rust":
        pytest.skip("rust/printers/src/discover.rs has its own")
    monkeypatch.setattr(finder, "listen", lambda: [])
    monkeypatch.setattr(finder.os.path, "exists", lambda p: True)          # as inside Docker
    asked = []

    def fake_identify(host, port, reach):
        asked.append(host)
        return {"name": "H3C", "serial": "32X" + "0" * 12, "host": host, "model": "h3c"} if host == "192.168.7.40" else None
    monkeypatch.setattr(finder, "identify", fake_identify)
    assert [p["host"] for p in finder.find(("192.168.7.2",))] == ["192.168.7.40"] and len(asked) == 254
    monkeypatch.setattr(finder, "listen", lambda: [{"name": "Big One", "serial": "32X" + "0" * 12, "host": "192.168.7.40", "model": None}])
    assert [(p["name"], p["model"]) for p in finder.find(("192.168.7.2",))] == [("Big One", "h3c")]


def test_tests_never_reach_the_real_settings(monkeypatch, tmp_path):
    monkeypatch.setattr(sys, "platform", "darwin")
    assert printer._cfg_path().startswith(str(tmp_path))


# ---- the live link

def test_status_filaments_and_updates(fake):
    assert printer.read("Small", "status")["state_text"] == "Ready"
    assert "Slot 2: PETG #112233" in printer.read("Small", "filaments")["text"]
    l = printer.link("Small")
    v = l.version
    fake.push({"command": "push_status", "gcode_state": "RUNNING", "mc_percent": 7})
    assert l.wait_change(v, 5) != v
    s = printer.read("Small", "status")
    assert s["progress_percent"] == 7 and s["filaments"][0]["loaded"]
    assert CODE not in json.dumps(s) and printer.link("Small") is l


def test_a_dropped_connection_comes_back(fake):
    l = printer.link("Small")
    v = l.version
    for c in list(fake.clients):
        c.shutdown(socket.SHUT_RDWR)
    fake.clients.clear()
    end = time.time() + 10
    while time.time() < end and not (l.version > v and l.online):
        time.sleep(.05)
    assert l.online and l.version > v
    printer.control("Small", "light", "on")
    assert len(fake.got) == 1 and printer.link("Small") is l


def test_a_command_is_never_sent_twice(fake):
    """A second "start printing" would be worse than none."""
    l = printer.link("Small")
    v, fake.dies = l.version, True
    with pytest.raises(PrinterError, match="did not confirm"):
        l.command("print", "project_file", {}, timeout=1)
    end = time.time() + 10
    while time.time() < end and l.version == v:
        time.sleep(.05)
    time.sleep(.3)
    assert l.online and len(fake.got) == 1


def test_many_at_once(fake):
    l, said = printer.link("Small"), []

    def ask(n):
        said.append(l.command("print", "x", {"n": n, "pad": "é" * n * 40})["n"])
    ts = [threading.Thread(target=ask, args=(n,)) for n in range(40)]
    [t.start() for t in ts]
    fake.push({"command": "push_status", "gcode_state": "RUNNING"})
    [t.join(20) for t in ts]
    assert sorted(said) == list(range(40))
    wait_for(lambda: l.summary()["state"] == "RUNNING")


def test_every_printer_at_a_glance_without_waiting(fake):
    cfg = printer.load_config()
    cfg["printers"]["Off"] = {**cfg["printers"]["Small"], "ports": {"8883": 1}}
    printer._write(cfg)
    printer.read("Small", "status")
    fake.push({"command": "push_status", "gcode_state": "RUNNING", "mc_percent": 7, "mc_remaining_time": 12})
    end = time.time() + 5
    while time.time() < end and not printer.now()[0]["busy"]:
        time.sleep(.05)
    t = time.time()
    small, off = printer.now()
    assert time.time() - t < 1
    assert (small["progress_percent"], small["minutes_left"], small["online"]) == (7, 12, True)
    assert not off["online"] and not off["busy"]


def test_a_report_asks_the_printer_nothing(fake):
    printer.read("Small", "status")
    assert printer.facts() == [{"model": "a1", "state": "Ready", "firmware": None}]
    l = printer.link("Small")
    for version, kept in (("01.04.00.00", "01.04.00.00"), (SERIAL, None)):
        v = l.version
        fake.push({"command": "push_status", "upgrade_state": {"new_ver_list": [{"name": "ota", "cur_ver": version, "new_ver": "01.05.00.00"}]}})
        assert l.wait_change(v, 5) != v
        assert printer.facts() == [{"model": "a1", "state": "Ready", "firmware": kept}]
    assert fake.got == []


def test_a_silent_printer_does_not_hold_up_another(fake):
    with socket.create_server(("127.0.0.1", 0)) as silent:          # accepts, then says nothing
        save(fake, "Off")
        cfg = printer.load_config()
        cfg["printers"]["Off"]["ports"] = {str(MQTT): silent.getsockname()[1]}
        printer._write(cfg)

        def try_it():
            try:
                printer.link("Off")
            except PrinterError:
                pass
        t = threading.Thread(target=try_it, daemon=True)
        t.start()
        time.sleep(0.3)
        began = time.monotonic()
        printer.read("Small", "status")
        assert time.monotonic() - began < 3 and t.is_alive()
    t.join(15)


def test_wrong_code_and_wrong_serial_are_explained(fake):
    save(fake, "Bad", code="nope")
    with pytest.raises(PrinterError, match="access code"):
        printer.link("Bad")
    save(fake, "Other", serial="039SOMEONEELSE")
    before = len(fake.logins)
    with pytest.raises(PrinterError, match="serial number"):
        printer.link("Other")
    assert len(fake.logins) == before


def test_impostor_never_sees_the_access_code(fake, tmp_path):
    printer.read("Small", "status")
    printer.close_all()
    (tmp_path / "evil").mkdir()
    evil = FakePrinter(tmp_path / "evil")          # same serial in its certificate, different key
    cfg = printer.load_config()
    cfg["printers"]["Small"]["ports"] = evil.ports
    printer._write(cfg)
    with pytest.raises(PrinterError, match="not the printer you saved"):
        printer.read("Small", "status")
    assert evil.logins == []
    evil.close()


def test_controls_check_state_and_wait_for_the_printer(fake):
    with pytest.raises(PrinterError, match="nothing to pause"):
        printer.control("Small", "pause")
    printer.control("Small", "light", "on")
    fake.push({"command": "push_status", "gcode_state": "RUNNING"})
    printer.link("Small").wait_change(1, 5)
    printer.control("Small", "speed", "silent")
    printer.control("Small", "pause")
    assert [g["command"] for g in fake.got] == ["ledctrl", "print_speed", "pause"] and fake.got[1]["param"] == "1"
    with pytest.raises(ValueError):
        printer.control("Small", "gcode", "M104 S300")
    fake.signed_only = True
    with pytest.raises(PrinterError, match="Developer Mode"):
        printer.control("Small", "cancel")


def test_heating_and_moving_stay_inside_limits(fake):
    for bad in (("nozzle", 500), ("bed", 130), ("nozzle", True), ("move", {"axis": "X", "mm": 50}), ("fan", {"fan": "side", "percent": 50}),
                ("gcode", "M104 S300")):
        with pytest.raises(ValueError):
            printer.hands_on("Small", *bad)
    assert fake.got == []
    printer.hands_on("Small", "nozzle", 200)
    printer.hands_on("Small", "bed", 0)
    printer.hands_on("Small", "move", {"axis": "Z", "mm": 10})
    assert [g["param"].strip() for g in fake.got[:2]] == ["M104 S200", "M140 S0"] and "G1 Z-10.0 F900" in fake.got[2]["param"]
    assert printer.unfinished() is None                     # an update may go ahead: heat still goes off afterwards
    printer.hands_on("Small", "nozzle", 0)
    assert printer.unfinished() is None                        # nothing left to switch off
    printer.hands_on("Small", "load", [0, 1])
    assert fake.got[-1]["target"] == 1 and fake.got[-1]["slot_id"] == 1
    fake.push({"command": "push_status", "gcode_state": "RUNNING"})
    printer.link("Small").wait_change(1, 5)
    with pytest.raises(PrinterError, match="print is over"):
        printer.hands_on("Small", "nozzle", 200)


def test_nothing_starts_while_the_app_is_replaced(fake, tmp_path):
    j = str(job(tmp_path))
    printer.hold(True)
    try:
        for go in (lambda: printer.start(j), lambda: printer.request_start("Small", j), lambda: printer.hands_on("Small", "bed", 60)):
            with pytest.raises(PrinterError, match="being updated"):
                go()
    finally:
        printer.hold(False)
    assert fake.got == [] and printer.unfinished() is None
    printer.read("Small", "status")
    l = printer.link("Small")
    for state_, busy in (("RUNNING", True), ("IDLE", False)):
        seen = l.version
        fake.push({"command": "push_status", "gcode_state": state_})
        l.wait_change(seen, 5)
        assert l.summary()["busy"] is busy and printer.unfinished() is None            # a print that runs goes on without us
    printer.approve(j, printer.request_start("Small", j)["ticket"])
    printer.start(j)
    assert printer.unfinished() == "a print that is being sent"            # until the printer itself says that it prints


def test_only_the_person_can_read_the_file(fake):
    printer.allow("Small", False)
    assert os.stat(printer._cfg_path()).st_mode & 0o777 == 0o600 and printer.list_printers()[0]["allow_start"] is False
    with pytest.raises(ValueError, match="saved printers: .*Small"):
        printer.allow("Nope", True)
    printer.read("Small", "status")
    assert printer.load_config()["printers"]["Small"]["pins"].keys() == {"8883"}


def forget():
    """What a restart does to what is only in memory."""
    while printer._cooling:
        printer._cooling.popitem()[1].cancel()


def notes(file):
    path = os.path.join(printer.config_dir(), file)
    if not os.path.exists(path):
        return {}
    assert os.stat(path).st_mode & 0o777 == 0o600
    return json.load(open(path))


def leave(file, name, value):
    """As a program that was killed left it."""
    json.dump({name: value}, open(os.open(os.path.join(printer.config_dir(), file), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w"))


def wait_for(ok, seconds=10):
    end = time.time() + seconds
    while not ok():
        assert time.time() < end, "waited too long"
        time.sleep(0.05)


def test_heat_goes_off_even_when_the_app_restarts_in_between(fake):
    printer.hands_on("Small", "nozzle", 200)
    printer.hands_on("Small", "bed", 60)
    kept = notes("cooling.json")["Small"]
    assert all(0 < printer.HEAT_MINUTES * 60 - (kept[x] - time.time()) < 20 for x in ("nozzle", "bed"))
    forget()
    leave("cooling.json", "Small", {"nozzle": time.time() - 500, "bed": kept["bed"]})        # it was away for a while
    fake.got.clear()
    printer.recover()
    wait_for(lambda: fake.got)
    assert fake.got[0]["param"].strip() == "M104 S0"
    wait_for(lambda: "nozzle" not in notes("cooling.json").get("Small", {}))
    assert "bed" in notes("cooling.json")["Small"] and len(fake.got) == 1                     # the bed's turn comes later
    printer.hands_on("Small", "bed", 0)
    assert "Small" not in notes("cooling.json") and printer.unfinished() is None


def test_heat_is_tried_again_when_the_printer_is_out_of_reach(fake):
    printer.read("Small", "status")
    leave("cooling.json", "Small", {"nozzle": 5})
    printer.close_all()
    cfg = printer.load_config()
    cfg["printers"]["Small"]["ports"] = {MQTT: 1}
    printer._write(cfg)
    printer.recover()
    wait_for(lambda: notes("cooling.json")["Small"]["nozzle"] > time.time() + 50)
    assert printer.unfinished() is None                     # an update may go ahead: heat still goes off afterwards
    printer.remove_printer("Small")
    printer.recover()                                       # nobody can switch it off any more
    leave("cooling.json", "Small", {"nozzle": 5})
    printer.recover()
    wait_for(lambda: notes("cooling.json") == {})


def test_heat_is_left_alone_when_a_print_runs_after_the_restart(fake):
    printer.hands_on("Small", "nozzle", 200)
    forget()
    leave("cooling.json", "Small", {"nozzle": time.time()})
    fake.report["gcode_state"] = "RUNNING"
    printer.close_all()
    fake.got.clear()
    printer.recover()
    wait_for(lambda: "Small" not in notes("cooling.json"))
    assert fake.got == []


@pytest.mark.parametrize("step,started", [("file", "no"), ("start", "unclear")])
def test_a_print_cut_off_while_it_was_sent_is_told_and_never_sent_again(fake, step, started):
    leave("sending.json", "Small", {"printer": "Small", "job": "thing", "title": "thing", "at": 5, "step": step})
    assert printer.cut_off() == []                          # only the app itself looks, when it starts
    printer.recover()
    assert [(x["printer"], x["title"], x["started"]) for x in printer.cut_off()] == [("Small", "thing", started)]
    assert fake.got == [] and fake.files == {}
    printer.seen_cut_off("Small")
    printer.recover()
    assert printer.cut_off() == []


def test_a_cut_off_print_that_did_start_needs_no_word(fake):
    leave("sending.json", "Small", {"printer": "Small", "job": "thing", "title": "thing", "at": 5, "step": "start"})
    printer.recover()
    fake.report.update(gcode_state="RUNNING", subtask_name="thing")
    printer.close_all()
    printer.link("Small").wait_change(0, 5)
    wait_for(lambda: printer.cut_off() == [])
    assert notes("sending.json") == {}


@pytest.mark.parametrize("no,left", [({"result": "failed", "reason": "no"}, ("", [])), (None, ("thing", [{"slot": "0:0", "grams": 7.0}]))])
def test_filament_is_expected_before_the_start_and_taken_back_on_a_no(fake, tmp_path, monkeypatch, language, no, left):
    from studio3d.spools import store

    def expected():
        with store.db() as c:
            return [(x["title"], json.loads(x["usage"])) for x in c.execute("SELECT * FROM prints WHERE state='expected'")]
    j = job(tmp_path)
    with zipfile.ZipFile(j / "print.gcode.3mf", "w") as z:
        z.writestr("Metadata/slice_info.config", '<config><plate><metadata key="index" value="1"/><filament id="1" used_g="7"/></plate></config>')
    seen = []

    def answer():
        sending = notes("sending.json")["Small"]
        seen.append((sending["printer"], sending["job"], sending["title"], sending["step"], len(fake.files)))
        return no
    fake.answers["project_file"] = answer
    printer.approve(str(j), printer.request_start("Small", str(j))["ticket"])
    if language == "python":                                # its answer never comes; half a minute is long enough to wait once
        l = printer.link("Small")
        ask = l.command
        monkeypatch.setattr(l, "command", lambda kind, command, body, timeout: ask(kind, command, body, 2))
    with pytest.raises(PrinterError, match="refused: no" if no else "did not confirm"):
        printer.start(str(j))
    assert seen == [("Small", "thing", "thing", "start", 1)] and notes("sending.json") == {}
    assert expected() == [left]                             # without an answer it may well be printing, so it still counts
    with pytest.raises((PermissionError, PrinterError)):
        printer.start(str(j))                               # one yes, one attempt
    assert len(seen) == 1 and not [f for f in os.listdir(j) if f.endswith(".new")]


def test_a_print_that_is_cut_off_while_its_file_goes_over(fake, tmp_path):
    fake.full = True
    j = str(job(tmp_path))
    printer.approve(j, printer.request_start("Small", j)["ticket"])
    with pytest.raises(PrinterError):
        printer.start(j)
    assert notes("sending.json") == {} and fake.got == []   # the person got an answer, so there is nothing to tell later
    with pytest.raises(PermissionError, match="has not approved"):
        printer.start(j)


def test_newer_printers_get_the_newer_commands(fake):
    save(fake, "Big", model="h3c")
    fake.report.update(fun=hex(1 << 32 | 1 << 38 | 1 << 39)[2:], device={"extruder": {"state": 0x11, "info": []}, "airduct": {"modeCur": 0}})
    for a in (("nozzle", 220), ("bed", 60), ("fan", {"fan": "side", "percent": 50}), ("home", None), ("move", {"axis": "Y", "mm": -1})):
        printer.hands_on("Big", *a)
    assert [g["command"] for g in fake.got] == ["set_nozzle_temp", "set_bed_temp", "set_fan", "back_to_center", "xyz_ctrl"]
    assert fake.got[0]["extruder_index"] == 1 and fake.got[2]["speed"] == 50 and fake.got[4]["dir"] == -1


def test_set_filament(fake):
    printer.set_filament("Small", 0, 0, "petg", "#aabbcc")
    assert fake.got[0]["tray_color"] == "AABBCCFF" and fake.got[0]["tray_info_idx"] == "GFG99"
    with pytest.raises(PrinterError, match="empty"):
        printer.set_filament("Small", 0, 3, "PLA", "#aabbcc")


def test_camera_picture(fake, tmp_path):
    p = printer.read("Small", "camera", str(tmp_path / "c.jpg"))["path"]
    with open(p, "rb") as f:
        assert f.read() == JPEG


def test_h3c_without_local_camera_says_so(fake):
    save(fake, "Big", model="h3c")
    with pytest.raises(PrinterError, match="LAN Only Liveview"):
        printer.read("Big", "camera")


# ---- starting a print

def test_access_code_is_private(fake):
    assert os.stat(printer._cfg_path()).st_mode & 0o777 == 0o600
    assert CODE not in json.dumps(printer.list_printers())


def test_print_needs_permission_and_approval_and_happens_once(fake, tmp_path):
    j = str(job(tmp_path))
    save(fake, allow_start=False)
    with pytest.raises(PermissionError, match="off for this printer"):
        printer.request_start("Small", j)
    save(fake)
    t = printer.request_start("Small", j)
    assert t["filament"]["label"] == "Slot 1"
    with pytest.raises(PermissionError, match="not approved"):
        printer.start(j)
    with pytest.raises(PermissionError):
        printer.approve(j, "wrong")
    assert fake.got == [] and fake.files == {}
    printer.approve(j, t["ticket"])
    printer.start(j)
    (path, data), = fake.files.items()
    g, = fake.got
    assert data == b"sliced" * 50_000 and g["command"] == "project_file"
    assert g["url"] == "file:///sdcard" + path
    assert g["ams_mapping"] == [0] and g["use_ams"] is True
    with pytest.raises(PermissionError):
        printer.start(j)


def test_changes_after_approval_stop_the_print(fake, tmp_path):
    d = job(tmp_path)
    j = str(d)
    t = printer.request_start("Small", j)
    printer.approve(j, t["ticket"])
    (d / "print.gcode.3mf").write_bytes(b"swapped")
    with pytest.raises(PermissionError, match="changed"):
        printer.start(j)
    t = printer.request_start("Small", j)
    printer.approve(j, t["ticket"])
    fake.push({"command": "push_status", "gcode_state": "RUNNING"})
    printer.link("Small").wait_change(1, 5)
    with pytest.raises(PrinterError, match="busy"):
        printer.start(j)
    assert fake.got == [] and fake.files == {}


def test_filament_must_match_and_be_unambiguous(fake, tmp_path):
    d = job(tmp_path, material="PETG")
    fake.report["ams"]["tray_exist_bits"] = "7"
    fake.report["ams"]["ams"][0]["tray"][2] = spool(2, "PETG")
    with pytest.raises(PrinterError, match="choose a slot"):
        printer.request_start("Small", str(d))
    assert printer.request_start("Small", str(d), [0, 2])["filament"]["label"] == "Slot 3"
    with pytest.raises(PrinterError, match="does not hold"):
        printer.request_start("Small", str(d), [0, 0])


def test_h3c_print_uses_its_own_slot_numbers_and_checks_the_hotend(fake, tmp_path):
    save(fake, "Big", model="h3c")
    rack = [{"id": 16 + i, "diameter": "0.6" if i == 0 else "0.4"} for i in range(9)]
    fake.report = h3c_report(gcode_state="IDLE")
    fake.report["device"]["nozzle"] = {"info": rack}
    j = str(job(tmp_path, "H3C", "PETG"))
    with pytest.raises(PrinterError, match="0.6 mm"):
        printer.request_start("Big", j, [32, 0])
    printer.approve(j, printer.request_start("Big", j, [32, 5])["ticket"])
    printer.start(j)
    g, = fake.got
    assert g["ams_mapping"] == [33] and g["ams_mapping2"] == [{"ams_id": 32, "slot_id": 5}]
    assert g["url"].startswith("ftp:///thing-")


def test_each_color_gets_its_own_slot(fake, tmp_path):
    from studio3d.spools import store
    save(fake, "Big", model="h3c")
    fake.report = h3c_report(gcode_state="IDLE")
    trays = fake.report["ams"]["ams"][0]["tray"]
    trays[0]["tray_color"], trays[1]["tray_color"], trays[5]["tray_color"] = "FFFFFFFF", "042F56FF", "000000FF"
    j = job(tmp_path, "H3C", "PETG")
    colored = [{"filament": 1, "color": "#042f56", "material": "PETG", "slot": None, "tuned_for": None},
               {"filament": 3, "color": "#fafafa", "material": "PETG", "slot": None, "tuned_for": None}]
    (j / "plan.json").write_text(json.dumps({"printer": "H3C", "material": "PETG", "colors": colored, "filaments_in_file": 3}))
    info = '<config><plate><metadata key="index" value="1"/><filament id="1" type="PETG" used_g="2"/><filament id="3" type="PETG" used_g="5"/></plate></config>'
    with zipfile.ZipFile(j / "print.gcode.3mf", "w") as z:
        z.writestr("Metadata/slice_info.config", info)
    t = printer.request_start("Big", str(j))
    assert [m["slot"] for m in t["filaments"]] == [[32, 1], [32, 0]] and "warning" not in t                    # by color, in any order
    assert [m["label"] for m in printer.waiting(str(j))["filaments"]] == ["Slot 2", "Slot 1"]
    with pytest.raises(PrinterError, match="one slot"):
        printer.request_start("Big", str(j), slots={"1": [32, 0], "3": [32, 0]})
    with pytest.raises(PrinterError, match="does not hold"):
        printer.request_start("Big", str(j), slots={"1": [32, 3]})
    t = printer.request_start("Big", str(j), slots={"1": [32, 5]})
    assert [m["slot"] for m in t["filaments"]] == [[32, 5], [32, 0]] and "not the color" in t["warning"]        # black for navy
    t = printer.request_start("Big", str(j))
    printer.approve(str(j), t["ticket"])
    printer.start(str(j))
    g, = fake.got
    assert g["ams_mapping"] == [29, -1, 28] and g["use_ams"] is True
    assert g["ams_mapping2"] == [{"ams_id": 32, "slot_id": 1}, {"ams_id": 255, "slot_id": 255}, {"ams_id": 32, "slot_id": 0}]
    with store.db() as c:
        assert json.loads(c.execute("SELECT usage FROM prints WHERE state='expected'").fetchone()["usage"]) == [{"slot": "32:1", "grams": 2.0}, {"slot": "32:0", "grams": 5.0}]
    trays[0]["tray_type"] = "PLA"
    fake.push(fake.report | {"command": "push_status"})
    time.sleep(.3)
    with pytest.raises(PrinterError, match="does not hold"):
        printer.request_start("Big", str(j), slots={"1": [32, 5], "3": [32, 0]})


def test_no_usb_drive_is_said_before_printing(fake, tmp_path):
    """The first real print failed with "553 Could not create file": the H3C had no USB drive."""
    save(fake, "Big", model="h3c")
    fake.report = {**h3c_report(gcode_state="IDLE"), "sdcard": False, "home_flag": -1066965872}
    assert "USB drive" in printer.summary("Big")["storage_help"]
    j = str(job(tmp_path, "H3C", "PETG"))
    with pytest.raises(PrinterError, match="USB drive"):
        printer.request_start("Big", j, [32, 5])
    assert state.storage({"sdcard": True, "home_flag": 0x300}) == "unusable" and state.storage({}) is None


def test_without_a_usb_drive_the_printers_own_storage_is_used(fake, tmp_path):
    save(fake, "Big", model="h3c")
    fake.report = {**h3c_report(gcode_state="IDLE"), "sdcard": False, "fun2": "19F833B7F"}
    assert "storage_help" not in printer.summary("Big")
    j = str(job(tmp_path, "H3C", "PETG"))
    t = printer.request_start("Big", j, [32, 5])["ticket"]
    fake.full = True
    printer.approve(j, t)
    with pytest.raises(PrinterError, match="full"):
        printer.start(j)
    assert fake.got == []
    fake.full = False
    printer.approve(j, t)
    printer.start(j)
    (name, data), = fake.files.items()
    g, = fake.got
    assert data == b"sliced" * 50_000 and g["url"] == "brtc://emmc/" + name
    s = printer.link("Big").stored()
    assert s["places"] == ["emmc", "udisk"] and [f["name"] for f in s["files"]] == [name]


def test_a_printer_that_never_says_goodbye_still_gets_the_file(fake, tmp_path):
    fake.rude = True
    p = tmp_path / "x.3mf"
    p.write_bytes(b"x" * 200_000)
    printer.link("Small").upload(str(p), "/x.3mf")
    assert len(fake.files["/x.3mf"]) == 200_000


def test_a_failed_send_can_be_approved_again(fake, tmp_path):
    j = str(job(tmp_path))
    t = printer.request_start("Small", j)["ticket"]
    fake.full = True
    printer.approve(j, t)
    with pytest.raises(PrinterError, match="could not save the file"):
        printer.start(j)
    fake.full = False
    with pytest.raises(PermissionError, match="not approved"):
        printer.start(j)
    printer.approve(j, t)
    printer.start(j)
    assert len(fake.got) == 1


def test_what_goes_wrong_is_in_the_activity_log(fake, tmp_path, monkeypatch):
    from studio3d import journal
    from studio3d.spools import store
    said = []
    monkeypatch.setattr(journal, "note", lambda code, /, printer=None, **k: said.append((code, printer, type(k["error"]).__name__, str(k["error"]))))

    def new():
        got = [x[:3] for x in said]
        said.clear()
        return got
    printer.summary("Small")
    j = str(job(tmp_path))                                  # its file doesn't say how much filament it needs
    t = printer.request_start("Small", j)["ticket"]
    with pytest.raises(PermissionError):
        printer.start(j)
    assert new() == []                                      # a no before anything was sent is not a failure
    fake.full = True
    printer.approve(j, t)
    with pytest.raises(PrinterError):
        printer.start(j)
    assert new() == [("prints.unsent", "Small", "PrinterError")]
    fake.full = False
    printer.approve(j, t)
    printer.start(j)
    [(code, name, kind)] = new()
    assert (code, name) == ("filament.uncounted", "Small") and kind in ("ValueError", "KeyError", "OSError", "BadZipFile")
    for end in ("-wal", "-shm"):
        if os.path.exists(store.db_path() + end):
            os.remove(store.db_path() + end)
    with open(store.db_path(), "wb") as f:
        f.write(b"this is no database" * 500)
    assert printer.summary("Small")["filaments"]            # and the printer still shows
    [(code, name, kind)] = new()
    assert (code, name) == ("filament.unread", "Small") and kind in ("OSError", "DatabaseError")


def test_without_developer_mode_nothing_is_sent(fake, tmp_path):
    fake.report["fun"] = "3EC1AFFF9CFF"           # a printer in normal cloud mode
    assert printer.read("Small", "status")["developer_mode"] is False
    with pytest.raises(PrinterError, match="Developer Mode"):
        printer.control("Small", "light", "on")
    with pytest.raises(PrinterError, match="Developer Mode"):
        printer.request_start("Small", str(job(tmp_path)))
    assert fake.got == []


def test_drying_protects_other_filament(fake):
    save(fake, "Big", model="h3c")
    fake.report = h3c_report(gcode_state="IDLE")           # slot 6 PETG, slot 8 PLA
    with pytest.raises(PrinterError, match="Slot 8 holds PLA"):
        printer.control("Big", "dry", "PETG")
    printer.close_all()
    fake.report["ams"]["ams"][0]["tray"][7] = spool(7, "PETG")
    printer.control("Big", "dry", "PETG")
    printer.control("Big", "dry", "stop")
    on, off = fake.got
    assert (on["ams_id"], on["zone_id"], on["temp"], on["duration"], on["mode"]) == (32, 1, 65, 12, 1)
    assert off["mode"] == 0 and "zone_id" not in off


# ---- through the page and the agent tools

def test_page_streams_status_and_camera(fake, tmp_path, language):
    s = App(0, str(tmp_path / "out"), str(tmp_path))
    door = {**HOME, "X-Engine-Secret": s.secret, "X-Person": "test"}
    threading.Thread(target=s.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{s.server_address[1]}/api/printer/"
    try:
        with urllib.request.urlopen(urllib.request.Request(base + "live?name=Small", headers=door), timeout=10) as r:
            assert json.loads(r.readline()[6:])["state_text"] == "Ready"
        with urllib.request.urlopen(urllib.request.Request(base + "camera.mjpg?name=Small", headers=door), timeout=10) as r:
            assert r.headers["Content-Type"].startswith("multipart/") and b"\xff\xd8" in r.read(400)
        if language == "rust":
            fake.push({"command": "push_status", "subtask_name": "Birthday gift", "net": {"info": [{"ip": 33663168}]}, "upgrade_state": {"sn": SERIAL}})
            time.sleep(.3)
            with urllib.request.urlopen(urllib.request.Request(base + "report?name=Small", headers=door), timeout=10) as r:
                said = r.read().decode()
            assert json.loads(said)["gcode_state"] == "IDLE" and not any(x in said for x in ("Birthday", "33663168", SERIAL, CODE, "127.0.0.1"))
        gone = urllib.request.Request(base + "remove", b'{"name": "Small"}', {**door})
        urllib.request.urlopen(gone, timeout=10).close()
        assert printer.list_printers() == []
    finally:
        s.shutdown()
        s.server_close()


def test_agents_can_read_but_only_request_prints(fake):
    msgs = [{"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "printer_status", "arguments": {"printer": "Small"}}}]
    r = subprocess.run([sys.executable, os.path.join(ROOT, "mcp", "server.py")], input="\n".join(map(json.dumps, msgs)),
                       capture_output=True, text=True, timeout=90)
    a, b = sorted((json.loads(x) for x in r.stdout.splitlines()), key=lambda x: x["id"])      # answered as they finish
    assert not any("approve" in t["name"] for t in a["result"]["tools"])
    assert "Ready" in b["result"]["content"][0]["text"] and CODE not in r.stdout
