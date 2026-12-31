"""Designs, templates and library models, by Rust (rust/designs) and by Python: the same steps must give the same answers and
the same files. DESIGN_SEEDS=10 tries more."""
import io
import json
import os
import random
import re
import sys
import time
import zipfile

import numpy as np
import pytest
import trimesh
from PIL import Image

from studio3d import origin, rust, shelf, templates as X, tools as T
from studio3d.app.people import person
from studio3d.shelf import carry, store
from studio3d.tools import core

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "scripts"))
pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
SEEDS = range(int(os.environ.get("DESIGN_SEEDS", 2)))
ID = re.compile(r"\b[mt][2-9a-hjkmnp-z]{11}\b")
CUP = {"parts": [{"name": "cup", "color": "{color}", "shape": {"op": "cut", "from": {"op": "cylinder", "width": "width", "height": 50},
                                                               "take": [{"op": "cylinder", "width": "width-4", "height": 50, "at": [0, 0, 2]}]}}]}
WIDTH, COLOR = {"name": "width", "type": "number", "default": 40, "min": 10, "max": 100}, {"name": "color", "type": "color", "default": "#3A86FF"}


class Sides:
    """Does the same in both languages, each with its own settings folder. Ids are random, so they are compared by their order."""
    def __init__(self, tmp, monkeypatch):
        self.tmp, self.m, self.ids = tmp, monkeypatch, [{}, {}]
        for on in (0, 1):
            (tmp / f"side{on}" / "out").mkdir(parents=True)

    def id(self, on, n):
        return next((i for i, k in self.ids[on].items() if k == n), "t23456789abc")

    def plain(self, x, on):
        def clean(v, k=""):
            if isinstance(v, dict):
                return {a: clean(b, a) for a, b in sorted(v.items())}
            if k in ("star", "hide") and isinstance(v, list):
                return sorted(v, key=lambda i: str(self.ids[on].get(i, i)))
            if isinstance(v, (list, tuple)):
                return [clean(w) for w in v]
            if k in ("made", "changed", "size", "of"):
                return 0
            return round(v, 3) if isinstance(v, float) else v
        said = json.dumps(clean(x), default=vars).replace(f"side{on}", "side").replace("tests/../", "").replace('\\"', "'")
        return ID.sub(lambda m: f"item{self.ids[on].setdefault(m[0], len(self.ids[on]))}", said)

    def each(self, do):
        out = []
        for on in (0, 1):
            self.m.setenv("STUDIO3D_CONFIG", str(self.tmp / f"side{on}" / "config"))
            self.m.setenv("STUDIO3D_RUST", str(on))
            try:
                got = do(on)
            except (ValueError, KeyError, OSError) as e:
                got = ["ValueError" if isinstance(e, ValueError) else type(e).__name__, str(e)]
            out.append(self.plain(got, on))
        time.sleep(.002)                                 # newest first must mean the same in both
        return out

    def same(self, do, note=""):
        a, b = self.each(do)
        near(json.loads(a), json.loads(b), note)
        assert a == b, note
        return json.loads(a)


@pytest.fixture
def sides(tmp_path, monkeypatch):
    return Sides(tmp_path, monkeypatch)


@pytest.fixture
def files(tmp_path):
    d = tmp_path / "files"
    d.mkdir()
    im = Image.new("RGB", (300, 200), "white")
    im.paste("#f4a62a", (60, 40, 240, 160))
    im.save(d / "cat.png")
    trimesh.creation.icosphere(2, 12).export(d / "ball.stl")
    trimesh.creation.box((20, 20, 40)).export(d / "A post-2.stl")
    trimesh.creation.box((9, 9, 9)).export(d / "cube.obj")
    return d


def test_the_list_is_the_one_python_has():
    import print_tables
    with open(print_tables.TOOLS, encoding="utf-8") as f:
        assert f.read() == print_tables.tools(), "run scripts/print_tables.py"


