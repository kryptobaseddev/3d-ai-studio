"""Finding models in Rust (rust/find) must answer exactly as the Python version does, and leave the same files."""
import io
import json
import os
import random
import re
import string
import threading
import time
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

from studio3d import rust
from studio3d.find import api, inbox, licences, link, sites, thingiverse, tidy
from studio3d.maker import incoming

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


# ---- addresses, chat files and clearing out

@pytest.mark.parametrize("seed", range(SEEDS))
def test_addresses(seed, both):
    r = random.Random(seed)
    nets = ["10.0.0.0", "100.64.0.0", "100.127.255.255", "100.128.0.0", "169.254.1.1", "172.15.255.255", "172.16.0.0", "172.32.0.0", "192.0.0.9", "192.0.0.10", "192.0.0.11", "192.0.1.0", "192.0.2.1", "192.168.0.1",
            "198.17.255.255", "198.18.0.0", "198.20.0.0", "198.51.100.1", "203.0.113.9", "203.0.114.0", "223.255.255.255", "224.0.0.1", "239.1.1.1", "240.0.0.1", "255.255.255.255", "0.0.0.0", "1.0.0.0", "::", "::1", "::2",
            "::ffff:8.8.8.8", "::ffff:10.0.0.1", "64:ff9b::808:808", "64:ff9b::1:0:0", "64:ff9b:1::1", "100::1", "100:0:0:1::", "2001::1", "2001:1::1", "2001:1::2", "2001:1::3", "2001:3::1", "2001:4:112::1", "2001:20::1",
            "2001:2f::1", "2001:30::1", "2001:40::1", "2001:200::1", "2001:db8::1", "2002::1", "2003::1", "3fff::1", "3fff:1000::1", "fc00::1", "fdff::1", "fe00::1", "fe80::1", "fec0::1", "ff02::1", "2606:4700::1111"]
    for ip in nets if seed == 0 else ():
        both(link._public, ip)
    for _ in range(300):
        both(link._public, ".".join(str(r.randint(0, 255)) for _ in range(4)))
        both(link._public, ":".join(f"{r.choice([0x2001, 0x64, 0xff9b, 0x2002, 0x100, 0xfe80, 0, r.randint(0, 65535)]) if i < 3 else r.randint(0, 65535):x}" for i in range(8)))
    for _ in range(150):
        url = r.choice(["https://", "https://", "https://", "HTTPS://", "http://", "ftp://", "", " https://"]) \
            + r.choice(["x.org", "X.Org.", "github.com", "makerworld.com", "a.printables.com", "notprintables.com", "me@x.org", "x.org:443", "x.org:8443", "x.org:", "10.0.0.1", "", "makerworld.com.evil.example"]) \
            + r.choice(["", "/", "/a b.stl", "/a/b/blob/main/x.stl", "/a/b/blob/", "/a//blob/x", "/a/b/c/blob/x", "/é%20ü.3mf", "/a%zz"]) + r.choice(["", "?", "?a=b c&d='é'", "#top", "?q#x"]) + r.choice(["", "", " ", "\n"])
        both(link._check, url)
    for url in ("https://[::1]/a.stl", "https://[2606:4700::1111]:443/a?b", "https://[::1]:8443/a", "https://[zz]/a"):
        both(link._check, url)
        said = r.choice([None, "attachment", 'attachment; filename="a b.stl"', "attachment; filename=x.3mf; size=5", "attachment; filename*=UTF-8''h%C3%A9.stl; filename=y.stl", 'inline; FileName = " z.stl "', "filename="])
        both(link._name, r.choice(["https://x.org/a/h%C3%A9 b.stl", "https://x.org/", "https://x.org/a/b/?x=/y.stl", "https://x.org/%ff.stl"]), said)


