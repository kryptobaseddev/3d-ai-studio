"""The library: whose is what, who sees it, and files coming in from anywhere."""
import json
import os
import zipfile

import pytest
import trimesh

from studio3d import origin, rust, shelf
from studio3d.app.features import shelf as api
from studio3d.app.server import Workspace
from studio3d.app.web import Request
from studio3d.shelf import store

ANN, BO = "AnnId1234", "BoId56789"


@pytest.fixture(autouse=True, params=["rust", "python"])
def language(request, monkeypatch):
    """Who may see what must hold for both versions of the store."""
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not rust.on():
        pytest.skip("the Rust part is not built")


@pytest.fixture
def cube(tmp_path):
    def make(size=10, name="Cable clip.stl"):
        p = tmp_path / "in" / name
        p.parent.mkdir(exist_ok=True, parents=True)
        trimesh.creation.box((size, size, size)).export(p)
        return str(p)
    return make


def As(app, user, name="", may=()):
    return app.desk(user if user != ANN else "main", frozenset(may), user, name)


@pytest.fixture
def app(tmp_path):
    return Workspace(str(tmp_path / "out"))


def send(app, handler, d=None, query=None, body=None, name=""):
    return handler(Request("POST", "/", query or {}, {"X-File-Name": name}, body if body is not None else json.dumps(d or {}).encode(), app.user, app))


def test_a_model_is_kept_once_with_its_picture(cube):
    a = shelf.add_model(ANN, "Ann", cube())
    assert shelf.add_model(ANN, "Ann", cube())["id"] == a["id"]
    d, = store.listing(ANN)
    assert (d["name"], d["creator"], d["visibility"], d["about"]["size_mm"]) == ("Cable clip", "Ann", "private", [10, 10, 10])
    assert os.path.isfile(os.path.join(store.folder(ANN, a["id"]), "picture.webp"))
    assert shelf.add_model(BO, "Bo", cube())["id"] != a["id"]


def test_private_things_do_not_exist_for_others(cube):
    i = shelf.add_model(ANN, "Ann", cube())["id"]
    assert store.listing(BO) == [] and store.folder(BO, i) is None
    for f in (lambda: store.get(BO, i), lambda: store.path(BO, i), lambda: store.edit(BO, i, name="x"), lambda: store.share(BO, i, True), lambda: store.delete(BO, i),
              lambda: store.share(BO, i, True, admin=True), lambda: store.delete(BO, i, admin=True), lambda: shelf.copy(BO, "Bo", i)):
        with pytest.raises(FileNotFoundError):
            f()


def test_sharing_shows_it_and_only_the_owner_changes_it(cube, tmp_path):
    i = shelf.add_model(ANN, "Ann", cube())["id"]
    store.share(ANN, i, True)
    d, = store.listing(BO)
    assert d["creator"] == "Ann" and not d["mine"]
    for f in (lambda: store.edit(BO, i, name="x"), lambda: store.share(BO, i, False), lambda: store.delete(BO, i)):
        with pytest.raises(PermissionError):
            f()
    store.mark(BO, i, star=True)
    assert store.get(BO, i)["star"] and not store.get(ANN, i)["star"]
    c = shelf.copy(BO, "Bo", i)["id"]
    store.share(BO, i, False, admin=True)                             # an admin may stop it, and then it is gone for them
    with pytest.raises(FileNotFoundError):
        store.get(BO, i)
    store.delete(ANN, i)
    assert store.get(BO, c)["about"]["by"] == "Ann" and os.path.isfile(store.path(BO, c))
    assert not os.path.exists(os.path.join(store.root(), i))


@pytest.mark.parametrize("iid", ["../x", "m" + "a" * 10 + "/", "", None, 5, "maaaaaaaaaaa", "m..........."])
def test_an_id_never_leads_anywhere_else(iid):
    assert store.folder(ANN, iid) is None
    with pytest.raises(FileNotFoundError):
        store.get(ANN, iid)


def test_a_license_can_forbid_sharing(cube):
    from studio3d.find import licences
    no = {"licence": licences.explain("Standard Digital File License")}
    r = shelf.add_model(ANN, "Ann", cube(), source=no, shared=True)
    assert r["kept_private"] and not store.listing(BO)
    with pytest.raises(ValueError, match="license"):
        store.share(ANN, r["id"], True)
    ok = shelf.add_model(ANN, "Ann", cube(11), source={"licence": licences.explain("CC BY-NC-ND 4.0")}, shared=True)
    assert [d["id"] for d in store.listing(BO)] == [ok["id"]]


def test_leaving_passes_on_what_was_shared(cube):
    a, b = shelf.add_model(ANN, "Ann", cube(10))["id"], shelf.add_model(ANN, "Ann", cube(11))["id"]
    store.share(ANN, a, True)
    store.leave(ANN, BO)
    d, = store.listing(BO)
    assert d["id"] == a and d["mine"] and d["creator"] == "Ann"
    assert store.listing(ANN) != [] and not os.path.exists(os.path.join(store.root(), b))      # a is still shared with everyone


