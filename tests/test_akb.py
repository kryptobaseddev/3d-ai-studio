"""Bambuly's knowledge and memory in AKB, with the built web server: what ships, newer knowledge without a new app, and what each person keeps."""
import copy
import http.server
import json
import os
import re
import shutil
import socket
import sqlite3
import subprocess
import sys
import threading
import time

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.join(HERE, "..", "harness"), HERE]
from fakes import claude  # noqa: E402
from fakes.claude import text, tool  # noqa: E402
from studio3d import know, native  # noqa: E402
from studio3d.app.server import App, web_entry  # noqa: E402
from studio3d.easy import settings  # noqa: E402
from studio3d.maker import keys  # noqa: E402
from studio3d.profiles import config_dir  # noqa: E402
from test_chat import Person, words  # noqa: E402

pytestmark = pytest.mark.skipif(not shutil.which("node") or not os.path.exists(os.path.join(os.path.dirname(web_entry()), "dist")),
                                reason="needs Node and the built screens (cd web && npm ci && npm run build)")
needs_bambu = pytest.mark.skipif(not settings.profiles_dir() or not native.on(), reason="needs Bambu Studio's settings and the Rust part")
NAMES = ("rules", "materials", "pairs", "guide", "sources", "lines")
SHIPPED = {n: know._shipped(n) for n in NAMES}
NOW = know._shipped("about")["news"][0]["version"]
PETG = {"name": "SUNLU PETG, cooler", "when": {"filament": "SUNLU PETG"}, "set": {"filament": {"nozzle_temperature": 236}}, "why": "It strung at 247 and not at 236."}


def pack(files, version, form=1):
    r = subprocess.run(["node", "--no-warnings", os.path.join(HERE, "fakes", "pack.ts"), version, str(form)], input=json.dumps(files), capture_output=True, text=True, timeout=60)
    assert r.returncode == 0, r.stderr
    return json.loads(r.stdout)


class World:
    """One install. start and stop are a restart of the app; `published` is what the main branch has."""
    def __init__(self, tmp, monkeypatch):
        self.tmp, self.published, self.config = tmp, None, config_dir()
        me = self

        class Site(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                b = json.dumps(me.published).encode()
                self.send_response(200 if me.published else 404)
                self.send_header("Content-Length", str(len(b)))
                self.end_headers()
                self.wfile.write(b)

            def log_message(self, *a):
                pass
        self.site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
        threading.Thread(target=self.site.serve_forever, daemon=True).start()
        self.fake = claude.start()
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        for k, v in {"ANTHROPIC_BASE_URL": self.fake.url, "APP_PORT": str(self.port), "APP_HOST": "127.0.0.1"}.items():
            monkeypatch.setenv(k, v)
        self.engine = App(0, str(tmp / "out"))
        threading.Thread(target=self.engine.serve_forever, daemon=True).start()
        self.me = Person(f"http://127.0.0.1:{self.port}", "me")

    def start(self):
        env = {**os.environ, "APP_CONFIG": self.config, "ENGINE_SECRET": self.engine.secret, "NODE_ENV": "production", "ENGINE_URL": f"http://127.0.0.1:{self.engine.server_address[1]}",
               "STUDIO3D_KNOWLEDGE_URL": f"http://127.0.0.1:{self.site.server_address[1]}/pack.json", "STUDIO3D_KNOWLEDGE_WAIT": "3600000"}
        self.log = self.tmp / "web.log"
        self.web = subprocess.Popen(["node", "--disable-warning=ExperimentalWarning", web_entry()], env=env, stdout=subprocess.PIPE, stderr=open(self.log, "a"), text=True)
        assert "ok" in self.web.stdout.readline(), self.log.read_text()
        self.me.ask("/health")
        return self

    def stop(self):
        self.web.terminate()
        self.web.wait(10)

    def sign_up(self):
        assert self.me.ask("/api/auth/sign-up/email", {"email": "a@example.com", "password": "long enough", "name": "A"})[0] == 200
        return self

    def look(self):
        st, d = self.me.ask("/api/knowledge", {"check": True})
        assert st == 200, d
        return d

    def rows(self, sql, *a):
        with sqlite3.connect(os.path.join(self.config, "chats.db")) as db:
            return db.execute(sql, a).fetchall()


@pytest.fixture
def app(tmp_path, monkeypatch):
    for k in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "MESHY_API_KEY"):
        monkeypatch.delenv(k, raising=False)
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "xdg"))
    keys._newest.clear()
    w = World(tmp_path, monkeypatch).start().sign_up()
    yield w
    w.stop()
    w.engine.shutdown()
    w.fake.shutdown()
    w.site.shutdown()


