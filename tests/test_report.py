"""Reports and ideas: what the app adds holds nothing private, the address fits, and what a person typed gets a last look."""
import json
import os
import re
import shutil
import subprocess
import urllib.parse

import pytest

from studio3d import journal
from studio3d.app.features import report
from studio3d.easy import printer
from test_app import ROOT, pytestmark as needs_web, site  # noqa: F401
from test_log import SECRETS, clean, fresh  # noqa: F401
from test_people import add, first, ok

LINK = os.path.join(ROOT, "web/src/features/report/link.ts")
EVERY = ("admin", "prints", "chat", "credits")
needs_node = pytest.mark.skipif(not shutil.which("node"), reason="needs Node")


def node(code, given):
    r = subprocess.run(["node", "--disable-warning=ExperimentalWarning", "--experimental-strip-types", "--input-type=module", "-e",
                        f"import * as m from {json.dumps(LINK)}; import {{ readFileSync }} from 'node:fs'; const given = JSON.parse(readFileSync(0, 'utf8')); console.log(JSON.stringify({code}))"],
                       input=json.dumps(given), capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
    return json.loads(r.stdout)


def link(kind, values):
    r = node("m.link('https://github.com/someone/something', given.kind, given.values)", {"kind": kind, "values": values})
    return r["url"], dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(r["url"]).query)), r["rest"]


class Connected:
    def __init__(self, version):
        self.version = version

    def command(self, kind, command, timeout):
        assert (kind, command) == ("info", "get_version")
        return {"sn": SECRETS["serial"], "module": [{"name": "esp32", "sw_ver": "09.09.09.09", "sn": SECRETS["serial"]}, {"name": "ota", "sw_ver": self.version, "sn": SECRETS["serial"]}]}


@pytest.fixture
def shop(tmp_path, monkeypatch):
    """Every kind of secret, everywhere it could come from."""
    monkeypatch.setenv("STUDIO3D_VERSION_FILE", str(tmp_path / "v.json"))
    (tmp_path / "v.json").write_text(json.dumps({"revision": "a" * 40, "version": "2026.12.82", "source": SECRETS["host"]}))
    for name, model in ((SECRETS["person"], "h3c"), (SECRETS["host"], "a1"), ("Attic", SECRETS["email"])):
        printer.save_printer(name, model, SECRETS["address"], SECRETS["serial"], SECRETS["access code"])
    monkeypatch.setattr(printer, "now", lambda: [{"name": n, "online": on, "state": state, "state_text": SECRETS["person"], "job": SECRETS["print"]}
                                                 for n, on, state in ((SECRETS["person"], True, "RUNNING"), (SECRETS["host"], True, SECRETS["model"]), ("Attic", False, ""))])
    monkeypatch.setattr(printer, "link", {SECRETS["person"]: Connected("01.02.03.04"), SECRETS["host"]: Connected(SECRETS["serial"])}.get)
    with open(os.path.join(journal.config_dir(), "maker.json"), "w") as f:
        json.dump({"meshy": SECRETS["Meshy key"], "anthropic": SECRETS["Claude key"]}, f)
    journal.begin()
    for who in ("main", "otherfolder1"):
        token = journal.home.set(who)
        for code, c in journal.CODES.items():
            for s in SECRETS.values():
                journal.note(code, printer=SECRETS["person"] if c.whose == "printer" else None, **{k: s for k in {*c.fields, "message"}})
        journal.home.reset(token)
    journal.home.set("otherfolder1")
    journal.note("chat.failed", why="busy")
    journal.home.set("main")
    journal.note("slicing.failed", seconds=12, exit=-9, error=ValueError(SECRETS["model"]))
    journal.note("slicing.finished", seconds=5)
    journal.note("printer.problem", printer=SECRETS["person"], problem="0300-8000", level="print error")
    journal.home.set(None)
    assert journal.flush()


def lines(d):
    return d["details"].split("\n")[1:]


