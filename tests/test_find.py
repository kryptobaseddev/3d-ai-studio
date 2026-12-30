import io
import json
import os
import plistlib
import sys
import threading
import urllib.error
import urllib.request
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest
import trimesh

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "harness"))

from conftest import HOME
from studio3d import rust                                         # noqa: E402
from studio3d.app.server import App                              # noqa: E402
from studio3d.find import api, inbox, licences, sites, thingiverse  # noqa: E402

STL = trimesh.creation.box((10, 10, 10)).export(file_type="stl")
TOKEN = "good-token"


@pytest.fixture(params=["python", "rust"], autouse=True)
def engine(request, monkeypatch):
    """Everything here runs against both versions."""
    monkeypatch.setenv("STUDIO3D_RUST", "0" if request.param == "python" else "1")
    if request.param == "rust" and not rust.on():
        pytest.skip("the Rust part is not built")
    return request.param


def thing(i, **k):
    return {"id": i, "name": f"Stand {i}", "public_url": f"https://www.thingiverse.com/thing:{i}", "is_nsfw": False, "like_count": 5,
            "preview_image": f"https://cdn.thingiverse.com/{i}.jpg", "creator": {"name": "ada", "public_url": "https://www.thingiverse.com/ada"}, **k}


@pytest.fixture
def world(monkeypatch):
    """A stand-in for api.thingiverse.com."""
    calls = []

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            path = self.path.split("?")[0]
            calls.append((self.path, self.headers.get("Authorization")))
            if path == "/pic.png":
                return self.out(b"png", "image/png")
            if path == "/raw":
                return self.out(STL, "application/octet-stream")
            if self.headers.get("Authorization") != f"Bearer {TOKEN}":
                return self.out(b"{}", code=401)
            if path.startswith("/search/robot"):
                self.send_response(403)
                self.send_header("cf-mitigated", "challenge")
                return self.end_headers()
            if path.startswith("/search/busy"):
                return self.out(b"{}", code=429)
            if path.startswith("/search/"):
                return self.out({"total": 30, "hits": [thing(1), thing(2), thing(3, is_nsfw=True), thing(4, preview_image="https://evil.example/x.png")]})
            if path == "/things/1/files":
                return self.out([{"id": 11, "name": "../stand v2.STL", "size": 684, "thumbnail": "https://cdn.thingiverse.com/t.jpg"},
                                 {"id": 12, "name": "readme.pdf"}, {"id": 13, "name": "away.stl"}])
            if path == "/things/1":
                return self.out(thing(1, license="Creative Commons - Attribution - Non-Commercial"))
            if path == "/files/11/download":
                self.send_response(302)
                self.send_header("Location", "/raw")
                return self.end_headers()
            if path == "/files/13/download":
                self.send_response(302)
                self.send_header("Location", "http://evil.example/x.stl")
                return self.end_headers()
            self.out(b"{}", code=404)

        def out(self, body, kind="application/json", code=200):
            body = body if isinstance(body, bytes) else json.dumps(body).encode()
            self.send_response(code)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    s = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    s.url = f"http://127.0.0.1:{s.server_address[1]}"
    s.calls = calls
    monkeypatch.setenv("STUDIO3D_THINGIVERSE_URL", s.url)
    monkeypatch.delenv("THINGIVERSE_TOKEN", raising=False)
    thingiverse._seen.clear()
    inbox._known.clear()
    yield s
    s.shutdown()
    s.server_close()


def makerworld_3mf(path, licence="BY-NC-SA"):
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("3D/3dmodel.model", f'<?xml version="1.0"?><model><metadata name="Title">Plate &amp;amp; holder</metadata>'
                                       f'<metadata name="Designer">Ada &lt;3</metadata><metadata name="License">{licence}</metadata>'
                                       '<resources><metadata name="Designer">not this</metadata></resources></model>')
        z.writestr("Metadata/plate_1.png", b"PNG")


# ---- links

def test_links_to_each_site_are_understood():
    r = sites.read_link("makerworld.com/en/models/2194826-bed-scraper?from=search#profileId-1")
    assert (r["site"], r["id"], r["page"]) == ("makerworld", "2194826", "https://makerworld.com/en/models/2194826-bed-scraper")
    assert sites.read_link("https://www.printables.com/model/781165-box-for-your-tools")["id"] == "781165"
    assert sites.read_link("https://www.thingiverse.com/thing:763622/files")["id"] == "763622"
    assert sites.read_link("https://stlbuddy.com/tools/box")["id"] is None


@pytest.mark.parametrize("bad", ["https://makerworld.com.evil.example/en/models/1", "https://evil.example/thingiverse.com/thing:1",
                                 "javascript:alert(1)", "file:///etc/passwd", "https://user@evil.example"])
def test_other_addresses_are_refused(bad):
    with pytest.raises(ValueError):
        sites.read_link(bad)


def test_words_are_not_mistaken_for_links():
    assert not sites.looks_like_link("thingiverse.com style hook")
    assert not sites.looks_like_link("phone stand")
    assert sites.looks_like_link("www.printables.com/model/1-x")
    assert all(" " not in s["url"] for s in sites.listing("phone stand & clip"))