def test_the_pack_is_what_the_files_say():
    r = subprocess.run(["node", "--no-warnings", "knowledge.ts", "--check"], cwd=os.path.join(HERE, "..", "web"), capture_output=True, text=True, timeout=60)
    assert r.returncode == 0, r.stderr
    know.check(SHIPPED)


def test_newer_knowledge_comes_without_a_new_app_and_only_when_it_is_good(app):
    d = app.me.ask("/api/knowledge")[1]
    assert d["version"] == NOW and d["auto"] and d["at"]
    kept = json.load(open(os.path.join(app.config, "knowledge", "system.json")))["files"]
    assert kept == SHIPPED and know.read("rules") == SHIPPED["rules"]

    assert "still works" in app.look()["problem"] and know.read("rules") == SHIPPED["rules"]          # nobody answers
    new = copy.deepcopy(SHIPPED)
    new["rules"][0]["say"] = "Said better."
    dropped = new["rules"].pop()
    new["rules"].insert(1, {**new["rules"][0], "id": "same-again"})                                   # the same conditions under another name
    line = next(x for x in new["lines"] if x["line"] == "PETG" and x["brand"] == "SUNLU")
    line["bed_c"] = [65, 75]
    app.published = pack(new, "2090.1.2")
    d = app.look()
    assert (d["version"], d["problem"], d["say"]) == ("2090.1.2", None, "Made for a test.")
    assert {n: know.read(n) for n in NAMES} == new and dropped["id"] not in [r["id"] for r in know.read("rules")]
    if native.on():
        makers = next(m for m in app.me.ask("/api/know")[1]["materials"] if m["id"] == "PETG")["makers"]
        assert [65, 75] in [m["bed_c"] for m in makers if m["brand"] == "SUNLU"]

    # nothing of these is taken, and what was there goes on
    bad = {}
    for name, change in {"a script": lambda f: f["rules"][0]["set"]["process"].update(post_process="rm -rf /"),
                         "too hot": lambda f: f["lines"][0]["nozzle"][0].update(c=[250, 340]), "the plate": lambda f: f["lines"][0].update(bed_c=[60, 125]),
                         "nonsense": lambda f: f["rules"][0]["set"].update(process={"wall_loops": "9000"}), "empty": lambda f: f.update(lines=[])}.items():
        if name == "nonsense" and not settings.profiles_dir():
            continue
        f = copy.deepcopy(new)
        change(f)
        bad[name] = pack(f, "2090.2.1")
    bad["altered"] = pack(new, "2090.2.1")
    bad["altered"]["entries"][0]["title"] = "Somebody else's"
    bad["unsealed"] = {k: v for k, v in pack(new, "2090.2.1").items() if k != "digest"}
    bad["for one person"] = pack(new, "2090.2.1")
    bad["for one person"]["entries"][0]["space"] = "user:x"
    for name, p in bad.items():
        app.published = p
        d = app.look()
        assert d["version"] == "2090.1.2" and "didn't pass" in d["problem"], name
    for p in (pack(new, "2090.3.1", 2), pack(SHIPPED, "2090.1.1")):                                    # for a later app, and an older one
        app.published = p
        assert app.look()["version"] == "2090.1.2"
    assert know.read("rules") == new["rules"]

    app.published = None
    app.stop()
    app.start()
    d = app.me.ask("/api/knowledge", {"auto": False})[1]
    assert d["version"] == "2090.1.2" and not d["auto"] and know.read("lines") == new["lines"]


def test_a_newer_app_brings_its_own_and_a_lost_file_comes_back(app):
    path = os.path.join(app.config, "knowledge", "system.json")
    os.remove(path)
    assert know.read("rules") == SHIPPED["rules"]                         # straight from the app
    app.stop()
    app.start()
    app.me.ask("/api/knowledge")
    assert json.load(open(path))["version"] == NOW
    with open(path, "w") as f:
        json.dump({"version": "2020.1.1", "files": {"rules": []}}, f)
    assert know.read("rules") == SHIPPED["rules"]
    with open(path, "w") as f:
        f.write("{half")
    assert know.read("rules") == SHIPPED["rules"]