def test_files_in_a_chat(both, tmp_path):
    roots = both.each(lambda d: os.path.join(d, "out", "_maker"))
    for x in roots.values():
        os.makedirs(x)
    box = b"solid x\nendsolid x\n"

    def packed(n):
        b = io.BytesIO()
        with zipfile.ZipFile(b, "w") as z:
            for i in range(n):
                z.writestr(f"parts/h\u00e9 {i}.stl", box + str(i).encode())
        return b.getvalue()
    hide = lambda x: json.loads(re.sub(r'(?<=")[0-9a-f]{12}(?=")', "ID", json.dumps(x)))
    ids = {}

    def put(name, data):
        def go(root):
            which = "python" if root == roots["python"] else "rust"
            a = incoming.take(root, name, data)
            ids[which] = a["attachment"]
            return hide(a)
        return both(go, roots)
    for name, data in (("my hook.stl", box), ("h\u00e9 \u201cq\u201d.stl", box), ("one.zip", packed(1)), ("many.zip", packed(45)), ("none.zip", packed(0)), ("x.exe", box), ("n" * 200 + ".stl", box + b" ")):
        if not put(name, data):
            continue
        both(incoming.read, roots, dict(ids))
        said = both(lambda root, i: incoming.said(root, i).replace(i, "ID"), roots, dict(ids))
        assert said and "Attached" in said
        for inside in (None, "parts/h\u00e9 3.stl", "../x"):
            both(lambda root, i, inside: os.path.relpath(incoming.path(root, incoming.read(root, i), inside), root), roots, dict(ids), inside)
    outs = {k: os.path.dirname(v) for k, v in roots.items()}
    for which, out in outs.items():
        for n, s in {"my hook.stl": {"creator": "\u00c5sa", "site": "thingiverse", "title": "Hook", "licence": {"plain": "Free"}}, "t.stl": {"title": "only a title"}}.items():
            with open(os.path.join(out, "_find", "sources", n + ".json"), "w", encoding="utf-8") as f:
                json.dump(s, f)
    for n in ("my hook.stl", "t.stl", "none.stl"):
        both(incoming.credit, outs, n)
    both(lambda root: hide(incoming.have(root, "../../my hook.stl")), roots)
    both(lambda root: hide(incoming.have(root, "gone.stl")), roots)
    for bad in ("", "../x", "0" * 12, "Z" * 12):
        both(incoming.read, roots, bad)
        both(incoming.said, roots, bad)
    left = [sorted(os.path.relpath(os.path.join(w, f), o) for w, _, fs in os.walk(o) for f in fs if "_attached" not in w) for o in outs.values()]
    assert left[0] == left[1]


def test_what_a_3mf_would_lose(both, tmp_path):
    kinds = {"plain": ("<item a/>", ""), "two": ("<item a/><item b/>" + "x" * (1 << 20) + "<item c/>", ""), "painted": ('<t paint_color="8"/><item a/>', ""), "empty paint": ('<t paint_color=""/>', ""),
             "across": ("y" * ((1 << 20) - 8) + '<item mmu_segmentation="4"/><items/>', ""), "slots": ("<item/>", '<m key="extruder" value="1"/><m key="extruder" value="2"/>'), "one slot": ("", '<m key="extruder" value="1"/>')}
    for name, (model, config) in kinds.items():
        p = str(tmp_path / f"{name}.3MF")
        with zipfile.ZipFile(p, "w") as z:
            z.writestr("3D/3dmodel.model", model)
            if config:
                z.writestr("Metadata/model_settings.config", config)
        both(incoming.about_3mf, p)
    (tmp_path / "bad.3mf").write_bytes(b"no zip")
    both(incoming.about_3mf, str(tmp_path / "bad.3mf"))
    both(incoming.about_3mf, str(tmp_path / "x.stl"))


@pytest.mark.parametrize("seed", range(SEEDS))
def test_what_may_be_cleared(seed, both, tmp_path, monkeypatch):
    """Only looks: both must name exactly the same files."""
    r, out = random.Random(seed), str(tmp_path / "out")
    names = ["a.stl", "h\u00e9.stl", 'q"x.3mf', "b.stl", "c d.glb", ".part-1", ".hidden", "b.stl.origin", "b.stl.as-is", "a.stl.origin", "z.zip", "note.txt", "\U0001f600.stl"]
    for d in ("_uploads", "_find/added", "_find/sources", "_maker/_attached", "_maker/chat", "job/deep", "_people/x/_uploads", "_people/x/job"):
        os.makedirs(os.path.join(out, d))
        for n in names:
            if r.random() < .6:
                p = os.path.join(out, d, n)
                with open(p, "w") as f:
                    f.write("x")
                os.utime(p, (time.time() - r.choice([0, 2, 40]) * 86400,) * 2)
    for d in ("job", "job/deep", "_maker/chat", "_people/x/job", "_find/sources", "_uploads", "."):
        said = {"used": r.sample(names, r.randint(0, 2))}
        with open(os.path.join(out, d, r.choice(["plan.json", "chat.jsonl", "x.txt"])), "w", encoding="utf-8") as f:
            json.dump(said, f, ensure_ascii=r.random() < .5)
    for than in (86400, 30 * 86400, 0):
        both(lambda: sorted(tidy._waiting(out, than)))
        both(lambda: sorted(tidy._unused(out, than)))
