"""Templates: made, saved, shared and brought in, and nothing in a template file can do harm."""
import io
import json
import os
import sys
import threading
import urllib.error
import urllib.request
import zipfile

import pytest
import trimesh
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "harness"))

from conftest import HOME
from studio3d import rust, templates as X, tools as T  # noqa: E402
from studio3d.app.agents import Call  # noqa: E402
from studio3d.app.server import App, Workspace  # noqa: E402
from studio3d.easy import settings  # noqa: E402
from studio3d.templates import recipe as R  # noqa: E402
from studio3d.tools import core, shapes as S  # noqa: E402

SHIPPED = sorted(os.listdir(X.SHIPPED))
CUP = {"parts": [{"name": "cup", "color": "{color}", "shape": {"op": "cut", "from": {"op": "cylinder", "width": "width", "height": 50},
                                                               "take": [{"op": "cylinder", "width": "width-4", "height": 50, "at": [0, 0, 2]}]}}]}
CUP_PARAMS = [{"name": "width", "type": "number", "default": 40, "min": 10, "max": 100}, {"name": "color", "type": "color", "default": "#3a86ff"}]


@pytest.fixture(autouse=True, params=["rust", "python"])
def home(request, tmp_path, monkeypatch):
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not rust.on():
        pytest.skip("the Rust part is not built")
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))
    return tmp_path


@pytest.fixture
def cat(tmp_path):
    im = Image.new("RGB", (300, 300), "white")
    im.paste("#f4a62a", (60, 60, 240, 240))
    im.save(tmp_path / "cat.png")
    return str(tmp_path / "cat.png")


# ---- what ships with the app

@pytest.mark.parametrize("tid", SHIPPED)
def test_shipped_templates_print(tid):
    where = os.path.join(X.SHIPPED, tid)
    with open(os.path.join(where, "template.json"), encoding="utf-8") as f:
        raw = json.load(f)
    clean, t, b = X.check(raw, where)
    assert clean["id"] == tid and os.path.isfile(os.path.join(where, "picture.webp"))
    pieces = {}
    for x in b.parts:
        assert S.to_trimesh(x.solid).is_watertight, x.name
        pieces[x.piece] = S.join(pieces[x.piece], x.solid) if x.piece in pieces else x.solid
    for k, s in pieces.items():
        assert len(s.decompose()) == 1, f"{k} falls apart"
        assert abs(s.bounding_box()[2]) < 1e-3 and any(S.fits(S.size(s), q["bed"]) for q in settings.PRINTERS.values())


@pytest.mark.parametrize("tid", SHIPPED)
def test_every_slider_end_works_or_explains_itself(tid):
    t = T.get(tid)
    for p in t.params:
        ends = [p.min, p.max] if p.type in ("number", "integer") else [c["value"] for c in p.choices] if p.type == "choice" else []
        for v in ends:
            try:
                assert T.build(tid, {p.name: v})[2].parts
            except ValueError as e:
                assert len(str(e)) > 15 and "sum" not in str(e) and "came out" not in str(e), (p.name, v, str(e))


# ---- keeping your own

def test_save_and_use_a_picture_design(cat, tmp_path):
    r = X.save("Cat magnet", base="magnet", values={"image": cat, "size": 40}, ask=["text"])
    os.remove(cat)                                                    # the template keeps its own copy
    mine = r["id"]
    assert r["kind"] == "mine" and X.picture(mine) and X.folder("cat-magnet") == X.folder(mine)      # its name finds it too
    t = T.get(mine)
    assert next(p for p in t.params if p.name == "size").default == 40
    assert [p.name for p in t.params if not p.advanced] == ["text"]
    assert str(tmp_path) not in json.dumps(t.public())
    made = T.make(mine, {}, out=str(tmp_path / "out"))
    assert max(made["size_mm"]) == pytest.approx(40, abs=1.5)
    assert mine in [x["id"] for x in T.find("cat magnet")]
    again = X.save("Bigger cat", base=mine, values={"size": 60})     # a template of a template
    assert T.build(again["id"], {})[2].parts