# ---- licenses

@pytest.mark.parametrize("text,sell,change", [
    ("Creative Commons - Attribution", True, True), ("Creative Commons - Attribution - Non-Commercial - No Derivatives", False, False),
    ("BY-NC-SA", False, True), ("Creative Commons - Public Domain Dedication", True, True), ("CC0", True, True),
    ("Standard Digital File License", False, False), ("BSD License", None, None)])
def test_licences_in_plain_words(text, sell, change):
    d = licences.explain(text)
    assert (d["sell"], d["change"]) == (sell, change) and d["name"] == text


def test_no_licence_is_not_made_up():
    assert licences.explain("") is None and licences.explain(None) is None


# ---- Thingiverse

def test_without_a_token_the_other_sites_still_work(world):
    r = api.search("hook")
    assert not r["connected"] and r["results"] == [] and not r["problem"] and len(r["sites"]) == 4 and not world.calls


def test_a_wrong_token_is_not_saved(world):
    with pytest.raises(ValueError, match="App Token"):
        api.connect("nope")
    assert not thingiverse.connected()


def test_search_and_licences(world):
    api.connect(TOKEN)
    r = api.search("phone stand")
    assert [x["id"] for x in r["results"]] == ["1", "2", "4"] and r["more"]      # the adult one is left out
    assert r["results"][0]["creator"] == "ada"
    assert r["results"][2]["picture"] is None                                    # pictures only from Thingiverse
    lic = thingiverse.licences_for(["1", "2"])
    assert lic["1"]["sell"] is False and lic["2"] is None                        # one failing never hides the rest
    assert all("good-token" not in p for p, _ in world.calls)                    # never in an address


def test_a_busy_site_does_not_hide_the_others(world):
    api.connect(TOKEN)
    r = api.search("busy")
    assert "5 minutes" in r["problem"] and len(r["sites"]) == 4


def test_a_robot_check_is_explained_and_left_alone(world):
    api.connect(TOKEN)
    n = len(world.calls)
    r = api.search("robot")
    assert "in your browser" in r["problem"] and len(r["sites"]) == 4 and len(world.calls) == n + 1


def test_a_file_is_fetched_with_its_credit(world, tmp_path):
    api.connect(TOKEN)
    place = api.Place(str(tmp_path / "out"))
    r = api.fetch(place, "1", "11")
    assert r["upload"] == "stand v2.stl"
    with open(os.path.join(place.uploads, r["upload"]), "rb") as f:
        assert f.read() == STL
    s = place.source(r["upload"])
    assert s["creator"] == "ada" and s["licence"]["sell"] is False and s["page"].endswith("thing:1")
    assert api.fetch(place, "1", "11")["upload"] == r["upload"]                  # same file, same name
    assert [f["id"] for f in thingiverse.model("1")["files"]] == ["11", "13"]


def test_downloads_never_leave_thingiverse(world, tmp_path):
    api.connect(TOKEN)
    with pytest.raises(RuntimeError, match="another website"):
        api.fetch(api.Place(str(tmp_path)), "1", "13")
    for u in ("http://169.254.169.254/x", "https://evil.example/a.png", "https://thingiverse.com.evil.example/a.png",
              "http://cdn.thingiverse.com/a.png", "https://a@cdn.thingiverse.com/a.png", "https://cdn.thingiverse.com:8443/a"):
        with pytest.raises(ValueError):
            thingiverse.picture(u)
    assert thingiverse.picture(world.url + "/pic.png") == (b"png", "image/png")
    assert world.calls[-1][1] is None                                            # pictures don't need the token


def test_the_token_is_dropped_when_the_host_changes(world, engine):
    req = urllib.request.Request("https://api.thingiverse.com/files/1/download", headers={"Authorization": "Bearer x"})
    new = thingiverse._Stay().redirect_request(req, None, 302, "", {}, "https://cdn.thingiverse.com/a.stl")
    assert not new.has_header("Authorization")


# ---- downloads

def test_a_makerworld_file_brings_its_creator_and_licence(tmp_path):
    makerworld_3mf(tmp_path / "Plate+Holder(3).3mf")
    d, = inbox.recent(str(tmp_path))["files"]
    assert (d["title"], d["creator"], d["picture"]) == ("Plate & holder", "Ada <3", True)
    assert d["licence"]["sell"] is False
    assert d["site"] is None                                                     # nothing says so, so neither do we


def test_the_browsers_note_says_which_site(tmp_path, monkeypatch, engine):
    if engine == "rust":
        pytest.skip("rust/find has its own test of a Mac's note")
    (tmp_path / "a.stl").write_bytes(STL)
    note = plistlib.dumps(["https://files.example/a.stl", "https://www.printables.com/model/781165-box"], fmt=plistlib.FMT_BINARY).hex()
    monkeypatch.setattr(inbox.sys, "platform", "darwin")
    monkeypatch.setattr(inbox.subprocess, "run", lambda *a, **k: type("R", (), {"returncode": 0, "stdout": note[:9] + "\n" + note[9:]}))
    inbox._known.clear()
    d, = inbox.recent(str(tmp_path))["files"]
    assert (d["site"], d["page"]) == ("printables", "https://www.printables.com/model/781165-box")