def test_the_same_catalog_and_search(sides):
    c = sides.same(lambda on: T.catalog())
    assert len(c["tools"]) > 110
    for q in ("", "a sign for my door", "keychains", "BOX", "threads and bolts", "wall", "gift tag", "é ß", "pen case for insulin", "3d print", "zzz", "text_"):
        for g in (None, "home", "nothing"):
            sides.same(lambda on: T.find(q, g), q)


def _tree(d):
    out = {}
    for base, _, names in os.walk(d):
        for n in names:
            p = os.path.join(base, n)
            rel = os.path.relpath(p, d)
            if n.endswith(".stl"):
                m = trimesh.load(p)
                out[rel] = [round(float(v), 1) for v in (*m.extents, m.volume / 100)]
            elif n in ("design.json", "template.json"):
                with open(p, encoding="utf-8") as f:
                    out[rel] = json.load(f)
            elif n.endswith((".as-is", ".origin")):
                out[rel] = "there"
            elif n.endswith(".3mf"):
                out[rel] = sorted(zipfile.ZipFile(p).namelist())
            else:
                out[rel] = os.path.getsize(p) > 100
    return out


def test_making_designs(sides, files):
    out = lambda on: str(sides.tmp / f"side{on}" / "out")
    asks = [("name_sign", {"text": "Zoë & Söhne"}, {}), ("lidded_box", {"width": 300, "depth": 300}, {}), ("name_keychain", {"text": "Mia"}, {"look": True}),
            ("print_cost", {}, {}), ("name_sign", {"text": ""}, {}), ("nameplate", {}, {}), ("name_sign", {"size": 3}, {}), ("lidded_box", {}, {"name": "My box!"}), (None, {"height": 40}, {"change": "my-box"}),
            ("name_sign", {}, {"change": "my-box"}), (None, {}, {"change": "../x"}), (None, {}, {"change": "gone"}), ("drawers", {}, {}), ("tray", {"width": 280, "depth": 200}, {}), ("dice", {}, {}),
            ("any_model", {"model": str(files / "A post-2.stl"), "tall": 20, "copies": 3}, {}), ("flat_base", {"model": str(files / "ball.stl")}, {}), ("flat_base", {"model": str(files / "gone.stl")}, {}),
            ("magnet", {"image": str(files / "cat.png")}, {}), ("listing_photo", {"image": str(files / "cat.png")}, {}), ("add_to_model", {"model": str(files / "cube.obj"), "items": [{"text": "Hi", "size": 4}]}, {})]
    asks += [(t, {}, {}) for t in sorted(os.listdir(X.SHIPPED))]
    made = 0
    for tool, params, more in asks:
        def do(on):
            r = T.make(tool, params, out=out(on), **more)
            if "stl" in r.get("files", {}):
                os.makedirs(up := os.path.join(out(on), "up"), exist_ok=True)
                name = core.hand_over(r["dir"], up)
                return r, _tree(r["dir"]), name, origin.of(os.path.join(up, name)), origin.adjustable(origin.of_folder(r["dir"]))
            return r, _tree(r["dir"]) if "dir" in r else 0
        a, b = (json.loads(s) for s in sides.each(do))
        if isinstance(a[0], dict):
            made += 1
            for s in (a, b) if a[1] else ():              # curves come out a hair different; test_tools_match.py compares those
                s[1] = {k: v for k, v in s[1].items() if not k.endswith(".stl")} | {k: [round(x) for x in v] for k, v in s[1].items() if k.endswith(".stl")}
        near(a, b, (tool, params, more))
    assert made > 25


def near(a, b, note):
    """The same, but numbers may differ a little."""
    if isinstance(a, dict) and isinstance(b, dict):
        assert a.keys() == b.keys(), note
        for k in a:
            near(a[k], b[k], (note, k))
    elif isinstance(a, list) and isinstance(b, list):
        assert len(a) == len(b), (note, a, b)
        for x, y in zip(a, b):
            near(x, y, note)
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        assert a == pytest.approx(b, rel=.02, abs=.11), note
    else:
        assert a == b, note


