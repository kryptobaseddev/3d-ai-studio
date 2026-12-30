"""My Prints in Rust (rust/prints) must answer exactly as the Python version does. Both look at the same random folders."""
import hashlib
import json
import os
import random
import sys
import time

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "scripts"))
import print_tables  # noqa: E402

from studio3d import rust  # noqa: E402
from studio3d.app import front  # noqa: E402
from studio3d.app.features import printing  # noqa: E402
from studio3d.app.server import App  # noqa: E402
from studio3d.easy import about  # noqa: E402
from test_front import both, meant, same  # noqa: E402, F401

pytestmark = pytest.mark.skipif(not rust.on() or not front.program(), reason="the Rust part is not built")
SEEDS = int(os.environ.get("PRINT_SEEDS", "12"))
WORDS = ["phone", "stand", "v2", "model", "Print", "é", "日本", " ", "  ", "_", "+", "__", "-", ".", ".stl", ".gcode.3mf", "x" * 30]


def test_the_list_of_tools_is_up_to_date():
    with open(print_tables.NAMES, encoding="utf-8") as f:
        assert f.read() == print_tables.tool_names(), "run scripts/print_tables.py"


def put(folder, name, d):
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, name), "wb") as f:
        f.write(d if isinstance(d, bytes) else json.dumps(d).encode())


def some(r, *odd):
    return r.choice([*odd, "".join(r.choice(WORDS) for _ in range(r.randint(1, 5)))])


def made(r, tmp):
    """How a model came to be, sometimes under words added to it."""
    kind = r.choice(["none", "tool", "tool", "template", "script", "script", "shape", "words", "odd"] * 4 + ["lost"])
    if kind == "words":
        p = str(tmp / f"base{r.randint(0, 10 ** 9)}.stl")
        with open(p, "wb") as f:
            f.write(b"solid")
        if r.random() < .8:
            under = made(r, tmp)
            with open(p + ".origin", "w") as f:
                json.dump({**(under or {}), "of": r.choice([hashlib.sha256(b"solid").hexdigest()] * 3 + ["old"])}, f)
        return {"design": {"tool": "add_to_model", "params": {"model": p}}}
    return {"none": None, "tool": {"name": "x", "design": {"tool": r.choice(["ring_box", *[t for t in json.loads(print_tables.tool_names()) if t != "add_to_model"][:9]]), "params": {}}},
            "template": {"design": {"tool": r.choice(["battery-box", "cable-comb", "card-stand"]), "params": {}}}, "lost": {"design": {"tool": "gone-for-good", "params": {}}},
            "script": {"script": "box(1,1,1)", "sliders": r.choice([[], [{"name": "a"}]]), **r.choice([{}, {"start": str(tmp)}, {"start": "/nowhere"}])},
            "shape": {"design": {"tool": "any_model", "params": {}}}, "odd": {"design": {}, "script": ""}}[kind]


def fill(r, out, tmp):
    """A folder of prints and designs, some of them broken."""
    now = time.time()
    for n in range(8):
        d = os.path.join(out, r.choice(["model", "phone-stand", "a_b", "print", "x9"]) + r.choice(["", f"-{n}"]))
        plan = {"job": os.path.basename(d), "name": some(r, None, "", "model"), "source": some(r, None, "", "model.stl"), "dir": "/x", "size_mm": [1.0, 2.5, 3], "made": 1}
        put(d, "plan.json", {k: v for k, v in plan.items() if r.random() < .8} if r.random() < .9 else b"{broken")
        at = now - r.random() * 1e6
        os.utime(os.path.join(d, "plan.json"), (at, at))
        if r.random() < .4:
            put(d, "about.json", r.choice([{"name": some(r), "note": some(r)}, {"name": ""}, {}, b"["]))
        if r.random() < .4:
            put(d, "ticket.json", r.choice([{"id": "t", "approved": r.random() < .3, "made": now - r.choice([5, 5, 9999]), "printer": "H3C", "filament": {"slot": 1}, "sha256": "x",
                                             **r.choice([{}, {"warning": "", "filaments": []}, {"warning": "w", "filaments": [1]}])}, b"nope"]))
        if (o := made(r, tmp)) is not None:
            put(d, "origin.json", o)
        if r.random() < .3:
            put(d, ".hidden", b"")
            os.utime(os.path.join(d, ".hidden"), (at + r.choice([-5, 0, 5]),) * 2)
        for f in printing.JOB_FILES:
            if r.random() < .5:
                put(d, f, os.urandom(r.choice([0, 10, 200_000])))
    for n in range(8):
        where = r.choice(["_designs", "_builds", "_maker"])
        d = os.path.join(out, where, r.choice(["Box", "tag_1", "bad name", "v2"]) + r.choice(["", str(n)]))
        if where == "_maker":
            if r.random() < .8:
                put(d, "agent.json", {})
            for v in r.sample(range(12), 3):
                put(os.path.join(d, f"v{v}"), "info.json", {"check": {"ready": r.random() < .5, "problems": ["thin"]}})
                put(os.path.join(d, f"v{v}"), "model.stl", b"solid")
                os.utime(os.path.join(d, f"v{v}", "model.stl"), (now - n * 7,) * 2)
            continue
        if r.random() < .8:
            put(d, *r.choice([("design.json", {"warnings": ["w"], "tool": "x"}), ("report.json", {"print_ready": True}), ("report.json", {"issues": ["i"]}), ("report.json", b"{")]))
        if r.random() < .9:
            put(d, "model.stl", b"solid")
            os.utime(os.path.join(d, "model.stl"), (now - n * 7 - 3,) * 2)
        if r.random() < .5:
            put(d, r.choice(["thumb.png", "preview.png"]), b"PNG")