def test_change_rename_and_delete():
    a = X.save("Cup", recipe=CUP, params=CUP_PARAMS, group="home")["id"]
    b = X.save("Cup", recipe=CUP, params=CUP_PARAMS)["id"]
    assert a != b
    assert X.save("Mug", base=a, values={"width": 70}, change=a)["id"] == a
    assert S.size(T.build(a, {})[2].parts[0].solid)[0] == pytest.approx(70, abs=.1)
    assert X.edit(a, name=" My  mug ", group="play")["name"] == "My mug"
    for tid in ("wall-hook", "name_sign", "../cup", "nope"):
        with pytest.raises(ValueError):
            X.delete(tid)
        with pytest.raises(ValueError):
            X.edit(tid, name="x")
    with pytest.raises(ValueError, match="own"):
        X.save("x", base="wall-hook", change="wall-hook")
    X.delete(a)
    with pytest.raises(ValueError, match="no tool"):
        T.get(a)
    assert T.get(b)


def test_names_never_clash_with_ready_made_ones():
    shipped = X.folder("wall-hook")
    for name in ("dice", "Wall hook", "manage", "Ünï ✨"):
        d = X.save(name, recipe=CUP, params=CUP_PARAMS)
        assert T.get(d["id"]).name == name
    assert X.folder("wall-hook") == shipped and T.get("dice").makes and X.folder("dice") != X.folder(d["id"])


def test_prints_keep_working_after_a_template_changes_or_goes():
    a = X.save("Cup", recipe=CUP, params=CUP_PARAMS)["id"]
    old = {p["name"]: p.get("default") for p in CUP_PARAMS}
    X.save("Cup", recipe=CUP["parts"] and {"parts": [{"shape": {"op": "box", "size": ["side", 20, 20]}}]},
           params=[{"name": "side", "type": "number", "min": 5, "max": 50, "default": 20}], change=a)
    assert [p.name for p in X.fitting(a, {"side": 9}).params] == ["side"]
    assert {p.name for p in X.fitting(a, old).params} == set(old)
    X.delete(a)
    assert X.tool(a) is None                                  # not offered any more


def test_star_and_hide():
    X.mark("wall-hook", hide=True, star=True)
    assert X.marks() == {"star": ["wall-hook"], "hide": ["wall-hook"]}
    assert "wall-hook" not in [t["id"] for t in T.find("wall hook")]
    X.mark("wall-hook", hide=False)
    assert "wall-hook" in [t["id"] for t in T.find("wall hook")] and X.marks()["star"] == ["wall-hook"]


# ---- sharing

def test_share_and_bring_in(cat, monkeypatch, tmp_path):
    ids = [X.save("Cat magnet", base="magnet", values={"image": cat})["id"], X.save("Cup", recipe=CUP, params=CUP_PARAMS)["id"]]
    name, body = X.share(ids)
    assert name.endswith(X.END)
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "friend"))
    r = X.bring_in(body)
    assert {x["name"] for x in r["added"]} == {"Cat magnet", "Cup"} and not r["failed"]
    here = {x["id"] for x in r["added"]}
    assert not here & set(ids) and all(T.build(x, {})[2].parts for x in here)
    assert not {x["id"] for x in X.bring_in(body)["added"]} & here                      # never replaces what is there


def test_a_model_becomes_a_template(tmp_path):
    trimesh.creation.box((20, 20, 40)).export(tmp_path / "a.stl")
    r = X.from_model(str(tmp_path / "a.stl"), "Post")
    b = T.build(r["id"], {"tall": 20, "copies": 3})[2]
    assert len(b.parts) == 3 and S.size(b.parts[0].solid) == pytest.approx((10, 10, 20), abs=.01)