def test_only_models_are_listed_and_half_downloads_wait(tmp_path):
    for n in ("a.stl", "notes.txt", "sliced.gcode.3mf", ".hidden.stl", "x.stl.crdownload"):
        (tmp_path / n).write_bytes(STL)
    (tmp_path / "half.3mf").write_bytes(b"PK\x03\x04 not finished")
    with zipfile.ZipFile(tmp_path / "taxes.zip", "w") as z:
        z.writestr("letter.pdf", b"x")
    assert [f["file"] for f in inbox.recent(str(tmp_path))["files"]] == ["a.stl"]


def test_a_missing_folder_is_explained(tmp_path):
    r = inbox.recent(str(tmp_path / "none"))
    assert not r["watching"] and "Add the file" in r["why"]


def test_a_zip_asks_which_model_and_stays_in_its_folder(tmp_path):
    dl, out = tmp_path / "dl", tmp_path / "out"
    dl.mkdir()
    with zipfile.ZipFile(dl / "set.zip", "w") as z:
        z.writestr("../../left.stl", STL)
        z.writestr("files/right.stl", STL + b"1")
        z.writestr("__MACOSX/._right.stl", b"x")
    place = api.Place(str(out), str(dl))
    assert inbox.recent(str(dl))["files"][0]["inside"] == ["../../left.stl", "files/right.stl"]
    with pytest.raises(ValueError, match="which model"):
        api.use(place, "downloads", "set.zip")
    assert api.use(place, "downloads", "set.zip", "../../left.stl")["upload"] == "left.stl"
    assert os.listdir(place.uploads) == ["left.stl"]


def test_a_different_model_never_replaces_one_with_the_same_name(tmp_path):
    a = inbox.put("body.stl", b"one", str(tmp_path))
    assert inbox.put("body.stl", b"two", str(tmp_path)) == "body-2.stl" and a == "body.stl"
    assert inbox.put("body.stl", b"two", str(tmp_path)) == "body-2.stl"


# ---- the app and agents

@pytest.fixture
def web(world, tmp_path):
    dl = tmp_path / "dl"
    dl.mkdir()
    makerworld_3mf(dl / "holder.3mf")
    s = App(0, str(tmp_path / "out"), str(dl))
    threading.Thread(target=s.serve_forever, daemon=True).start()

    def req(path, body=None, headers=None, signed=True):
        h = {**HOME, "X-Engine-Secret": s.secret, **({"X-Person": "me"} if signed else {}), **(headers or {})}
        data = body if body is None or isinstance(body, bytes) else json.dumps(body).encode()
        try:
            with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{s.server_address[1]}{path}", data=data, headers=h), timeout=30) as x:
                return x.status, x.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()
    yield req
    s.shutdown()
    s.server_close()


def test_the_whole_way_through_the_app(web):
    assert web("/api/find", signed=False)[0] == 401
    assert web("/api/find/connect", {"token": TOKEN})[0] == 200
    assert TOKEN.encode() not in web("/api/find")[1]
    assert len(json.loads(web("/api/find/search?q=phone+stand")[1])["results"]) == 3
    link = json.loads(web("/api/find/search?q=https://www.thingiverse.com/thing:1")[1])["link"]
    assert link["model"]["files"][0]["id"] == "11"
    up = json.loads(web("/api/find/fetch", {"model": "1", "file": "11"})[1])["upload"]
    assert json.loads(web("/api/find/source?upload=" + up.replace(" ", "%20"))[1])["source"]["creator"] == "ada"
    d, = json.loads(web("/api/find/downloads")[1])["files"]
    assert web(f"/api/find/picture?where=downloads&file={d['file']}")[1] == b"PNG"
    assert json.loads(web("/api/find/use", {"where": "downloads", "file": "holder.3mf"})[1])["upload"] == "holder.3mf"
    assert web("/api/find/use", {"where": "downloads", "file": "../out/x.stl"})[0] == 400
    assert web("/api/find/use", {"where": "elsewhere", "file": "holder.3mf"})[0] == 400


def test_a_zip_from_a_phone(web):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        z.writestr("one.stl", STL)
    d = json.loads(web("/api/find/add", b.getvalue(), {"X-File-Name": "my%20set.zip"})[1])
    assert d["where"] == "added" and d["inside"] == ["one.stl"]
    assert json.loads(web("/api/find/use", {"where": "added", "file": d["file"], "inside": "one.stl"})[1])["upload"] == "one.stl"
    assert web("/api/find/add", b"hello", {"X-File-Name": "a.exe"})[0] == 400


def test_agents_can_search_and_import_but_not_connect(world, tmp_path):
    api.connect(TOKEN)
    r = api.run("search", {"query": "stand"}, str(tmp_path))
    assert r["results"][0]["licence"]["sell"] is False
    got = api.run("import", {"model": "1", "file": "11"}, str(tmp_path))
    assert os.path.isfile(got["path"]) and got["source"]["creator"] == "ada"
    with pytest.raises(ValueError):
        api.run("connect", {"token": "x"}, str(tmp_path))