def test_scripts_and_the_makers_files_stay_with_the_maker(app, cube):
    i = shelf.add_model(ANN, "Ann", cube(), made={"name": "x", "script": "result = box(1,1,1)", "sliders": [{"name": "a"}], "pieces": 1}, shared=True)["id"]
    mine, theirs = (origin.of(app.upload_path(shelf.use(w, i, app.uploads))) for w in (ANN, BO))
    assert mine["script"] and theirs is None
    c = shelf.copy(BO, "Bo", i)["id"]
    assert origin.of(store.path(BO, c)) is None and not store.get(BO, c)["about"]["adjustable"]
    photo = {"name": "p", "design": {"tool": "any_model", "params": {"model": "/secret/me.stl"}}}
    assert not shelf._harmless(photo) and shelf._harmless({"name": "p", "design": {"tool": "name_sign", "params": {"text": "Hi"}}})


def test_a_zip_and_a_bad_file(app, cube, tmp_path):
    z = tmp_path / "all.zip"
    with zipfile.ZipFile(z, "w") as f:
        f.write(cube(10), "Hooks/Small/wall-hook.stl")
        f.write(cube(11), "../../etc/evil.stl")
        f.writestr("Hooks/broken.stl", "no")
        f.writestr("__MACOSX/Hooks/wall-hook.stl", "no")
        f.writestr("readme.txt", "hi")
    r = send(As(app, ANN, "Ann"), api._add, body=z.read_bytes(), name="all.zip")
    assert {x["name"] for x in r["added"]} == {"wall hook", "evil"} and [x["name"] for x in r["failed"]] == ["broken.stl"]
    assert {d["collection"] for d in store.listing(ANN)} == {"Hooks/Small", "etc"}
    for name in ("x.exe", "x.gcode.3mf", ".stl"):
        with pytest.raises(ValueError):
            r = send(As(app, ANN), api._add, body=b"x", name=name)
            raise ValueError(r["failed"][0]["why"])


def test_upload_folder_and_download_names(app, cube, tmp_path):
    ann = As(app, ANN, "Ann", ["share"])
    for s in (10, 11):
        with open(cube(s), "rb") as f:
            send(ann, api._add, query={"folder": "Kitchen", "shared": "1"}, body=f.read(), name="Bag%20clip.stl")
    r = api._download(Request("GET", "/", {}, {}, b"", ANN, ann))
    out = tmp_path / "o.zip"
    out.write_bytes(b"".join(r.stream))
    assert int(r.headers["Content-Length"]) == out.stat().st_size
    assert set(zipfile.ZipFile(out).namelist()) == {"Models/Kitchen/Bag clip.stl", "Models/Kitchen/Bag clip 2.stl"}
    assert len(store.listing(BO)) == 2


def test_a_print_is_kept_with_what_made_it(app, cube):
    from studio3d.tools import core
    r = core.make("name_sign", {"text": "Attic"}, out=os.path.join(app.out, "_designs"))
    k = api.keep(As(app, ANN, "Ann"), f"design:{r['name']}")
    assert store.get(ANN, k["id"])["about"]["adjustable"]
    assert origin.of(app.upload_path(shelf.use(ANN, k["id"], app.uploads)))["design"]["params"]["text"] == "Attic"


def test_nobody_in_particular_gets_nothing(app):
    for home in ("nobody", BO):
        with pytest.raises(PermissionError):
            api.me(app.desk(home, frozenset()))


# ---- templates

def as_(user, name):
    from studio3d.app.people import person
    return person.set((user, name))


def test_a_shared_template_works_for_others_and_keeps_its_credit():
    from studio3d import templates, tools
    from studio3d.app.people import person
    as_(ANN, "Ann")
    t = templates.save("Ann hook", base="spacer", values={"outside": 25})["id"]
    s = templates.save("Ann script", script="def build():\n    return cube(9)", params=[])["id"]
    with pytest.raises(ValueError, match="script"):
        store.share(ANN, s, True)
    as_(BO, "Bo")
    assert templates.tool(t) is None
    store.share(ANN, t, True)
    assert tools.get(t).name == "Ann hook"
    for f in (lambda: templates.edit(t, name="x"), lambda: templates.delete(t), lambda: templates.save("x", base=t, change=t)):
        with pytest.raises(ValueError, match="own"):
            f()
    mine = templates.save("Bo hook", base=t, values={"outside": 30})
    assert mine["author"] == "Ann" and store.get(BO, mine["id"])["visibility"] == "private"
    store.delete(ANN, t)
    assert templates.tool(t) is None and templates.fitting(t, {"outside": 25})          # what Bo made with it still opens
    person.set(None)