def zipped(files: dict) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for k, v in files.items():
            z.writestr(k, v if isinstance(v, (bytes, str)) else json.dumps(v))
    return buf.getvalue()


def cup(**k):
    return {"format": 1, "id": "cup", "name": "Cup", "group": "home", "params": CUP_PARAMS, "recipe": CUP, **k}


def shaped(shape, **k):
    return cup(recipe={"parts": [{"shape": shape}], **k})


def test_only_known_files_come_out_of_a_template(tmp_path):
    body = zipped({"cup/template.json": cup(source="javascript:alert(1)", author="Ada", evil="x"), "../../evil.txt": "x", "/etc/evil": "x", "cup/run.py": "x",
                   "cup/files/../../up.stl": "x", "cup/files/extra.stl": "x", "cup/picture.png": b"not a picture"})
    [cup_] = X.bring_in(body)["added"]
    at = X.folder(cup_["id"])[0]
    assert sorted(os.path.relpath(os.path.join(b, f), at) for b, _, fs in os.walk(at) for f in fs) == ["picture.webp", "template.json"]
    assert not [f for b, _, fs in os.walk(tmp_path) for f in fs if "evil" in f or f == "up.stl"]
    with open(os.path.join(at, "template.json")) as f:
        d = json.load(f)
    assert "source" not in d and "evil" not in d and d["author"] == "Ada"


@pytest.mark.parametrize("bad", [
    b"hello", zipped({"readme.txt": "x"}), zipped({"template.json": "{"}), zipped({"template.json": "[" * 5000}), zipped({"template.json": []}),
    zipped({"template.json": cup(format=9)}), zipped({"template.json": cup(name="")}), zipped({"template.json": cup(name={"a": 1})}),
    zipped({"template.json": " " * 300_000}),
    zipped({"template.json": {"format": 1, "name": "x", "base": "nope", "values": {}}}),
    zipped({"template.json": {"format": 1, "name": "x", "base": "magnet", "values": {"image": "/etc/passwd"}}}),
    zipped({"template.json": {"format": 1, "name": "x", "base": "magnet", "values": {"image": "files/../../a.png"}}}),
    zipped({"template.json": {"format": 1, "name": "x", "base": "name_sign", "values": {"text": "a", "height": 1e9}}}),
    zipped({"template.json": cup(params=[{"name": "f", "type": "model"}])}),
    zipped({"template.json": cup(params=CUP_PARAMS * 2)}),
    zipped({"template.json": shaped({"op": "exec", "code": "1"})}),
    zipped({"template.json": shaped({"op": "box", "size": [1, 2]})}),
    zipped({"template.json": shaped({"op": "box", "size": ["1e400", 2, 3]})}),
    zipped({"template.json": shaped({"op": "text", "text": "{nope}", "size": 5, "height": 1})}),
])
def test_broken_templates_are_refused_in_words(bad):
    with pytest.raises(ValueError) as e:
        X.bring_in(bad)
    assert str(e.value) and "Traceback" not in str(e.value)
    assert not X.tools().keys() - set(SHIPPED)


def test_a_zip_bomb_stops_early():
    with pytest.raises(ValueError, match="too big"):
        X.bring_in(zipped({"template.json": {"format": 1, "name": "x", "base": "any_model", "values": {"model": "files/a.stl"}},
                           "files/a.stl": b"\0" * (X.MAX_FILE + 10)}))


def test_one_bad_template_does_not_spoil_the_rest():
    r = X.bring_in(zipped({"a/template.json": cup(), "b/template.json": shaped({"op": "nope"})}))
    assert len(r["added"]) == 1 and r["failed"][0]["name"] == "Cup"


@pytest.mark.parametrize("sum_", ["__import__('os').system('x')", "().__class__", "width.real", "[1][0]", "(lambda: 1)()", "open('x')", "9**9**9",
                                  "'a'*99999", "min(*[1])", "f'{width}'", "1 if", "x:=3", "width if nope else 1", "1/0", "sqrt(-1)", "max()"])