def _zip(files: dict) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for k, v in files.items():
            z.writestr(k, v if isinstance(v, (bytes, str)) else json.dumps(v))
    return buf.getvalue()


@pytest.mark.parametrize("seed", SEEDS)
def test_the_same_steps_leave_the_same_templates(sides, files, seed):
    r = random.Random(seed)
    pick = lambda *a: r.choice(a)                                                  # noqa: E731
    cat = str(files / "cat.png")
    done = set()
    odd = lambda: pick(None, 3, "x", True, [1], {"a": 1}, -2.5, "")                # noqa: E731

    def setting():
        p = pick(dict(WIDTH), {"name": "word", "type": "text", "default": pick("Hi", 5, "")}, {"name": "on", "type": "bool", "default": pick(True, "yes", None)}, {"name": "how_many", "type": "integer", "default": 2, "min": 1, "max": 9},
                 {"name": "kind", "type": "choice", "choices": pick(["a_b", "c"], [1, 2.5], [{"value": "x", "label": "X"}, "y"], ["one"], [{"value": 1, "label": "z"}, "b"]), "default": pick("c", "x", "1", None)})
        if r.random() < .35:
            p[pick("label", "unit", "help", "step", "required", "advanced", "show_if", "min", "max", "default", "name", "type", "accept", "choices")] = pick(odd(), "Wide", {"width": [1]}, {"gone": [2]}, "#abcdef", 1e9)
        return p

    def template():
        d = {"format": 1, "id": pick("cup", "Cup!", 3), "name": pick("Cup", "  My\n cup ", "Zoë's cup", ""), "group": pick("home", "nope", None), "params": [WIDTH, COLOR, *(setting() for _ in range(pick(0, 1, 2)))], "recipe": CUP,
             "author": pick("Ann", ""), "licence": pick("", "CC BY-NC-ND 4.0", "CC0"), "source": pick("https://example.com/x", "HTTPS://e.com", "http://e.com", 5, None)}
        if r.random() < .3:
            del d["recipe"], d["params"]
            d |= {"base": pick("magnet", "name_sign", "gone", "any_model", 4), "values": pick({}, {"image": "files/cat.png"}, {"text": "Hi", "zz": 1}, {"image": "../cat.png"}, {"size": 1e9}, 7), "ask": pick(None, ["text", "size", "zz"])}
        if r.random() < .25:
            d[pick("format", "name", "blurb", "recipe", "script", "params", "keywords")] = odd()
            d["format"] = 2 if d["format"] is True else d["format"]                 # which Python takes for 1
        return d

    def tid(on):
        return sides.id(on, n) if n is not None else pick_id
    for step in range(90):
        n, pick_id = (r.randrange(len(sides.ids[0])), None) if sides.ids[0] and r.random() < .9 else (None, pick("wall-hook", "medal", "../x", "", "name_sign", "gone"))
        who = pick(("ann", "Ann"), ("ann", "Ann"), ("ben", "Ben"))
        ask, name = pick(None, ["width", "text"], []), pick("Cat", "  A\t b ", "Cat magnet " + "x" * 80, "")
        base = pick(("magnet", {"image": cat, "size": 40}), ("name_sign", {"text": "Mia"}), ("name_sign", {"size": -4}), ("any_model", {"model": str(files / "cube.obj")}), ("gone", {}), (None, pick({}, {"width": 55}, {"text": "New"}, {"image": cat})))
        recipe = template()
        shared, zipped = pick(True, False), _zip({**{f"t{i}/template.json": template() for i in range(pick(1, 2))}, "t0/files/cat.png": open(cat, "rb").read(), "t0/files/run.py": "x", "t0/picture.png": pick(open(cat, "rb").read(), b"junk"), "../up/template.json": "{"})
        what = pick("save", "save", "recipe", "recipe", "change", "bring", "bring", "edit", "edit", "delete", "mark", "mark", "share", "use", "use", "lend", "copy", "look")

        def do(on):
            person.set(who)
            t = tid(on)
            if what in ("save", "change"):
                return X.save(name, base=base[0] or t, values=base[1], ask=ask, change=t if what == "change" else None, group=recipe["group"], blurb="b " * 9)
            if what == "recipe":
                return X.save(name, recipe=recipe.get("recipe") or CUP, params=recipe.get("params"), group=recipe["group"], source=recipe["source"])
            if what == "bring":
                return X.bring_in(zipped if step % 9 else zipped[:200], *pick_who, shared)
            if what == "edit":
                return X.edit(t, ask, name=name or None, group="wear", keywords="a  b")
            if what == "delete":
                return X.delete(t)
            if what == "mark":
                return X.mark(t, star=shared, hide=bool(ask))
            if what == "share":
                file, body = X.share([t, "medal", t] if ask else [t])
                z = zipfile.ZipFile(io.BytesIO(body))
                return file, [(i, json.loads(z.read(i)) if i.endswith(".json") else len(z.read(i)) > 50) for i in sorted(z.namelist())]
            if what == "use":
                made = T.make(t, {"width": 30} if ask else {}, out=str(sides.tmp / f"side{on}" / "out"), look=True)
                return made, X.is_shape(t), origin.adjustable({"design": {"tool": t, "params": {}}})
            if what == "lend":
                return store.share(who[0], t, shared)
            if what == "copy":
                return shelf.copy(*who, t)
            return X.folder(t), X.details(t)
        pick_who = pick((None, ""), who)
        try:
            a, b = (json.loads(s) for s in sides.each(do))
            near(a, b, (what, name, base, recipe, n))
            done.add((what, isinstance(a, list) and a[:1] == ["ValueError"]))

            def all_of(on):
                out = []
                for w in (("ann", "Ann"), ("ben", "Ben")):
                    person.set(w)
                    out += [store.listing(w[0]), store.marks(w[0]), [t for t in T.catalog()["tools"] if t["id"] not in core.TOOLS]]
                return out
            if step % 10 == 9:
                sides.same(all_of, what)
        finally:
            person.set(None)
    assert len(done) > 18
    trees = [_tree(sides.tmp / f"side{on}" / "config" / "studio3d" / "library") for on in (0, 1)]
    a, b = ({ID.sub(lambda m: f"item{sides.ids[on].get(m[0])}", k): v for k, v in t.items()} for on, t in enumerate(trees))
    a, b = (json.loads(sides.plain(t, on)) for on, t in enumerate((a, b)))
    near(a, b, "files")


