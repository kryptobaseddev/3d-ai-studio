"""Finding models in Rust (rust/find) must answer exactly as the Python version does, and leave the same files."""
import json
import os
import random
import string
import threading
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

from studio3d import rust
from studio3d.find import api, inbox, licences, sites, thingiverse

pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")
SEEDS = int(os.environ.get("FIND_SEEDS", "12"))
REFUSED = (ValueError, KeyError, RuntimeError, OSError)


@pytest.fixture
def both(tmp_path, monkeypatch):
    """Ask each version the same thing, each with its own folder. Returns the answer, or None when both refuse."""
    def same(fn, *a, **k):
        got = []
        for which in ("python", "rust"):
            monkeypatch.setenv("STUDIO3D_RUST", "0" if which == "python" else "1")
            args = [x[which] if isinstance(x, dict) and set(x) == {"python", "rust"} else x for x in a]
            try:
                got.append(("ok", json.loads(json.dumps(fn(*args, **k)))))
            except REFUSED as e:
                got.append(("no", str(e)))
            except Exception as e:                       # noqa: BLE001  Python tripped over nonsense
                assert which == "python", e
                got.append(("crash", repr(e)))
        if got[0][0] == "crash":
            assert got[1][0] == "no", (fn.__name__, a, k, got)
            return None
        assert got[0] == got[1], (fn.__name__, a, k)
        return got[0][1] if got[0][0] == "ok" else None
    same.each = lambda make: {w: make(str(tmp_path / w)) for w in ("python", "rust")}
    return same


def some(r, *parts, most=6):
    return "".join(r.choice(parts) for _ in range(r.randint(0, most)))


ODD = ["é", "日本", "ß", "İ", "²", "٣", "_", " ", "\t", "%", "+", "&amp;", "&", "'", "(", ")", "-", ".", "..", "<", "|", "*", "😀", "\u0301", "\u200d", "ª", "Ⅷ"]


@pytest.mark.parametrize("seed", range(SEEDS))
def test_links_and_licenses(seed, both):
    r = random.Random(seed)
    lic = ["Creative Commons", "Attribution", "Non-Commercial", "NonCommercial", "No Derivatives", "Share Alike", "CC", "BY", "NC", "ND", "SA", "4.0", "International", "CC0", "Public Domain",
           "Dedication", "GNU", "GPL", "BSD License", "All Rights Reserved", "Standard Digital File License", "by-nc-sa", " - ", "-", "  ", "\n", "é", "x" * 90]
    site = ["makerworld.com", "www.makerworld.com", "printables.com", "WWW.Thingiverse.com", "thingiverse.com", "stlbuddy.com", "makerworld.com.evil.example", "evil.example", "a@printables.com",
            "printables.com:443", "makerworld", "stlbuddy.com.", ""]
    path = ["/en/models/12-a b", "/models/7", "/zh-cn/models/9?x=1", "/model/781165-box", "/de/model/3#x", "/thing:763622/files", "/thing:x", "/ä/%2e%2e", "", "/", "?q=1", "/tools/box", "\n/thing:1"]
    for _ in range(60):
        both(licences.explain, some(r, *lic))
        url = r.choice(["https://", "http://", "HTTPS://", "", "ftp://", "javascript:", "  https://"]) + r.choice(site) + r.choice(path) + r.choice(["", " ", " hook"])
        both(sites.read_link, url)
        both(sites.looks_like_link, url)
        both(sites.listing, some(r, "phone", "stand", *ODD))