@needs_node
def test_details_hold_nothing_private_and_neither_does_the_address(shop):
    d = report.details("main", EVERY)
    assert set(d) == {"version", "where", "printer", "details"} and d["version"] == "2026.12.82"
    assert re.fullmatch(r"(Docker|Without Docker), (x86-64|ARM64|another processor)", d["where"])
    assert d["printer"] == "H3C, firmware 01.02.03.04, Printing; A1, connected; another printer, not connected"
    assert 0 < len(lines(d)) <= report.MOST
    for x in lines(d):
        assert re.fullmatch(r"- [a-z]+\.[a-z_]+, \d+x, \d{4}-\d\d-\d\d \d\d:\d\d, 2026\.12\.82(, (H3C|A1|another printer))?(, [a-z_]+=[\w .-]+)*", x), x
        assert journal.CODES[x[2:].split(",")[0]].kind != "info"
    url, _, rest = link("problem", {**d, "title": "It stops", "happened": "It stops.", "expected": "It goes on."})
    for said in (json.dumps(d), url, urllib.parse.unquote_plus(url), rest):
        for kind, s in SECRETS.items():
            assert str(s).casefold() not in said.casefold(), kind
        assert "otherfolder1" not in said and "someone else" not in said
    assert not [w for v in d.values() for admin in (True, False) for w in report.look(v, admin)]


def test_only_the_newest_errors_and_alerts(shop):
    seen = "\n".join(lines(report.details("main", EVERY)))
    assert "- printer.problem, 1x, " in seen and "H3C, level=print error, problem=0300-8000" in seen
    assert "slicing.failed, 1x, " in seen and "error=ValueError, exit=-9, seconds=12" in seen
    assert "slicing.finished" not in seen


def test_each_person_adds_only_what_they_may_see(shop):
    who = {"admin": report.details("main", EVERY), "prints": report.details("otherfolder1", ("prints",)), "nothing": report.details("otherfolder1", ()), "new": report.details("newfolder123", ())}
    kinds = {k: {journal.CODES[x[2:].split(",")[0]].whose for x in lines(d)} for k, d in who.items()}
    assert all(d["version"] == "2026.12.82" for d in who.values())
    assert "app" in kinds["admin"] and kinds["prints"] == {"person", "printer"} and kinds["nothing"] == {"person"} and kinds["new"] == set()
    assert who["prints"]["printer"] and not who["nothing"]["printer"] and who["new"] == {**who["new"], "printer": "", "details": ""}


def test_a_broken_log_or_printer_leaves_the_rest(shop, monkeypatch):
    monkeypatch.setattr(journal, "read", lambda *a, **k: (_ for _ in ()).throw(RuntimeError("damaged")))
    monkeypatch.setattr(Connected, "command", lambda *a, **k: 1 / 0)
    d = report.details("main", EVERY)
    assert d["details"] == "The activity log could not be read." and d["printer"].startswith("H3C, Printing; ")


# ---- the last look

HITS = [("ping 192.168.47.9 fails", "an IP address"), ("at http://10.0.0.7:8765/x", "an IP address"), ("fe80::1ff:fe23:4567:890a", "an IP address"),
        ("a4:cf:12:9e:07:5b", "a network device's address"), ("A4-CF-12-9E-07-5B", "a network device's address"), ("see workshop.local", "a network name"),
        ("write to someone@example.org", "an email address"), ("msy_Qk39vLx02", "a key or password"), ("sk-ant-api03-Zz81", "a key or password"),
        ("password: horse1", "a key or password"), ("ghp_abcd1234efgh", "a key or password"), ("Bearer abcdefghijk", "a key or password"),
        ("agent_" + "aB3" * 14, "a key or password"), ("x" + "aB3_" * 9, "a key or password"),
        ("it says 01P00A3B1700999 there", "a serial number"), ("309123456789012", "a serial number"),
        ("the access code is 12345678", "an access code"), ("Code:\n1234 5678", "an access code"), ("12345678 is my password", "an access code")]
MISSES = ["Firmware 01.04.00.00 on my A1", "Version 2026.12.82, 12:34:56 on 2026-12-30", "Code 0300-8000 and HMS 0300_8000_0001_0002", "The access code is wrong", "It took 12345 seconds",
          "commit 859e52a", "a" * 40, "std::vector and a::b", "a task-force disk-image", "layer 212 of 1024 at 220 C, 0.4 mm", "slicing.failed, exit=-9", "@media and a@b", "Straße 😀 100%"]


@pytest.mark.parametrize("admin", (True, False))
def test_what_looks_private_is_named(admin):
    for text, says in HITS:
        assert says in report.look(text, admin), text
    for text in MISSES:
        assert report.look(text, admin) == [], text