def test_models_in_and_out_of_the_library(sides, files, tmp_path):
    holes = trimesh.creation.box((20, 20, 20))
    holes.update_faces(np.arange(len(holes.faces)) != 3)
    holes.export(files / "holes.stl")
    (files / "junk.stl").write_bytes(b"solid nothing")
    (files / "sliced.gcode.3mf").write_bytes(b"PK")
    three = T.make("name_keychain", {"text": "Bo"}, out=str(tmp_path / "x"))
    body = open(os.path.join(three["dir"], "model.3mf"), "rb").read()
    named = _zip({n: zipfile.ZipFile(io.BytesIO(body)).read(n) for n in zipfile.ZipFile(io.BytesIO(body)).namelist()}
                 | {"3D/3dmodel.model": zipfile.ZipFile(io.BytesIO(body)).read("3D/3dmodel.model").replace(b"<resources>", b'<metadata name="Designer">Zo&amp;amp;e</metadata><metadata name="License">CC BY-ND 4.0</metadata><resources>')}
                 | {"Metadata/plate_1.png": open(files / "cat.png", "rb").read()})
    (files / "named.3mf").write_bytes(named)
    (files / "bad.3mf").write_bytes(named[:300])
    (files / "all.zip").write_bytes(_zip({"a/one.stl": open(files / "ball.stl", "rb").read(), "a/.two.stl": "x", "__MACOSX/a/one.stl": "x", "b/c.gcode.3mf": "x", "é/Three+x.TEMPLATE": "{}", "read.txt": "x"}))
    ann, ben = ("ann", "Ann"), ("ben", "Ben")
    up = lambda on: str(sides.tmp / f"side{on}" / "up")                            # noqa: E731
    for on in (0, 1):
        os.makedirs(up(on))
    for n, more in [("ball.stl", {}), ("ball.stl", {"name": "again"}), ("A post-2.stl", {"folder": "../Hooks\\Small/ /.x", "shared": True, "source": {"creator": "Cy", "site": "", "page": "https://e.com"}}),
                    ("cube.obj", {"name": " A  cube ", "made": {"name": "c", "design": {"tool": "tray", "params": {}}}, "shared": True}), ("holes.stl", {"made": {"design": {"tool": "gone", "params": {}}}}), ("junk.stl", {}), ("sliced.gcode.3mf", {}),
                    ("cat.png", {}), ("bad.3mf", {}), ("named.3mf", {"shared": True}), ("gone.stl", {})]:
        a, b = sides.each(lambda on: shelf.add_model(*ann, str(files / n), **more))
        if n in ("gone.stl", "junk.stl"):                # said by the computer itself, or by another part
            a, b = a[:13], b[:13]
        assert a == b, n
    kept = sides.same(lambda on: store.listing("ann"))
    assert len(kept) == 5 and any(d["about"]["adjustable"] for d in kept)
    for on in (0, 1):
        assert len([p for p in _tree(sides.tmp / f"side{on}" / "config" / "studio3d" / "library") if p.endswith("picture.webp")]) == 5
    for n in range(5):
        for who in (ann, ben):
            def do(on):
                return [shelf.use(who[0], sides.id(on, n), up(on)) for _ in "ab"], shelf.copy(*who, sides.id(on, n))
            sides.same(do, (n, who))
            sides.same(lambda on: [(f, origin.of(os.path.join(up(on), f))) for f in sorted(os.listdir(up(on)))])
    sides.same(lambda on: [store.listing("ben"), store.listing("ann")])
    names = sides.same(lambda on: shelf.models_in(str(files / "all.zip")))
    assert names == ["a/one.stl", "é/Three+x.TEMPLATE"]
    for n in names:
        sides.same(lambda on: os.path.relpath(shelf.take_out(str(files / "all.zip"), n, up(on)), up(on)))