@pytest.mark.parametrize("seed", range(SEEDS))
def test_downloads(seed, both, tmp_path):
    r = random.Random(seed)
    dl = tmp_path / "dl"
    dl.mkdir()
    word = lambda: some(r, "hook", "A", "b2", *[o for o in ODD if "\t" not in o]) or "x"              # noqa: E731
    end = lambda: r.choice([".stl", ".STL", ".3mf", ".obj", ".ply", ".glb", ".pdf", ".gcode.3mf", ""])    # noqa: E731
    for n in range(12):
        kind, name = r.choice(["zip", "3mf", "stl", "other"]), word().replace("/", "")
        path = dl / f"{name}{n}{ {'zip': '.zip', '3mf': '.3mf', 'stl': '.stl'}.get(kind) or end()}"
        if kind == "zip":
            with zipfile.ZipFile(path, "w", r.choice([zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED])) as z:
                for i in range(r.randint(0, 4)):
                    z.writestr(r.choice(["", "a/", "../", "__MACOSX/", "b/.", "C:\\x\\"]) + f"{word()}{i}{end()}", r.choice([b"", b"solid x" * 50, b"y"]))
        elif kind == "3mf":
            with zipfile.ZipFile(path, "w") as z:
                tags = "".join(f'<metadata{r.choice([" ", "  ", chr(10)])}name="{r.choice(["Title", "Designer", "License", "Other"])}"{r.choice(["", " preserve=" + chr(34) + "1" + chr(34)])}>'
                               f'{some(r, "BY-NC", "Ada", "&amp;amp;", "&lt;b&gt;", "&eacute;", "&#39;", "&#x1F600;", "&notit;", "&amp", " ", "日本", "x" * 200)}</metadata>' for _ in range(5))
                z.writestr(r.choice(["3D/3dmodel.model"] * 4 + ["other.model"]), f"<model>{tags}<resources><metadata name=\"Title\">no</metadata>" + "z" * r.choice([0, 500_000]))
                if r.random() < .5:
                    z.writestr(r.choice(["Metadata/plate_1.png", "Metadata/thumbnail.png", "x.png"]), b"PNG")
        else:
            path.write_bytes(r.choice([b"solid", b"PK\x03\x04", b""]) + os.urandom(3))
        if r.random() < .2:
            path.write_bytes(path.read_bytes()[:-9])                                             # still downloading
        if r.random() < .3:
            for k in ("referrer", "origin"):
                try:
                    os.setxattr(path, f"user.xdg.{k}.url", r.choice(["https://www.printables.com/model/7-x", "https://makerworld.com/en", "https://evil.example/", "\xff"]).encode("latin-1"))
                except (OSError, AttributeError):
                    pass                                                                             # this disk or system keeps no notes
        when = 1_700_000_000 + r.random() * 1e8 if r.random() < .2 else os.stat(path).st_mtime - r.random() * 1e6
        os.utime(path, ns=(0, int(when * 1e9)))
    place = both.each(lambda out: api.Place(out, str(dl)))
    for limit in (12, 3):
        inbox._known.clear()
        cards = both(inbox.recent, str(dl), 14, limit)["files"]
    both(inbox.recent, str(dl), 10_000)
    names = [e.name for e in dl.iterdir()]
    for _ in range(25):
        name = r.choice(names + ["nope.stl", "../x.stl", "", ".stl"])
        card = next((c for c in cards if c["file"] == name), {})
        inside = r.choice([None, "", "nope.stl", *card.get("inside", []) * 3])
        up = both(api.use, place, r.choice(["downloads"] * 5 + ["added", "x"]), name, inside)
        if up:
            assert place["python"].source(up["upload"]) == place["rust"].source(up["upload"]) == up["source"]
    a, b = (tree(place[w].uploads) for w in ("python", "rust"))
    assert a == b


def tree(folder):
    return {n: open(os.path.join(folder, n), "rb").read() for n in os.listdir(folder)} if os.path.isdir(folder) else {}


@pytest.fixture
def site(monkeypatch):
    """Thingiverse, saying whatever `said` holds."""
    said, asked = {}, []

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            asked.append((self.path, self.headers.get("Authorization"), self.headers.get("User-Agent")))
            code, head, body = said.get(self.path.split("?")[0], (404, {}, b"{}"))
            self.send_response(code)
            for k, v in {"Content-Length": str(len(body)), **head}.items():
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)
    s = ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    s.url, s.said, s.asked = f"http://127.0.0.1:{s.server_address[1]}", said, asked
    monkeypatch.setenv("STUDIO3D_THINGIVERSE_URL", s.url)
    monkeypatch.setenv("THINGIVERSE_TOKEN", "tok")
    yield s
    s.shutdown()
    s.server_close()