def test_old_templates_move_in_once_and_the_folder_is_kept(app, tmp_path, monkeypatch):
    from studio3d import templates
    from studio3d.profiles import config_dir
    from studio3d.shelf import carry
    as_(ANN, "Ann")
    made = templates.save("Old hook", base="spacer", values={"outside": 25})
    old = os.path.join(config_dir(), "templates")
    import shutil
    shutil.copytree(templates.folder(made["id"])[0], os.path.join(old, "old-hook"))
    templates.delete(made["id"])
    os.makedirs(os.path.join(old, "broken"))
    with open(os.path.join(old, "broken", "template.json"), "w") as f:
        f.write("{")
    with open(os.path.join(old, "marks.json"), "w") as f:
        json.dump({"star": ["old-hook", "wall-hook"], "hide": []}, f)
    monkeypatch.setattr(carry, "_known", set())
    for _ in range(2):
        carry.arrive(ANN, "Ann", "main", app.out)
    d, = store.listing(ANN)
    assert (d["name"], d["visibility"], d["creator"], d["was"]) == ("Old hook", "private", "Ann", "old-hook")
    assert templates.folder("old-hook")[0] == templates.folder(d["id"])[0] and set(store.marks(ANN)["star"]) == {d["id"], "wall-hook"}
    assert not os.path.exists(old) and os.path.isfile(old + "-before-library/broken/template.json")


def test_what_the_command_line_saved_belongs_to_the_first_account(app, cube, monkeypatch):
    from studio3d.shelf import carry
    monkeypatch.setattr(carry, "_known", set())
    who, name = carry.first()
    i = shelf.add_model(who, name, cube())["id"]
    carry.arrive(ANN, "Ann", "main", app.out)
    d = store.get(ANN, i)
    assert d["mine"] and d["maker"] == ANN and carry.first() == (ANN, "Ann")
    carry.arrive(BO, "Bo", BO, os.path.join(app.out, "_people", BO))
    assert store.listing(BO) == [] and carry.first()[0] == ANN


# ---- the folder of the NAS

def test_the_admin_brings_in_a_folder_for_someone(app, cube, tmp_path, monkeypatch):
    nas = tmp_path / "nas"
    (nas / "Hooks").mkdir(parents=True)
    os.replace(cube(), nas / "Hooks" / "wall_hook.stl")
    (nas / "bad.stl").write_text("no")
    monkeypatch.setenv("STUDIO3D_MODELS", str(nas))
    boss, bo = As(app, ANN, "Ann", ["admin"]), As(app, BO, "Bo")
    with pytest.raises(PermissionError):
        api._folder(Request("GET", "/", {}, {}, b"", BO, bo))
    files = api._folder(Request("GET", "/", {}, {}, b"", ANN, boss))["files"]
    assert [f["path"] for f in files] == ["bad.stl", os.path.join("Hooks", "wall_hook.stl")]
    r = send(boss, api._take, {"place": "models", "path": "Hooks/wall_hook.stl", "to": {"id": BO, "name": "Bo"}})
    d, = store.listing(BO)
    assert r["added"][0]["id"] == d["id"] and (d["name"], d["collection"], d["creator"]) == ("wall hook", "Hooks", "Bo") and store.listing(ANN) == []
    assert send(boss, api._take, {"place": "models", "path": "bad.stl"})["failed"]
    left, = api._folder(Request("GET", "/", {}, {}, b"", ANN, boss))["files"]
    assert left["path"] == "bad.stl" and left["why"]
    assert (nas / "Hooks" / "wall_hook.stl").exists()                     # the folder itself is only read


# ---- agents

def test_an_agent_can_tidy_but_not_share(app, cube):
    from studio3d.app.agents import Call
    ws = As(app, ANN, "Ann")
    i = shelf.add_model(ANN, "Ann", cube())["id"]
    call = lambda tool, **d: json.loads(app.agents.call(tool, d, Call(ws, "test"))[0]["text"])
    assert [m["id"] for m in call("library_list")["models"]] == [i]
    assert call("library_edit", id=i, name="Clip", collection="../Desk", star=True)["collection"] == "Desk"
    with pytest.raises(ValueError, match="person"):
        call("library_edit", id=i, share=True)
    got = call("library_get", id=i)
    assert os.path.isfile(ws.upload_path(got["file"]))
    assert call("library_delete", id=i)["deleted"] == 1 and store.listing(ANN) == []


def test_the_chat_finds_opens_and_keeps(app, cube):
    from types import SimpleNamespace
    from studio3d.maker import shop
    from studio3d.tools import core
    as_(ANN, "Ann")
    r = core.make("name_sign", {"text": "Attic"}, out=os.path.join(app.out, "_designs"))
    i = shelf.add_model(ANN, "Ann", cube())["id"]
    j = shelf.add_model(BO, "Bo", cube(12))["id"]
    work = SimpleNamespace(out=app.out, chat="none")
    assert [m["id"] for m in shop.my_library(work, "cable")["models"]] == [i]
    src = shop.my_library(work, id=i)["source"]
    assert os.path.isfile(app.upload_path(src.removeprefix("file:")))
    with pytest.raises(FileNotFoundError):
        shop.my_library(work, id=j)
    kept = shop.my_library(work, keep=f"design:{r['name']}", name="Attic sign", collection="Signs")["kept"]
    d = store.get(ANN, kept["id"])
    assert (d["name"], d["collection"], d["visibility"], d["about"]["adjustable"]) == ("Attic sign", "Signs", "private", True)