def test_what_was_kept_before_the_library(sides, files):
    for on in (0, 1):
        for d in (sides.tmp / f"side{on}" / "config" / "studio3d" / "templates", sides.tmp / f"side{on}" / "out" / "_templates"):
            for name, body in (("cup", {"format": 1, "id": "cup", "name": "Cup", "group": "home", "params": [WIDTH, COLOR], "recipe": CUP, "made": 5}), ("bad", [1]), ("nameless", {"id": "x"}), (".hidden", {"name": "x"})):
                (d / name).mkdir(parents=True)
                (d / name / "template.json").write_text(json.dumps(body))
            (d / "marks.json").write_text(json.dumps({"star": ["cup", "medal"], "hide": ["bad"]}))
    here = lambda on: str(sides.tmp / f"side{on}" / "out")                         # noqa: E731
    for do in (lambda on: carry.first(), lambda on: carry.arrive("ann", "Ann", "main", here(on)), lambda on: carry.first(), lambda on: carry.arrive("ben", "Ben", "x1", here(on)), lambda on: carry.arrive("cy", "Cy", "main", here(on))):
        sides.same(do)
        sides.same(lambda on: [[store.listing(w), store.marks(w)] for w in ("main", "ann", "ben", "cy")])
        sides.same(lambda on: sorted(os.listdir(here(on))) + sorted(n for n in os.listdir(sides.tmp / f"side{on}" / "config" / "studio3d") if "db" not in n))
    sides.same(lambda on: (T.make("cup", {}, out=here(on), look=True)["parts"], X.details("cup")))