def thing(r, i):
    pic = lambda: r.choice([None, "", 7, "https://cdn.thingiverse.com/a.jpg", "http://cdn.thingiverse.com/a.jpg", "https://evil.example/a.jpg", "https://x@thingiverse.com/a"])      # noqa: E731
    t = {"id": i, "name": r.choice(["Stand", "", None, "日本 & co"]), "public_url": r.choice([f"https://www.thingiverse.com/thing:{i}", "https://evil.example", None, ""]), "is_nsfw": r.choice([False, None, True]),
         "like_count": r.choice([0, 5, None]), "make_count": r.choice([1, None]), "makecount": 4, "preview_image": pic(), "thumbnail": pic(), "default_image": r.choice([None, {}, {"url": pic()}]),
         "creator": r.choice([None, {}, {"name": "ada", "public_url": r.choice(["https://www.thingiverse.com/ada", "https://evil.example", None])}]),
         "license": r.choice([None, "", "Creative Commons - Attribution", "BSD License"])}
    return {k: v for k, v in t.items() if k == "id" or r.random() < .85}


@pytest.mark.parametrize("seed", range(SEEDS))
def test_thingiverse(seed, both, site):
    r = random.Random(seed)
    answer = lambda d, code=200, **head: (code, {"Content-Type": "application/json", **head}, d if isinstance(d, bytes) else json.dumps(d).encode())             # noqa: E731
    place = both.each(api.Place)
    for round_ in range(12):
        thingiverse._seen.clear()
        n = seed * 1000 + round_ * 10
        ids = [n + i for i in range(1, 6)]
        word = some(r, "hook", *[o for o in ODD if o != "\t"]).strip(" .") or "x"
        hits = [thing(r, i) for i in ids] * r.choice([1, 3])
        fail = lambda: r.choice([(401, {}, b""), (403, {}, b""), (403, {"cf-mitigated": "challenge"}, b""), (404, {}, b""), (429, {}, b""), (500, {}, b""), (200, {}, b"not json"),        # noqa: E731
                                 (302, {"Location": "https://evil.example/"}, b""), (302, {"Location": "/loop"}, b"")])
        site.said.clear()
        site.said["/loop"] = answer({"total": 0, "hits": []})
        path = "/search/" + sites.quote(word[:200], safe="")
        site.said[path] = r.choice([answer({"total": r.choice([0, 13, 30, None]), "hits": hits}), answer(hits), answer({}), fail()])
        both(api.search, word, r.choice([1, 2, 0, 900]), r.choice(["relevant", "newest", "odd"]))
        for i in ids:
            site.said[f"/things/{i}"] = answer(thing(r, i)) if r.random() < .8 else fail()
            files = [{"id": i * 10 + k, "name": r.choice(["a.stl", "../b v2.STL", "c.3mf", "readme.pdf", None, "é.obj"]), "size": r.choice([3, None]),
                      "thumbnail": r.choice([None, "https://cdn.thingiverse.com/t.jpg", "https://evil.example/t.jpg"])} for k in range(4)]
            site.said[f"/things/{i}/files"] = answer(files) if r.random() < .9 else fail()
            for f in files:
                site.said[f"/files/{f['id']}/download"] = r.choice([(302, {"Location": f"/raw/{r.randint(1, 3)}"}, b""), (200, {"Content-Type": r.choice(["model/stl", "Text/HTML; charset=x"])}, b"solid"),
                                                                     (200, {}, b"solid"), fail()])
        for k in (1, 2, 3):
            site.said[f"/raw/{k}"] = (200, {"Content-Type": "application/octet-stream"}, bytes([k]) * r.randint(0, 3))
        both(thingiverse.licences_for, r.choice([[str(i) for i in ids], [], ["x"], [str(ids[0])] * 3]))
        for i in ids:
            both(thingiverse.model, r.choice([i, str(i), str(i), "12x", ""]))
            both(api.fetch, place, str(i), str(i * 10 + r.randint(0, 4)))
        both(api.show, f"https://www.thingiverse.com/thing:{ids[0]}")
        both(api.connect, r.choice(["", "tok 2", "tok-é", "t" + r.choice(string.ascii_letters)]))
    assert tree(place["python"].uploads) == tree(place["rust"].uploads) and tree(place["python"].notes).keys() == tree(place["rust"].notes).keys()
    assert {(t, a) for _, t, a in site.asked if t} <= {(f"Bearer {t}", "studio3d") for t in ["tok", *("t" + c for c in string.ascii_letters)]}
