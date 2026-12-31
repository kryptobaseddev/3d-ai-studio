"""Reports an agent prepared: only with the person's switch, only for that person, and nothing in them that can't be seen."""
import json
import os
import random
import re
import time

import pytest

from conftest import HOME
from studio3d.app import agents, auth, prepared
from studio3d.app.features import report
from studio3d.easy import printer
from test_app import ROOT, cookies, pytestmark as needs_web, site  # noqa: F401
from test_mcp import data, engine, talk  # noqa: F401
from test_people import BEN, add, first, ok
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


def test_it_goes_with_the_right_to_have_agents(engine):
    """No other right is needed, and without that one the switch does nothing. The web server refuses the agent before this."""
    auth.allow(engine.id, "reports", True)
    head = {**HOME, "X-Engine-Secret": engine.app.secret}
    key = auth.new_agent("Other")
    auth.allow(key["id"], "reports", True)
    ask = lambda may, **k: data(talk(engine.base + "/mcp", key["key"], lambda c: c.call_tool("report_prepare", IDEA), **{**head, "X-May": may}), **k)
    assert "only the person" in ask("prints,chat,credits", error=True) and prepared.waiting(engine.app.out) == []
    ask("agents")
    assert [w["agent"] for w in prepared.waiting(engine.app.out)] == ["Other"]


def test_an_agent_on_this_computer_has_no_switch(engine):
    auth.allow(engine.id, "reports", True)
    msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "report_prepare", "arguments": PROBLEM}}
    r = engine.app.agents.answer(msg, agents.Call(engine.app, "this computer", local=True))["result"]
    assert r["isError"] and "without a key" in r["content"][0]["text"] and prepared.waiting(engine.app.out) == []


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
    with pytest.raises(ValueError):                                         # an emoji counts as two on the page
        put(tmp_path, steps="😀" * 2251)
    with pytest.raises(ValueError):                                         # the page adds its line here, and there must be room to change something
        put(tmp_path, happened="x" * (prepared.LONG - 40))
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


@pytest.mark.parametrize("damaged", [b"{", b"\xff\xfe", b"[]", b"{}", b'{"waiting": 1, "made": {}}', b'{"waiting": [{"id": "x"}], "made": {}}', b'{"waiting": [], "made": {"k": ["x"]}}',
                                     b'{"waiting": [{"id": "x", "agent": "x", "at": 9e11, "kind": "other", "add": true, "v": {}}], "made": {}}'])
def test_a_damaged_file_is_set_aside(tmp_path, damaged, monkeypatch):
    (tmp_path / "_reports.json").write_bytes(damaged)
    assert prepared.waiting(str(tmp_path)) == [] and (tmp_path / "_reports.broken.json").read_bytes() == damaged
    r = put(tmp_path)
    assert prepared.waiting(str(tmp_path)) == [r]
    late = time.time() + 31 * 86400
    monkeypatch.setattr(prepared.time, "time", lambda: late)
    assert prepared.waiting(str(tmp_path)) == [] and not (tmp_path / "_reports.broken.json").exists()


def test_reading_needs_no_room_on_the_disk(tmp_path, monkeypatch):
    now = time.time()
    put(tmp_path, 1)
    monkeypatch.setattr(prepared.time, "time", lambda: now + 20 * 86400)
    new = put(tmp_path, 2)
    monkeypatch.setattr(prepared.time, "time", lambda: now + 31 * 86400)
    monkeypatch.setattr(prepared.keep, "write", lambda *a: (_ for _ in ()).throw(OSError(28, "No space left", str(tmp_path))))
    assert prepared.waiting(str(tmp_path)) == [new]
    for change in (lambda: put(tmp_path, 3), lambda: prepared.delete(str(tmp_path), new["id"])):
        with pytest.raises(RuntimeError, match="could not be saved") as e:
            change()
        assert str(tmp_path) not in str(e.value)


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
    assert prepared.clean("top\n" + ".\n - \n\n" * 300 + "far below") == "top\n\nfar below"
    assert prepared.clean("one\n---\n...\ntwo") == "one\n---\n...\ntwo"
    for fine in ("It took < 5 minutes, 220 °C → 230 °C", "Straße 漢字 שלום 😀", "- one\n- two\n\n1 <= 2"):
        assert prepared.clean(fine) == fine


@pytest.mark.parametrize("given, shown", [
    ("thanks @someone and (@some-one/team)", "thanks @ someone and (@ some-one/team)"), ("write to a.b@example.com", "write to a.b@example.com"),
    ("![x](https://example.com/x.png) [here](//example.com)", "![x] (https://example.com/x.png) [here] (//example.com)"), ("[a][b]\n[b]: https://example.com 'x'", "[a] [b]\n[b] : https://example.com 'x'"),
    ("a[^1]\n\n[^1]: hidden", "a[ ^1]\n\n[ ^1] : hidden"), ("closes #1, fixes some/thing#22 and GH-3", "closes # 1, fixes some/thing# 22 and GH- 3"),
    ("resolves https://github.com/some/thing/issues/4", "resolves https://github.com/some/thing/issues/ 4"), ("https://github.com/some/thing/pull/4#x", "https://github.com/some/thing/pull/ 4#x"),
    ("&#8238;&#x202e;&zwnj;&#64;someone", "& # 8238;& #x202e;& zwnj;& # 64;someone"), ("```js hidden words\nx\n```", "`js hidden words\nx\n`"), ("~~~ hidden\nx", "~ hidden\nx"),
    ("|a|\n|-|\n|b|hidden|", "|a|\n|—|\n|b|hidden|"), ("a\n:-\nb|hidden", "a\n:—\nb|hidden"), ("$\\color{white}{hidden}$", "$ \\color{white}{hidden}$"), ("a & b, R&D; 50% #tag list[0] (x)", "a & b, R& D; 50% #tag list[0] (x)")])