@pytest.mark.parametrize("seed", range(SEEDS))
def test_my_prints_through_the_app(seed, both, tmp_path):      # noqa: F811
    r = random.Random(seed)
    who = r.choice([{}, {"X_Home": "someoneElse1"}])
    out = str(tmp_path / "out") if not who else str(tmp_path / "out" / "_people" / "someoneElse1")
    fill(r, out, tmp_path)
    names = [n for n in os.listdir(out) if not n.startswith("_")]
    designs = [n for w in ("_designs", "_builds", "_maker") if os.path.isdir(os.path.join(out, w)) for n in os.listdir(os.path.join(out, w))]
    odd = ["", "nope", "../out", "A", "_maker", 7, None]

    def lists():
        a = json.loads(same(both, "GET", "/api/jobs", **who)[2])["jobs"]
        same(both, "GET", "/api/designs", **who)
        return a
    before = lists()
    assert before
    for _ in range(25):
        job, design = r.choice(names * 4 + odd), r.choice(designs * 4 + odd)
        what = r.random()
        if what < .3:
            d = {"job": job, "name": some(r, None, "", " a \n b ", "y" * 81, 5), "note": some(r, None, "", " n ", "z" * 2001)}
            same_or_own_words(both, "/api/job/edit", {k: v for k, v in d.items() if r.random() < .8}, who)
        elif what < .5:
            same_or_own_words(both, "/api/jobs/hide", {"jobs": [job] * r.randint(0, 2), "designs": [design] * r.randint(0, 1), "on": r.choice([True, False, 1, None])}, who)
        elif what < .85:
            f = r.choice([*printing.JOB_FILES, "plan.json", "ticket.json", "", "a/b"])
            same(both, "GET", f"/files/{job}/{f}" + r.choice(["", "?view=1", "?view"]), **who)
        elif isinstance(design, str) and design in designs and " " not in design:
            a, b = (ask_picture(p, design, who) for p in (both[0], both[1].port))
            assert a == b
        else:
            same(both, "GET", "/api/upload?name=" + r.choice(["", "x.stl", "..%2F..%2Fplan.json"]), **who)
    lists()


def ask_picture(port, design, who):
    from test_front import ask
    a = ask(port, "GET", f"/api/designs/picture?id={design}", **who)
    return a if a[0] == 200 else a[0]


def same_or_own_words(both, path, d, who):      # noqa: F811
    """Python's own words for a missing file or a wrong type are not ours. Both must still refuse."""
    from test_front import ask
    a, b = (ask(p, "POST", path, json.dumps(d).encode(), **who) for p in (both[0], both[1].port))
    if b"Errno" in a[2] or b"Expecting" in a[2] or a[0] == 500:
        assert b[0] == 400, (d, a, b)
    else:
        assert meant(a) == meant(b), d


@pytest.mark.parametrize("seed", range(SEEDS))
def test_names_and_notes(seed, tmp_path, monkeypatch):
    r = random.Random(seed)
    for n in range(40):
        got = []
        plan, name, note = {"name": some(r, None, ""), "source": some(r, None)}, some(r, None), some(r, None)
        slug = r.choice(["model", "phone_stand-v2", "a-b", "print"])
        for which in ("0", "1"):
            monkeypatch.setenv("STUDIO3D_RUST", which)
            d = str(tmp_path / which / str(n) / slug)
            put(d, "plan.json", plan)
            said = [about.read(d), about.read(d, {"name": some(random.Random(n))})]
            try:
                said.append(about.write(d, name, note))
            except ValueError as e:
                said.append(str(e))
            got.append([*said, about.read(d)])
        assert got[0] == got[1], (plan, name, note, slug)


def test_a_sent_model_takes_the_place_of_the_one_before(both, tmp_path):      # noqa: F811
    from test_front import ask
    for body in (b"solid one", os.urandom(3_000_000)):
        assert json.loads(ask(both[1].port, "POST", "/api/upload", body, X_File_Name="..%2Fhook%20%C3%A9.STL")[2]) == {"upload": "hook é.STL"}
        assert same(both, "GET", "/api/upload?name=hook+%C3%A9.STL")[2] == body
    assert os.listdir(tmp_path / "out" / "_uploads") == ["hook é.STL"]
    for name in ("a.exe", "", ".stl", "plan.json"):
        same(both, "POST", "/api/upload", b"x", X_File_Name=name)


def test_someone_new_has_nothing_yet(both):      # noqa: F811
    from test_front import ask
    for path in ("/api/jobs", "/api/designs"):
        assert list(json.loads(ask(both[1].port, "GET", path, X_Home="brandNew1")[2]).values()) == [[]]


def test_prints_are_listed_without_python(tmp_path):
    from test_front import SECRET, ask
    app = App(0, str(tmp_path / "out"), None, SECRET)
    put(str(tmp_path / "out" / "hook"), "plan.json", {"job": "hook", "source": "hook.stl"})
    f = front.Front(front.program(), 9, SECRET, app)
    try:
        assert not f.ready(1)
        status, _, body = ask(f.port, "GET", "/api/jobs")
        assert status == 200 and json.loads(body)["jobs"][0]["name"] == "hook"
    finally:
        f.close()
        app.server_close()