def test_sums_are_only_sums(sum_):
    with pytest.raises(ValueError):
        R.work_out(sum_, {"width": 5})


def test_sums_that_are_fine():
    n = {"a": 4, "s": "big"}
    assert R.work_out("max(a*2, 3) + sin(30)", n) == pytest.approx(8.5)
    assert R.work_out("1 if s == 'big' and not a < 2 else 0", n) == 1


def test_greedy_templates_hit_a_limit():
    ball = {"op": "ball", "width": 5, "at": ["i*7", "j*7", 0], "repeat": 500}
    for s in ({"op": "join", "of": [{**ball, "at": ["i*7", "k*7", 0]}], "repeat": 500, "as": "k"}, {"op": "box", "size": [1, 1, 1], "repeat": 1e9}):
        with pytest.raises(ValueError):
            R.build({"parts": [{"shape": s}]}, {})
    deep = {"op": "ball", "width": 5}
    for _ in range(60):
        deep = {"op": "join", "of": [deep]}
    with pytest.raises(ValueError, match="deep"):
        R.build({"parts": [{"shape": deep}]}, {})


# ---- the app and agents

@pytest.fixture
def app(tmp_path):
    s = App(0, str(tmp_path / "out"), str(tmp_path))
    threading.Thread(target=s.serve_forever, daemon=True).start()

    def req(path, body=None, **headers):
        data = body if body is None or isinstance(body, bytes) else json.dumps(body).encode()
        h = {**HEAD(s), **{k.replace("_", "-"): v for k, v in headers.items()}}
        try:
            with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{s.server_address[1]}{path}", data=data, headers=h), timeout=60) as x:
                return x.status, x.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()
    yield req
    s.shutdown()
    s.server_close()


def HEAD(s):
    return {**HOME, "X-Engine-Secret": s.secret, "X-Person": "ada"}


def test_app_saves_shares_and_brings_in(app, cat, tmp_path):
    with open(cat, "rb") as f:
        up = json.loads(app("/api/tools/upload", f.read(), X_File_Name="cat.png")[1])["upload"]
    code, body = app("/api/templates/save", {"tool": "charm", "params": {"image": up}, "ask": [], "name": "Cat"})
    assert code == 200 and str(tmp_path).encode() not in body, body
    mine = lambda: [t for t in json.loads(app("/api/tools")[1])["tools"] if t["mine"]]
    [t] = mine()
    cid = t["id"]
    assert t["name"] == "Cat" and t["picture"]
    assert app("/api/tools/make", {"tool": cid, "params": {}})[0] == 200
    code, file = app(f"/api/templates/share?ids={cid}")
    assert code == 200
    assert app("/api/templates/bring", file, X_File_Name="x.template")[0] == 200
    assert app("/api/templates/bring", b"nope", X_File_Name="x.template")[0] == 400
    box = trimesh.creation.box((10, 10, 10)).export(file_type="stl")
    assert json.loads(app("/api/templates/bring", box, X_File_Name="My_box.stl")[1])["added"][0]["name"] == "My box"
    assert len(mine()) == 2 and [m["name"] for m in json.loads(app("/api/shelf")[1])["models"]] == ["My box"]     # a plain model is no template
    assert app("/api/templates/mark", {"id": cid, "star": True})[0] == 200 and app("/api/templates/mark", {"id": "nope", "star": True})[0] == 400
    assert app("/api/templates/delete", {"id": cid})[0] == 200 and app("/api/templates/delete", {"id": "wall-hook"})[0] == 400
    assert app("/api/templates/save", {"tool": "charm", "params": {"image": "../../etc/x.png"}, "name": "x"})[0] == 400


