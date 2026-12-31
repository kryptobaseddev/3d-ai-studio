"""Reports an agent prepared: only with the person's switch, only for that person, and nothing in them that can't be seen."""
import json
import os
import re
import time

import pytest

from conftest import HOME
from studio3d.app import auth, prepared
from studio3d.app.features import report
from studio3d.easy import printer
from test_app import ROOT, pytestmark as needs_web, site  # noqa: F401
from test_mcp import data, engine, talk  # noqa: F401
from test_people import add, first, ok
from test_report import needs_modules, needs_node, node, on_a_device

PROBLEM = {"kind": "problem", "title": "The list stays empty", "happened": "Nothing shows.", "expected": "My prints show."}
IDEA = {"kind": "idea", "title": "A bigger clock", "want": "See the time from afar.", "why": "It is small now."}


def prepare(run, error=False, key=None, **what):
    return data(run(lambda c: c.call_tool("report_prepare", what or PROBLEM), **({"key": key} if key else {})), error=error)


def put(out, n=0, key="k", **more):
    return prepared.add(str(out), key, "Helper", "problem", {k: v for k, v in PROBLEM.items() if k != "kind"} | {"title": f"Report {n}"} | more, True)


# ---- the switch

def test_only_while_a_person_allows_it(engine):
    out = engine.app.out
    assert auth.agents()[0]["reports"] is False
    for on in ("prints", "credits"):                                        # one switch is not the other
        auth.allow(engine.id, on, True)
    says = prepare(engine, error=True)
    assert "only the person can allow this" in says and "/settings/connections" in says and prepared.waiting(out) == []
    auth.allow(engine.id, "reports", True)
    r = prepare(engine)
    [w] = prepared.waiting(out)
    assert r["waits_for_the_person_at"] == f"{engine.base}/report?prepared={w['id']}" and "Nothing was sent" in r["next"] and r["looks_private"] == []
    assert w["agent"] == "Test agent" and w["kind"] == "problem" and w["add"] is True and auth.agents()[0]["did"]["what"] == "Prepared a report"
    auth.allow(engine.id, "reports", False)
    assert "only the person" in prepare(engine, error=True, **IDEA) and len(prepared.waiting(out)) == 1


def test_a_person_with_no_rights_can_allow_it_too(engine):
    auth.allow(engine.id, "reports", True)
    head = {**HOME, "X-May": "", "X-Engine-Secret": engine.app.secret}
    key = auth.new_agent("Other")
    auth.allow(key["id"], "reports", True)
    data(talk(engine.base + "/mcp", key["key"], lambda c: c.call_tool("report_prepare", IDEA), **head))
    assert [w["agent"] for w in prepared.waiting(engine.app.out)] == ["Other"]


def test_an_agent_can_only_add(engine):
    assert [n for n in engine.app.agents.tools if "report" in n] == ["report_prepare"]
    about = engine.app.agents.tools["report_prepare"].description
    assert all(x in about for x in ("activity_log", "EVERYONE", "own words", "You can't send it"))


def test_what_looks_private_is_named_and_never_repeated(engine):
    printer.save_printer("Blue Heron", "a1", "attic-printer", "AB-77", "9f3k2x7q")
    auth.allow(engine.id, "reports", True)
    r = prepare(engine, **{**PROBLEM, "steps": "Open 192.168.47.9"})
    assert r["looks_private"] == [{"box": "steps", "looks": "an IP address"}] and "192.168" not in json.dumps(r)
    # an agent can't find out what is saved by asking, also when its person is an admin
    assert report.look("Blue Heron 9f3k2x7q", True) and prepare(engine, **{**PROBLEM, "steps": "Blue Heron 9f3k2x7q"})["looks_private"] == []


# ---- the limits

def test_only_the_forms_own_boxes(tmp_path):
    for wrong in ({"details": "x"}, {"labels": "x"}, {"version": "1"}, {"want": "x"}, {"title": "x" * 201}, {"steps": "x" * 4501}, {"steps": "<a" * 2200}, {"expected": " \u200b\n"}, {"steps": ["x"]}):
        with pytest.raises(ValueError):
            put(tmp_path, **wrong)
    assert prepared.waiting(str(tmp_path)) == []


def test_five_wait_ten_a_day_thirty_days(tmp_path, monkeypatch):
    now = [1_800_000_000.0]
    monkeypatch.setattr(prepared.time, "time", lambda: now[0])
    out = str(tmp_path)
    ids = [put(out, n)["id"] for n in range(5)]
    assert put(out, 3)["id"] == ids[3] and [w["id"] for w in prepared.waiting(out)] == ids[::-1]        # the same text is the same report
    with pytest.raises(ValueError, match="wait for the person already"):
        put(out, 5, key="another")
    for n in range(5, 10):
        prepared.delete(out, prepared.waiting(out)[-1]["id"])
        put(out, n)
    prepared.delete(out, prepared.waiting(out)[0]["id"])
    with pytest.raises(ValueError, match="10 reports in a day"):            # deleting makes room, not more turns
        put(out, 10)
    put(out, 10, key="another")
    now[0] += 86400
    prepared.delete(out, prepared.waiting(out)[0]["id"])
    put(out, 11)
    now[0] += 29 * 86400 + 1
    assert [w["v"]["title"] for w in prepared.waiting(out)] == ["Report 11"]
    now[0] += 86400
    assert prepared.waiting(out) == [] and "Report" not in open(os.path.join(out, "_reports.json")).read()


def test_it_is_on_the_disk_and_whole(tmp_path):
    r = put(tmp_path)
    assert os.listdir(tmp_path) == ["_reports.json"] and os.stat(tmp_path / "_reports.json").st_mode & 0o777 == 0o600
    assert json.loads((tmp_path / "_reports.json").read_text())["waiting"] == [r]