def test_a_person_reads_corrects_and_deletes_what_is_kept(app):
    me = app.me
    st, d = me.ask("/api/memory", {"text": "Likes navy tags"})
    assert st == 200 and [m["text"] for m in d["memories"]] == ["Likes navy tags"]
    one = d["memories"][0]["id"]
    assert me.ask("/api/memory", {"id": one, "text": "Likes teal tags, version 2.0"})[1]["memories"][0]["text"] == "Likes teal tags, version 2.0"
    d = me.ask("/api/memory", {"title": "Drying v2.1", "text": "Slot 6, 12 hours.\nThen print."})[1]
    note = d["notes"][0]
    assert note["title"] == "Drying v2.1" and note["id"] > one
    assert me.ask("/api/memory", {"id": note["id"], "title": "Drying", "text": "Slot 6, 10 hours."})[1]["notes"][0]["text"] == "Slot 6, 10 hours."
    assert me.ask("/api/memory", {"text": "my password is x"})[0] == 400 and me.ask("/api/memory", {"id": 999, "text": "nobody"})[0] == 400
    assert me.ask("/api/memory", {"forget": one})[1]["memories"] == [] and me.ask("/api/memory", {"forget": one})[0] == 400
    app.stop()
    for f in os.listdir(app.config):
        if re.match(r"(knowledge|chats)\.db", f):
            assert b"teal tags" not in open(os.path.join(app.config, f), "rb").read(), f
    app.start()
    d = me.ask("/api/memory")[1]
    assert not d["memories"] and [n["title"] for n in d["notes"]] == ["Drying"]
    assert me.ask("/api/memory", {"forget": "all"})[1] == {"memories": [], "notes": [], "settings": []}
    assert not os.listdir(os.path.join(app.config, "knowledge", "people"))


def test_going_back_a_version_and_forward_again(app):
    me = app.me
    a, b, c = (me.ask("/api/memory", {"text": t})[1]["memories"][-1]["id"] for t in ("Has a cat", "Has a dog", "Has a bird"))
    app.stop()
    assert [r[0] for r in app.rows("select text from memories order by id")] == ["Has a cat", "Has a dog", "Has a bird"]      # an older app finds them
    who = app.rows("select person from memories")[0][0]
    with sqlite3.connect(os.path.join(app.config, "chats.db")) as db:                                                        # and changes them
        db.execute("delete from memories where id = ?", (a,))
        db.execute("update memories set text = 'Has a big dog' where id = ?", (b,))
        db.execute("insert into memories(person, text, at) values (?, 'Has a fish', 1)", (who,))
    app.start()
    assert [m["text"] for m in me.ask("/api/memory")[1]["memories"]] == ["Has a big dog", "Has a bird", "Has a fish"]
    # from before AKB: only the table is there
    app.stop()
    for f in os.listdir(app.config):
        if f.startswith("knowledge.db"):
            os.remove(os.path.join(app.config, f))
    app.start()
    assert [m["text"] for m in me.ask("/api/memory")[1]["memories"]] == ["Has a big dog", "Has a bird", "Has a fish"]


def test_people_are_apart_and_gone_when_removed(app):
    me = app.me
    me.ask("/api/memory", {"text": "The admin likes navy"})
    link = me.ask("/api/auth/people/add", {"name": "Ben", "email": "ben@example.com", "chat": True})
    assert link[0] == 200, link
    ben = Person(me.url, "ben")
    code = re.search(r"([\w-]+\.[\w-]+)$", json.dumps(link[1]).strip('"} ')).group(1)
    assert ben.ask("/api/auth/people/join", {"code": code, "password": "long enough"})[0] == 200
    assert ben.ask("/api/memory")[1] == {"memories": [], "notes": [], "settings": []}
    d = ben.ask("/api/memory", {"text": "Ben likes orange"})[1]
    assert [m["text"] for m in d["memories"]] == ["Ben likes orange"]
    admins = me.ask("/api/memory")[1]["memories"][0]["id"]
    assert ben.ask("/api/memory", {"forget": admins})[0] == 400 and ben.ask("/api/memory", {"id": admins, "text": "changed"})[0] == 400
    assert ben.ask("/api/knowledge")[0] == 403 and ben.ask("/api/knowledge", {"auto": False})[0] == 403
    assert Person(me.url, "x").ask("/api/memory")[0] == 401
    assert me.ask("/api/knowledge/agent", {"user": "x", "agent": "x", "do": "list"})[0] == 403                    # the engine's door
    people = os.path.join(app.config, "knowledge", "people")
    assert len(os.listdir(people)) == 2
    ids = {json.load(open(os.path.join(people, f)))["person"] for f in os.listdir(people)}
    his = next(i for i in ids if i != app.rows("select person from memories where text like 'The admin%'")[0][0])
    assert me.ask("/api/auth/people/remove", {"id": his})[0] == 200
    assert len(os.listdir(people)) == 1 and not app.rows("select 1 from memories where person = ?", his)
    app.stop()
    assert not any(b"likes orange" in open(os.path.join(app.config, f), "rb").read() for f in os.listdir(app.config) if f.startswith("knowledge.db"))
    app.start()