def test_agents_can_add_and_manage_templates(tmp_path):
    ws = Workspace(str(tmp_path / "out"))
    call = lambda tool, **d: ws.agents.call(tool, d, Call(ws, "test"))
    first = lambda r: json.loads(r[0]["text"])
    assert "Shapes" in call("template_guide")[0]["text"]
    saved = call("template_save", name="Cup", recipe=CUP, params=CUP_PARAMS)
    assert [c["type"] for c in saved] == ["text", "image"]
    cup_ = first(saved)["id"]
    assert X.folder(cup_)
    with pytest.raises(ValueError, match="part"):
        call("template_save", name="Bad", recipe={"parts": []})
    call("template_edit", id=cup_, name="Mug", star=True)
    assert X.details(cup_)["name"] == "Mug" and X.marks()["star"] == [cup_]
    ids = lambda show: [t["id"] for t in first(call("templates_list", show=show))["templates"]]
    assert ids("mine") == ids("starred") == [cup_]
    call("template_edit", id=cup_, hide=True)
    assert ids("hidden") == [cup_]
    core.make(cup_, {"width": 55}, str(tmp_path / "out" / "_designs"))
    [made] = os.listdir(tmp_path / "out" / "_designs")
    mine = first(call("template_save", name="Wide cup", design=made))["id"]
    assert next(p.default for p in T.get(mine).params if p.name == "width") == 55
    with pytest.raises(ValueError, match="one of"):
        call("template_save", name="Nothing")
    X.delete(mine)
    assert first(call("template_share", ids=[cup_]))["link"]
    [shared] = (tmp_path / "out" / "_shared").iterdir()
    assert first(call("template_delete", id=cup_))["deleted"] == cup_ and not X.folder(cup_)
    shared.replace(os.path.join(ws.uploads, "cup.zip"))
    [new] = first(call("template_bring", file="cup.zip"))["added"]
    assert new["name"] == "Mug" and X.folder(new["id"]) and not X.folder(cup_)


def test_the_guide_is_true():
    with open(os.path.join(os.path.dirname(X.__file__), "GUIDE.md"), encoding="utf-8") as f:
        text = f.read()
    d = json.loads(text.split("```json")[1].split("```")[0])
    assert X.save(**{k: d[k] for k in ("name", "blurb", "group", "keywords", "params", "recipe")})["name"] == d["name"]
    for op in R.OPS:
        assert op in text, op


def test_which_settings_come_first_can_change_later():
    a = X.save("Hook a", base="wall-hook", values={})["id"]                      # its own settings
    b = X.save("Tag b", base="name_keychain", values={"text": "Mia"})["id"]      # a built-in design's
    for tid in (a, b):
        name = X.tool(tid).params[-1].name
        X.edit(tid, ask=[name, "nothing"])
        assert [p.name for p in X.tool(tid).params if not p.advanced] == [name]
        X.edit(tid, name="New name")
        assert [p.name for p in X.tool(tid).params if not p.advanced] == [name]


def test_shipped_outlines_never_cross_themselves(monkeypatch):
    # At every mix of smallest, usual and largest sizes, an outline is sound or the template says no.
    import itertools
    from shapely.geometry import Polygon
    crossed, real, now = {}, S.poly, {}

    def poly(points, *a, **k):
        if not Polygon(points).is_valid:
            crossed.setdefault(now["id"], dict(now["values"]))
        return real(points, *a, **k)
    monkeypatch.setattr(S, "poly", poly)
    tried = 0
    for tid, t in X.tools().items():
        with open(os.path.join(X.folder(tid)[0], "template.json"), encoding="utf-8") as f:
            if '"outline"' not in f.read():
                continue
        sizes = [p for p in t.params if p.type in ("number", "integer")]
        for mix in itertools.product(*[(p.min, p.default, p.max) for p in sizes]):
            now.update(id=tid, values=dict(zip([p.name for p in sizes], mix)))
            tried += 1
            try:
                T.build(tid, now["values"])
            except ValueError:
                pass
    assert tried > 200 and crossed == {}