def test_where_a_model_came_from(sides, files, tmp_path):
    out = tmp_path / "out"
    for p in ("_uploads", "_tools/sign", "_maker/chat/v2", "_maker/chat/v10", "_maker/shape/v1", "job", "old"):
        (out / p).mkdir(parents=True)
    stl = (files / "cube.obj").read_bytes()
    for p in ("_uploads/a.b.stl", "_uploads/left.stl", "_tools/sign/model.stl", "_maker/chat/v10/model.stl", "_maker/shape/v1/model.stl", "_maker/shape/v1/start.stl", "job/source.stl", "job/source.fins.stl"):
        (out / p).write_bytes(stl)
    script = {"script": "box()", "sliders": [{"name": "w"}], "pieces": 1}
    put = lambda p, d: (out / p).write_text(json.dumps(d))                         # noqa: E731
    put("_tools/sign/design.json", {"name": "sign", "tool": "name_sign", "params": {"text": "a"}})
    put("_maker/chat/v10/info.json", {"name": "Chat", "sliders": script["sliders"], "pieces": 1}), (out / "_maker/chat/v10/script.py").write_text("box()")
    put("_maker/shape/v1/info.json", {"name": "Blob", "sliders": [], "pieces": 1, "engine": "blender"}), (out / "_maker/shape/v1/script.py").write_text("x")
    put("job/plan.json", {"source": "left.stl"}), put("old/plan.json", {"source": "gone.v2.stl"})
    origin.note(str(out / "_uploads/left.stl"), {"name": "Left", **script})
    for ref in ("file:a.b.stl", "file:left.stl", "file:gone.stl", "file:../x", "file:", "design:sign", "design:chat", "design:shape", "design:none", "print:job", "print:old", "print:none", "odd:x", "print", 5):
        sides.same(lambda on: (got := origin.locate(str(out), ref), origin.adjustable(got[0]), [origin.why_not(got[0], h) for h in ("file", "meshy", "resized")]), ref)
    words = {"design": {"tool": "add_to_model", "params": {"model": str(out / "_uploads/left.stl")}}}
    for made in (None, {}, words, {"design": {"tool": "any_model", "params": {}}}, {"design": {"tool": "medal", "params": {"gone": 1}}}, {"script": "x"}, {**script, "start": "/gone"}):
        sides.same(lambda on: (origin.adjustable(made), origin.why_not(made)), made)
    sides.same(lambda on: (origin.note(str(out / "_uploads/left.stl"), script), origin.of(str(out / "_uploads/left.stl")), origin.note(str(out / "_uploads/left.stl"), None), origin.of(str(out / "_uploads/left.stl"))))


def test_small_pictures_look_the_same(sides, files):
    seen = Image.new("RGBA", (400, 900), (0, 0, 0, 0))
    seen.paste((200, 30, 60, 255), (100, 100, 300, 800))
    seen.save(files / "clear.png")
    gray = Image.new("RGB", (640, 480), (246, 246, 246))
    gray.paste((20, 90, 200), (100, 50, 500, 400))
    gray.save(files / "gray.png"), gray.convert("L").save(files / "l.jpg"), gray.crop((0, 0, 90, 40)).save(files / "flat.png")
    for n in ("clear.png", "gray.png", "l.jpg", "flat.png", "cat.png"):
        pics = []
        for on in (0, 1):
            sides.m.setenv("STUDIO3D_CONFIG", str(sides.tmp / f"{n}{on}"))
            sides.m.setenv("STUDIO3D_RUST", str(on))
            body = _zip({"template.json": {"format": 1, "name": "Cup", "params": [WIDTH, COLOR], "recipe": CUP}, "picture." + n[-3:]: (files / n).read_bytes()})
            tid = X.bring_in(body)["added"][0]["id"]
            pics.append(np.asarray(Image.open(X.picture(tid)).convert("RGBA")).astype(float))
            assert os.path.getsize(X.picture(tid)) < 8000
        a, b = (p[..., :3] * p[..., 3:] / 255 for p in pics)
        assert a.shape == (240, 320, 3) and np.abs(a - b).mean() < 1.2 and np.abs(pics[0][..., 3] - pics[1][..., 3]).mean() < 1.2, n