@needs_bambu
def test_the_agent_learns_a_setting_and_prints_get_it(app):
    me, fake = app.me, app.fake
    keys.save("claude", claude.KEY)
    fake.script = [[tool("a", "keep_setting", **PETG), tool("b", "keep_setting", **{**PETG, "set": {"filament": {"nozzle_temperature": 900}}}),
                    tool("c", "keep_setting", **{**PETG, "when": {}}), tool("d", "keep_note", title="Drying", text="Dry it in slot 6 for 12 hours.")], [text("Kept.")],
                   [tool("e", "look_up", question="how do I dry SUNLU PETG")], [text("In slot 6.")]]
    chat = me.new()
    assert words(me.say(chat, "235 was better")) == "Kept."
    a, b, c, d = [x for x in fake.seen[1][0]["messages"][-1]["content"] if x["type"] == "tool_result"]
    assert "236" in json.dumps(a) and not a.get("is_error") and b["is_error"] and "must be from" in json.dumps(b) and c["is_error"] and not d.get("is_error")
    me.say(chat, "how do I dry it?", run="r2")
    said = json.dumps([x for x in fake.seen[3][0]["messages"][-1]["content"] if x["type"] == "tool_result"])
    assert "slot 6 for 12 hours" in said and "Their own knowledge" in said and "Dry filament" in said

    kept, = me.ask("/api/memory")[1]["settings"]
    assert kept["name"] == PETG["name"] and "236" in kept["says"]
    from studio3d.dsl import box
    part = str(app.tmp / "b.stl")
    box(20, 20, 5).on_bed().export(part) if hasattr(box(1, 1, 1), "export") else box(20, 20, 5).on_bed().mesh.export(part)
    fit = lambda brand: know.tune(p := settings.build("h3c", "PETG", "everyday", brand), part, "h3c", "everyday", brand, None) and p        # noqa: E731
    p = fit("SUNLU PETG")
    assert set(p["filament"]["nozzle_temperature"]) == {"236"} and set(fit("ELEGOO PETG")["filament"]["nozzle_temperature"]) != {"236"}
    chosen = settings.build("h3c", "PETG", "everyday", "SUNLU PETG", {"filament": {"nozzle_temperature": 241}})
    know.tune(chosen, part, "h3c", "everyday", "SUNLU PETG", {"filament": {"nozzle_temperature": 241}})
    assert set(chosen["filament"]["nozzle_temperature"]) == {"241"}                                    # what they pick for a print still wins
    # newer knowledge leaves it alone
    app.published = pack(SHIPPED, "2090.1.1")
    assert app.look()["version"] == "2090.1.1"
    assert set(fit("SUNLU PETG")["filament"]["nozzle_temperature"]) == {"236"} and me.ask("/api/memory")[1]["settings"][0]["id"] == kept["id"]
    assert me.ask("/api/memory", {"forget": kept["id"]})[1]["settings"] == [] and set(fit("SUNLU PETG")["filament"]["nozzle_temperature"]) != {"236"}


def test_outside_agents_use_it_too(app):
    key = app.me.ask("/api/account/agent", {"name": "Desk"})[1]
    key = key.get("key") or key["agent"]["key"]

    def do(name, **inputs):
        st, d = app.me.ask("/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": inputs}},
                           {"Authorization": f"Bearer {key}", "Accept": "application/json", "MCP-Protocol-Version": "2025-06-18"})
        assert st == 200, d
        return d["result"].get("isError", False), d["result"]["content"][0]["text"]
    assert not do("memory_keep", text="Prints signs for a cafe")[0]
    assert not do("memory_keep", title="Sign sizes", text="Table signs are 80 by 50 mm, 3 mm thick.")[0]
    assert "80 by 50" in do("memory_read", question="how big are the table signs")[1]
    err, said = do("memory_keep", text="the password is hunter")
    assert err and "never remembered" in said
    n = json.loads(do("memory_read")[1])["memories"][0]["id"]
    assert not do("memory_forget", number=n)[0] and app.me.ask("/api/memory")[1]["memories"] == []
    assert app.me.ask("/api/memory")[1]["notes"][0]["title"] == "Sign sizes"