def test_nothing_calls_links_or_hides_on_github(given, shown):
    assert prepared.clean(given) == shown


def test_cleaning_again_changes_nothing():
    pick = random.Random(7)
    for _ in range(3000):
        text = prepared.clean("".join(pick.choice(["@", "a", "1", "#", "[", "]", "(", ":", "^", "<", "!", "&", ";", "`", "~", "$", "|", "-", ".", " ", "\n", "\u200b", "GH-", "/issues/", "\t"]) for _ in range(40)))
        assert prepared.clean(text) == text
        assert not re.search(r"\]\(|\]:|<[!?/a-z]|(?<![a-z0-9])@\w|#\d|```|~~~|\[\^", text), text


def test_cleaning_never_takes_long():
    for piece in (" ", "\n", " \n", "<", "<!", "\u200b", "\t\n", "a ", "@", "#1", "&", "&a", "&#1", "[", "](", "`", "``` ", "~", "$", "|-", "|-\n", ".\n", "/issues", "GH-", "a@"):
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


@needs_node
def test_a_long_text_gets_a_word():
    given = [{"happened": "x" * 1490}, {"happened": "x" * 800, "steps": "x" * 800}, {"happened": "x\n" * 50}, {"happened": "x", "details": "x" * 4000}]
    assert node("given.map((v) => m.long('problem', v))", given) == [False, True, True, False]


@needs_modules
def test_the_persons_own_draft_stays():
    r = on_a_device("""
      const a = await page('draft.ts', 1); a.draftsOf('one'); a.saveDraft('report', 'mine'); a.saveDraft('report-0011223344556677', 'theirs'); a.saveDraft('report-0011223344556677', '');
      out.own = a.draft('report', ''); out.gone = a.draft('report-0011223344556677', ''); a.saveDraft('report-1', 'x'); a.draftsOf('two'); out.other = a.draft('report-1', '');""")
    assert r == {"own": "mine", "gone": "", "other": ""}


def test_the_page_opens_github_in_one_place_and_draws_no_markup():
    page = open(os.path.join(ROOT, "web/src/features/report/index.tsx"), encoding="utf-8").read()
    assert page.count("window.open(") == 1 and "const open = async (e: FormEvent)" in page.split("window.open(")[0] and page.count("void open(") == 1 and "onSubmit={(e) => void open(e)}" in page
    look = page.split("function Look(")[1].split("function CopyAll(")[0]
    assert 'className="card report tall"' in look and look.count("<Box ") == look.count(" tall />") == 3         # every word in sight, measured in a browser once
    assert ".report.tall textarea { max-height: none;" in open(os.path.join(ROOT, "web/src/features/report/report.css"), encoding="utf-8").read()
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
    ask = lambda key: site("/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "report_prepare", "arguments": IDEA}}, Authorization=f"Bearer {key}")
    count = lambda: len(ok(site("/api/report/prepared", cookie=other))["waiting"])
    # without the right to have agents, or blocked, the key opens nothing. What waits stays theirs, and off can always be pressed
    change = lambda **k: ok(site("/api/auth/people/change", {"id": who, **k}, me))
    held = next(p for p in ok(site("/api/auth/people/list", cookie=me))["people"] if p["id"] == who)["extra"]
    flip = lambda on: site("/api/account/agent/allow", {"id": keys["Theirs"]["id"], "what": "reports", "on": on}, other)[0]
    change(extra=[x for x in held if x != "agents"], role=None)
    assert ask(keys["Theirs"]["key"])[0] == 401 and count() == 1 and flip(True) == 400 and flip(False) == 200
    change(extra=["agents"])
    assert b"only the person can allow this" in ask(keys["Theirs"]["key"])[1] and flip(True) == 200
    change(blocked=True)
    assert ask(keys["Theirs"]["key"])[0] == 401
    change(blocked=False)
    other = cookies(site("/api/auth/sign-in/email", {**BEN, "password": "battery staple"})[2])
    assert count() == 1 and ask(keys["Theirs"]["key"])[0] == 200 and count() == 2
    # a removed key is gone, and a new one of the same name starts with everything off
    assert site("/api/account/agent/remove", {"id": keys["Theirs"]["id"]}, other)[0] == 200 and ask(keys["Theirs"]["key"])[0] == 401 and count() == 2
    new = json.loads(site("/api/account/agent", {"name": "Theirs"}, other)[1])["key"]
    assert b"only the person can allow this" in ask(new)[1] and count() == 2
    # a damaged file is no reason for the page to fail
    [bad] = [os.path.join(d, n) for d, _, files in os.walk(tmp_path) for n in files if n == "_reports.json"]
    with open(bad, "w") as f:
        f.write("{")
    assert ok(site("/api/report/prepared", cookie=other)) == {"waiting": []} and "version" in ok(site("/api/report", cookie=other))
    assert ok(site("/api/auth/people/remove", {"id": who}, me)) is not None
    assert not [n for d, _, files in os.walk(tmp_path) for n in files if n.startswith("_reports")]


def test_a_number_is_no_heading_and_accents_do_not_pile_up():
    assert prepared.clean("#1 priority\n- #2 next") == "\\# 1 priority\n- \\# 2 next"
    assert prepared.clean("see some/project@deadbeef1 and me@example.com") == "see some/project@ deadbeef1 and me@example.com"
    assert prepared.clean("a" + "\u0301" * 300 + "b, é, ấ") == "a" + "\u0301" * 4 + "b, é, ấ"
    for text in ("#1 priority", "x/y@deadbeef1"):
        assert prepared.clean(prepared.clean(text)) == prepared.clean(text)