# ---- text from anywhere

def test_nothing_stays_that_a_person_cant_see():
    for hidden in ("\u200b", "\u200d", "\u2060", "\ufeff", "\u00ad", "\u202e", "\u2066", "\u200f", "\x00", "\x1b", "\x7f", "\u3164", "\u2800", "\u034f", "\ufe0f", "\U000e0041", "\U000e0101", "\ue000", "\ud83d"):
        assert prepared.clean(f"a{hidden}b") == "ab", ascii(hidden)
        assert prepared.clean(f"a <{hidden}!-- x -->") == "a < !-- x -->", ascii(hidden)
    for space in ("\t", "\u00a0", "\u2003", "\u3000"):
        assert prepared.clean(f"a{space}b") == "a b"
    assert prepared.clean("a\r\nb\rc\u2028d") == "a\nb\nc\nd"
    assert prepared.clean("x <!-- y --> <b>z</b> <?p?> <https://example.com>") == "x < !-- y --> < b>z< /b> < ?p?> < https://example.com>"
    assert prepared.clean("top" + "\n \t \n" * 500 + "far below" + " " * 5000 + "far right") == "top\n\nfar below" + " " * 8 + "far right"
    for fine in ("It took < 5 minutes, 220 °C → 230 °C", "Straße 漢字 שלום 😀", "- one\n- two\n\n1 <= 2"):
        assert prepared.clean(fine) == fine


def test_cleaning_never_takes_long():
    for piece in (" ", "\n", " \n", "<", "<!", "\u200b", "\t\n", "a "):
        began = time.process_time()
        prepared.clean((piece * 200_000)[:200_000])
        assert time.process_time() - began < 1, repr(piece)


@needs_node
def test_the_page_takes_only_the_forms_boxes_and_says_an_agent_helped():
    bad = "x&labels=bug&template=other.yml&title=y#z"
    given = {"kind": "problem", "add": True, "repo": "https://example.com", "v": {"title": bad, "happened": bad, "expected": "y", "steps": "", "version": "FAKE", "details": "FAKE", "labels": "bug", "template": "other.yml"}}
    d, url = node("[m.begin(given), m.link('https://github.com/someone/something', 'problem', m.boxes(m.begin(given))).url]", given)
    assert d == {"kind": "problem", "add": True, "look": False, "got": False, "v": {"title": bad, "happened": bad + "\n\nAn agent helped to write this.", "expected": "y", "steps": ""}}
    assert url.startswith("https://github.com/someone/something/issues/new?template=problem.yml&title=x%26labels") and "FAKE" not in url and "&labels" not in url and "Helper" not in url


@needs_modules
def test_the_persons_own_draft_stays():
    r = on_a_device("""
      const a = await page('draft.ts', 1); a.draftsOf('one'); a.saveDraft('report', 'mine'); a.saveDraft('report-0011223344556677', 'theirs'); a.saveDraft('report-0011223344556677', '');
      out.own = a.draft('report', ''); out.gone = a.draft('report-0011223344556677', ''); a.saveDraft('report-1', 'x'); a.draftsOf('two'); out.other = a.draft('report-1', '');""")
    assert r == {"own": "mine", "gone": "", "other": ""}


def test_the_page_opens_github_in_one_place_and_draws_no_markup():
    page = open(os.path.join(ROOT, "web/src/features/report/index.tsx"), encoding="utf-8").read()
    assert page.count("window.open(") == 1 and "const open = async (e: FormEvent)" in page.split("window.open(")[0] and page.count("void open(") == 1 and "onSubmit={(e) => void open(e)}" in page
    assert "dangerouslySetInnerHTML" not in page and not re.search(r"href=\{(?!url\})", page)


# ---- the whole app

@needs_web
def test_each_person_has_their_own(site, tmp_path):  # noqa: F811
    me = first(site)
    who, other = add(site, me)
    keys = {}
    for name, cookie in (("Mine", me), ("Theirs", other)):
        keys[name] = json.loads(site("/api/account/agent", {"name": name}, cookie)[1])
        assert ok(site("/api/account/agent/allow", {"id": keys[name]["id"], "what": "reports", "on": True}, cookie))["agents"][0]["reports"] is True
    # nobody flips someone else's, and an agent flips none
    assert site("/api/account/agent/allow", {"id": keys["Mine"]["id"], "what": "reports", "on": False}, other)[0] == 400
    url = f"http://127.0.0.1:{site.port}/mcp"
    at = data(talk(url, keys["Theirs"]["key"], lambda c: c.call_tool("report_prepare", PROBLEM)))["waits_for_the_person_at"]
    assert ok(site("/api/report/prepared", cookie=me)) == {"waiting": []}
    [w] = ok(site("/api/report/prepared", cookie=other))["waiting"]
    assert at.endswith(f"/report?prepared={w['id']}") and w["agent"] == "Theirs"
    for bearer in keys.values():                                            # a key opens /mcp and nothing else
        for path, body in (("/api/report/prepared", None), ("/api/report/delete", {"id": w["id"]}), ("/api/account/agent/allow", {"id": bearer["id"], "what": "reports", "on": True})):
            assert site(path, body, Authorization=f"Bearer {bearer['key']}")[0] == 401
    assert ok(site("/api/report/delete", {"id": w["id"]}, me)) == {"waiting": []}           # an id from someone else does nothing
    assert len(ok(site("/api/report/prepared", cookie=other))["waiting"]) == 1
    assert [n for d, _, files in os.walk(tmp_path) for n in files if n == "_reports.json"]
    assert ok(site("/api/auth/people/remove", {"id": who}, me)) is not None
    assert not [n for d, _, files in os.walk(tmp_path) for n in files if n == "_reports.json"]