def test_this_apps_own_values():
    printer.save_printer("Blue Heron", "a1", "attic-printer", "AB-77", "9f3k2x7q")
    printer.save_printer("A1", "a1", "192.168.47.4", "01P00A3B1700999", "48213377")
    for text, says in (("my  blue heron stops", "a printer's name"), ("open attic-printer now", "a printer's address"), ("it is ab77.", "a serial number"), ("try 9F3K2X7Q", "an access code"),
                       ("try 4821 3377", "an access code"), ("48-21-33-77", "an access code")):
        assert report.look(text, True) == [says], text
    for text in ("My A1 stops", "Blue Herons", "attic-printers", "12345678"):
        assert report.look(text, True) == [], text
    # nobody but an admin can find out a code by asking: right or wrong, the answer is the same
    assert report.look("48213377", False) == report.look("48213378", False) == ["an access code"]
    assert report.look("9f3k2x7q", False) == report.look("ab77", False) == []


# ---- the address

FORMS = {"problem": ["title", "version", "where", "printer", "browser", "happened", "expected", "steps", "details"], "idea": ["title", "want", "why", "how"]}


@needs_node
def test_the_address_fits_and_nothing_is_lost():
    url, q, rest = link("problem", {"title": "A & B", "happened": "50% off\n#2 + x", "expected": "?", "steps": "  "})
    assert q == {"template": "problem.yml", "title": "A & B", "happened": "50% off\n#2 + x", "expected": "?"} and rest == "" and "labels" not in url
    for kind, names in FORMS.items():
        for text in ("😀" * 5000, "\n" * 200 + "x" + "\n%" * 4000, "%" * 9000, "a b " * 3000, "👩‍🚀é漢" * 900, "\ud83d" * 3000):
            for short in ("ok", text[-200:]):
                given = {n: short if n in names[:5] and kind == "problem" else text for n in names}
                url, q, rest = link(kind, given)
                assert len(url) <= 3000 and url.isascii() and set(q) == {"template", *names}
                more = " (continued in the last box)"
                for n in names:
                    want = given[n].replace("\ud83d", "\ufffd")
                    part = q[n].removesuffix(more)
                    assert want.startswith(part) and (part == want or want[len(part):] in rest.replace("\ud83d", "\ufffd")), n
                if short == "ok" and kind == "problem":
                    assert [q[n] for n in names[:5]] == ["ok"] * 5


@needs_node
def test_the_names_match_the_forms():
    forms = node("[m.FORMS, m.LABEL]", None)
    for kind, names in FORMS.items():
        assert {"title", *forms[0][kind]["short"], *forms[0][kind]["long"]} == set(names) <= set(forms[1])
        path = os.path.join(ROOT, ".github/ISSUE_TEMPLATE", f"{kind}.yml")
        if not os.path.exists(path):
            continue
        text = open(path, encoding="utf-8").read()
        found = re.findall(r"^    id: (\w+)\n    attributes:\n      label: (.+)$", text, re.M)
        assert {i for i, _ in found} == set(names[1:]) and all(forms[1][i] == label for i, label in found)
        assert re.findall(r"^    id: (\w+)(?:\n(?!  - ).*)*?\n      required: true", text, re.M) == forms[0][kind]["must"]


# ---- the whole app

@needs_web
def test_people_and_strangers(site, tmp_path):  # noqa: F811
    assert site("/api/report")[0] == 401 and site("/api/report/look", {"boxes": {}})[0] == 401
    me = first(site)
    _, other = add(site, me)
    assert set(ok(site("/api/report", cookie=other))) == {"version", "where", "printer", "details"}
    secret = "my access code is 48213377"
    assert ok(site("/api/report/look", {"boxes": {"title": "x", "steps": secret}}, other)) == {"found": [{"box": "steps", "looks": "an access code"}]}
    for wrong in ({}, {"boxes": [secret]}, {"boxes": {"a": 1}}, {"boxes": {"a": secret * 9000}}):
        status, body, _ = site("/api/report/look", wrong, me)
        assert status == 400 and b"48213377" not in body
    assert site("/api/report/look", {"boxes": {}}, me, X_App="")[0] == 403
    for d, _, files in os.walk(tmp_path):
        for n in files:
            with open(os.path.join(d, n), "rb") as f:
                assert b"48213377" not in f.read(), n