def test_a_broken_model_is_rebuilt_alike(sides, tmp_path):
    """Its two halves share an edge line, so it is no solid."""
    a, b = trimesh.creation.box((20, 20, 20)), trimesh.creation.box((20, 20, 20))
    b.apply_translation((20, 20, 0))
    m = trimesh.util.concatenate([a, b])
    m.update_faces(np.arange(len(m.faces)) % 11 != 0)
    m.export(tmp_path / "torn.stl")

    def do(on):
        r = T.make("any_model", {"model": str(tmp_path / "torn.stl")}, out=str(tmp_path / f"o{on}"))
        return r["size_mm"], r["notes"], round(trimesh.load(os.path.join(r["dir"], "model.stl")).volume)
    near(*(json.loads(s) for s in sides.each(do)), "torn")


def test_a_template_with_a_script_from_the_chat(sides):
    """The script itself is Python in a program of its own, whoever starts it."""
    w = {"name": "w", "type": "number", "default": 20, "min": 5, "max": 90}
    two = "def build():\n    return cube(P['w']).translate(-60, 0, 0) + cube(9).translate(60, 0, 0)"
    kept = [None, None]

    def keep(on):
        kept[on] = X.save("Hook", script="def build():\n    return box(P['w'], 9, 3)", params=[w], group="home")
        return kept[on]
    sides.same(keep)
    sides.same(lambda on: X.save("Two", script=two, params=[w]))
    for script in ("def build():\n    return nope", "import os", "x = 1", "def build(:\n", "def build():\n    return P['gone']"):
        a, b = sides.each(lambda on, script=script: X.save("Bad", script=script, params=[w]))
        assert a[:60] == b[:60] and "settings" in a, script                       # why is said in the words of each
    sides.same(lambda on: X.save("Wide", base=kept[on]["id"], values={"w": 44}, ask=[]))
    for t in ("Hook", "Two", "Wide"):
        for given in ({}, {"w": 33}, {"w": 700}):
            def make(on, t=t, given=given):
                tid = next(x["id"] for x in core.catalog()["tools"] if x["name"] == t)
                r = core.make(tid, given, out=str(sides.tmp / f"side{on}" / "out"))
                return {k: r[k] for k in ("tool", "params", "notes", "warnings", "parts", "size_mm") if k in r}
            sides.same(make, (t, given))


def test_scripts_are_run_alike(tmp_path, monkeypatch):
    from studio3d import rust as R
    from studio3d.sandbox import run_script_text
    color = "def build():\n    return multicolor_union(paint(box(20, 20, 2), '#112233'), paint(cylinder(d=5, h=6), '#fff'))"
    for code, given in (("def build():\n    return sphere(9)", {}), (color, {}), ("def build():\n    return cube(P['é'])", {"é": 4})):
        try:
            m = run_script_text(code, params=given)
            want = [len(m.faces), round(m.volume, 1), [(c, n) for _, c, n in m.metadata.get("studio3d_parts", [])]]
        except RuntimeError as e:
            want = str(e)
        try:
            r = R.ask("script.run", {"script": code, "params": given})
            got = [r["faces"], round(r["volume"], 1), [tuple(x) for x in r["parts"]]]
        except RuntimeError as e:
            got = str(e)
        assert got == want
    monkeypatch.setenv("MY_API_KEY", "secret")
    with pytest.raises(RuntimeError, match="1s wall-clock"):
        R.ask("script.run", {"script": "def build():\n    while True: pass", "params": {}, "seconds": 1})
