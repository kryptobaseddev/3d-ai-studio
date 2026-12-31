"""Several people in one app: what is theirs, what an admin gives them, and what stays shut."""
import contextlib
import json
import os
import re
import sqlite3
import subprocess
import sys

import pytest

from studio3d.app.people import RIGHTS as ALL
from studio3d.app.server import load_features
from test_app import ME, ROOT, cookies, pytestmark, serving, site  # noqa: F401

BEN = {"name": "Ben", "email": "ben@example.com"}
RIGHTS = list(ALL[1:])
SOLID = b"solid x\n" + b"".join(b"facet normal 0 0 0\nouter loop\nvertex %s\nvertex %s\nvertex %s\nendloop\nendfacet\n" % t for t in
                              ((b"0 0 0", b"0 20 0", b"20 0 0"), (b"0 0 0", b"20 0 0", b"0 0 20"), (b"0 0 0", b"0 0 20", b"0 20 0"), (b"20 0 0", b"0 20 0", b"0 0 20"))) + b"endsolid x\n"


def ok(r):
    assert r[0] == 200, r[:2]
    return json.loads(r[1])


def first(go):
    return cookies(go("/api/auth/sign-up/email", ME)[2])


def has(*, admin=False, **may):
    """What to send for a person who may do these. Everyone may share and connect agents unless a test says otherwise."""
    may = {"share": True, "agents": True, **may}
    return {"role": "admin" if admin else None, "extra": [k for k, on in may.items() if on]}


def add(go, me, who=BEN, **may):
    """An admin adds someone, who then opens their link and chooses a password."""
    r = ok(go("/api/auth/people/add", {**who, **has(**may)}, me))
    status, body, h = go("/api/auth/people/join", {"code": r["code"], "password": "battery staple"})
    assert status == 200 and not json.loads(body)["signIn"]
    return r["id"], cookies(h)


def test_sign_up_is_shut_until_an_admin_opens_it(site):
    me = first(site)
    ann = {"name": "Ann", "email": "ann@example.com", "password": "long enough"}
    assert site("/api/auth/sign-up/email", ann)[0] == 403
    assert site("/api/auth/people/signups", {"on": True})[0] == 401
    ok(site("/api/auth/people/signups", {"on": True}, me))
    # nobody can hand themselves a role or a right
    status, body, h = site("/api/auth/sign-up/email", {**ann, "role": "admin", "prints": True, "home": "main"})
    if status != 200:
        status, body, h = site("/api/auth/sign-up/email", ann)
    ann_in = cookies(h)
    assert status == 200 and site("/api/auth/people/list", cookie=ann_in)[0] == 403
    site("/api/auth/update-user", {"role": "admin", "credits": True, "home": "main"}, ann_in)
    listed = ok(site("/api/auth/people/list", cookie=me))
    assert listed["signups"] and [(p["name"], p["first"], p["role"], p["may"]) for p in listed["people"]] == [
        ("Ada", True, "admin", ["admin", *RIGHTS]), ("Ann", False, listed["start"], ["share", "agents"])]
    ok(site("/api/auth/people/signups", {"on": False}, me))
    assert site("/api/auth/sign-up/email", {**ann, "email": "eve@example.com"})[0] == 403
    for path in ("create-user", "set-role", "impersonate-user", "remove-user", "set-user-password", "list-users"):       # the plugin's own doors
        assert site(f"/api/auth/admin/{path}", {}, me)[0] == 404


def test_a_link_works_once_and_only_whole(site):
    me = first(site)
    r = ok(site("/api/auth/people/add", {**BEN}, me))
    assert site("/api/auth/people/add", {**BEN, "email": "BEN@example.com"}, me)[0] == 400
    assert site("/api/auth/sign-in/email", {**BEN, "password": ""})[0] >= 400
    again = ok(site("/api/auth/people/link", {"id": r["id"]}, me))["code"]
    for bad in (r["code"], again[:-1], again + "x", r["id"], "main.", "main.x", f"{r['id']}."):         # a new link ends the old one
        assert site("/api/auth/people/join", {"code": bad, "password": "battery staple"})[0] == 400
    assert site("/api/auth/people/join", {"code": again, "password": "short"})[0] == 400
    assert site("/api/auth/people/join", {"code": again, "password": "battery staple"})[0] == 200
    assert site("/api/auth/people/join", {"code": again, "password": "battery staple"})[0] == 400
    assert site("/api/auth/sign-in/email", {**BEN, "password": "battery staple"})[0] == 200


def test_everyone_has_their_own_things(site):
    me = first(site)
    _, ben = add(site, me)

    def send(who, name):
        import http.client
        c = http.client.HTTPConnection("127.0.0.1", site.port)
        c.request("POST", "/api/upload", SOLID, {"Cookie": who, "X-App": "1", "X-File-Name": name, "X-Home": "main"})
        assert c.getresponse().status == 200
    send(me, "secret.stl")
    ok(site("/api/prepare", {"upload": "secret.stl", "printer": "a1", "material": "PLA", "goal": "everyday"}, me))
    assert [j["job"] for j in ok(site("/api/jobs", cookie=me))["jobs"]] == ["secret"]
    for forged in ({}, {"X_Home": "main"}, {"X_May": "admin"}):
        assert ok(site("/api/jobs", cookie=ben, **forged))["jobs"] == []
    assert site("/files/secret/print.stl", cookie=ben)[0] == 404 and site("/files/secret/print.stl", cookie=me)[0] == 200
    assert site("/api/upload?name=secret.stl", cookie=ben)[0] == 400
    assert site("/api/jobs/delete", {"jobs": ["secret"]}, ben)[0] == 400
    send(ben, "secret.stl")                                                      # the same name is no clash
    ok(site("/api/prepare", {"upload": "secret.stl", "printer": "a1", "material": "PLA", "goal": "everyday"}, ben))
    ok(site("/api/jobs/delete", {"jobs": ["secret"]}, ben))
    assert site("/files/secret/print.stl", cookie=me)[0] == 200

    # templates: everyone's are their own until they share them
    def seen(who):
        return {t["name"]: (t["from"], t["creator"]) for t in ok(site("/api/tools", cookie=who))["tools"] if t["name"].endswith(" foot")}
    ada = ok(site("/api/templates/save", {"tool": "spacer", "name": "Ada foot", "params": {}}, me))["id"]
    ok(site("/api/templates/save", {"tool": "spacer", "name": "Ben foot", "params": {}}, ben))
    assert seen(me) == {"Ada foot": ("mine", "Ada")} and seen(ben) == {"Ben foot": ("mine", "Ben")}
    assert site("/api/tools/make", {"tool": ada, "params": {}}, ben)[0] == 400 and site(f"/api/templates/share?ids={ada}", cookie=ben)[0] == 400
    assert site("/api/shelf/share", {"id": ada, "on": True}, ben)[0] == 400
    ok(site("/api/shelf/share", {"id": ada, "on": True}, me))
    assert seen(ben) == {"Ada foot": ("shared", "Ada"), "Ben foot": ("mine", "Ben")}
    for path in ("templates/delete", "shelf/delete", "shelf/share"):
        assert site(f"/api/{path}", {"id": ada, "on": False}, ben)[0] in (400, 403), path
    ok(site("/api/templates/mark", {"id": ada, "hide": True}, ben))
    assert not next(t for t in ok(site("/api/tools", cookie=me))["tools"] if t["id"] == ada)["hide"]
    ok(site("/api/tools/make", {"tool": ada, "params": {}}, ben))


def test_models_are_shared_by_choice_and_outlive_an_account(site):
    me = first(site)
    uid, ben = add(site, me)
    def send(who, name, path="/api/shelf/add"):
        import http.client
        c = http.client.HTTPConnection("127.0.0.1", site.port)
        c.request("POST", path, SOLID, {"Cookie": who, "X-App": "1", "X-File-Name": name, "X-User": "someone", "X-Name": "Mallory"})
        r = c.getresponse()
        assert r.status == 200
        return json.loads(r.read())["added"][0]["id"]
    names = lambda who: [(m["name"], m["mine"], m["creator"]) for m in ok(site("/api/shelf", cookie=who))["models"]]
    a = send(ben, "Hook.stl")
    assert names(ben) == [("Hook", True, "Ben")] and names(me) == []                        # an admin doesn't see it either
    for path in ("file", "picture"):
        assert site(f"/api/shelf/{path}?id={a}", cookie=me)[0] == 404
    assert site("/api/shelf/folder", cookie=ben)[0] == 403 and site("/api/shelf/folder", {"place": "models", "path": "x.stl"}, ben)[0] == 403
    ok(site("/api/shelf/share", {"id": a, "on": True}, ben))
    assert names(me) == [("Hook", False, "Ben")]
    ok(site("/api/auth/people/remove", {"id": uid}, me))
    assert names(me) == [("Hook", True, "Ben")]


def test_rights_are_given_and_taken_back(site):
    me = first(site)
    uid, ben = add(site, me)
    shut = {"prints": ("/api/print/request", "/api/printer/control", "/api/spools/add", "/api/print-settings/save"), "admin": ("/api/printer/save", "/api/maker/keys", "/api/open", "/api/printer/%73ave")}
    for paths in shut.values():
        for p in paths:
            assert site(p, {}, ben)[0] == 403, p
    assert site("/api/printer/report?name=x", cookie=ben)[0] == 403
    assert site("/api/printer/camera.mjpg?name=x", cookie=ben)[0] == 403 and site("/api/chat", {}, ben)[0] == 403
    ok(site("/api/auth/people/change", {"id": uid, **has(prints=True, filament=True, settings=True)}, me))
    for p in shut["prints"]:
        assert site(p, {}, ben)[0] == 400, p                                     # let in, then told what is missing
    for p in shut["admin"]:
        assert site(p, {}, ben)[0] == 403, p
    for path in ("list", "add", "change", "link", "remove", "signups", "start", "role", "role-remove", "sign-out"):
        assert site(f"/api/auth/people/{path}", None if path == "list" else {"id": uid, **has(admin=True), "on": True, "may": [], **BEN}, ben)[0] == 403
    ok(site("/api/auth/people/change", {"id": uid, **has()}, me))
    assert site("/api/print/request", {}, ben)[0] == 403


def agent(go, who):
    r = ok(go("/api/account/agent", {"name": "Laptop"}, who))

    def use(tool, /, **inputs):
        s, b, _ = go("/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": inputs}}, Authorization=f"Bearer {r['key']}")
        return s if s != 200 else json.loads(b)["result"]
    return r["id"], use


def test_an_agent_can_do_no_more_than_its_person(site):
    me = first(site)
    uid, ben = add(site, me)
    mine, use_mine = agent(site, me)
    his, use_his = agent(site, ben)
    assert [a["id"] for a in ok(site("/api/account", cookie=ben))["agents"]] == [his]
    for path in ("allow", "remove"):
        assert site(f"/api/account/agent/{path}", {"id": mine, "what": "prints", "on": True}, ben)[0] == 400
    ok(site("/api/account/agent/allow", {"id": his, "what": "prints", "on": True}, ben))
    r = use_his("use_tool", name="print_request", inputs={"job": "x", "printer": "y"})
    assert r["isError"] and "admin" in r["content"][0]["text"]
    assert not use_his("design_make", tool="spacer", params={}, name="foot")["isError"]
    assert "foot" in use_his("use_tool", name="designs_list", inputs={})["content"][0]["text"]
    assert "foot" not in use_mine("use_tool", name="designs_list", inputs={})["content"][0]["text"]
    ok(site("/api/auth/people/change", {"id": uid, "blocked": True}, me))
    assert use_his("overview") == 401 and site("/api/jobs", cookie=ben)[0] == 401
    assert site("/api/auth/sign-in/email", {**BEN, "password": "battery staple"})[0] == 403
    ok(site("/api/auth/people/change", {"id": uid, "blocked": False}, me))
    assert use_his("overview")["isError"] is False and use_mine("overview")["isError"] is False


def test_removing_someone_takes_only_their_things(site, tmp_path):
    me = first(site)
    uid, ben = add(site, me)
    _, use_his = agent(site, ben)
    use_his("design_make", tool="spacer", params={}, name="foot")
    folder = tmp_path / "out" / "_people" / uid
    assert folder.is_dir()
    myself = next(p["id"] for p in ok(site("/api/auth/people/list", cookie=me))["people"] if p["first"])
    for what, body in (("remove", {}), ("change", has()), ("change", {"blocked": True})):
        assert site(f"/api/auth/people/{what}", {"id": myself, **body}, me)[0] == 400
    # another admin can't take over or throw out the first one
    ok(site("/api/auth/people/change", {"id": uid, **has(admin=True)}, me))
    for what, body in (("remove", {}), ("change", has()), ("change", {"blocked": True}), ("link", {})):
        assert site(f"/api/auth/people/{what}", {"id": myself, **body}, ben)[0] in (400, 403)
    cat, cat_in = add(site, ben, {"name": "Cat", "email": "cat@example.com"})
    ok(site("/api/tools/make", {"tool": "spacer", "params": {}}, cat_in))
    ok(site("/api/auth/people/remove", {"id": cat}, ben))
    assert folder.exists() and not (folder.parent / cat).exists()
    ok(site("/api/auth/people/remove", {"id": uid}, me))
    assert not any(folder.parent.iterdir()) and use_his("overview") == 401 and site("/api/jobs", cookie=ben)[0] == 401
    assert site("/api/jobs", cookie=me)[0] == 200 and (tmp_path / "out" / "_uploads").is_dir()


@contextlib.contextmanager
def older(tmp_path):
    """The accounts as an app from before there were several people left them."""
    db = sqlite3.connect(f"file:{tmp_path / 'cfg' / 'studio3d' / 'accounts.db'}?mode=rw", uri=True)
    db.execute("drop index user_home")
    db.execute("drop table app_settings")
    db.execute("drop table app_roles")
    for c in ("home", "prints", "chat", "credits", "role", "banned", "banReason", "banExpires"):
        db.execute(f'alter table "user" drop column "{c}"')
    db.execute('alter table session drop column "impersonatedBy"')
    yield db
    db.commit()
    db.close()


def test_an_update_keeps_the_account_and_makes_it_the_admin(tmp_path, monkeypatch):
    with serving(tmp_path) as go:
        me = first(go)
        ok(go("/api/templates/save", {"tool": "spacer", "name": "Old foot", "params": {}}, me))
        key = ok(go("/api/account/agent", {"name": "Old"}, me))["key"]
    with older(tmp_path):
        pass
    p = tmp_path / "cfg" / "studio3d" / "app-auth.json"
    d = json.loads(p.read_text())
    del d["agents"][0]["home"]
    p.write_text(json.dumps(d))
    with serving(tmp_path) as go:
        who, = ok(go("/api/auth/people/list", cookie=me))["people"]              # still signed in
        assert who["first"] and who["role"] == "admin"
        assert any(t["name"] == "Old foot" and t["mine"] for t in ok(go("/api/tools", cookie=me))["tools"])
        assert go("/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/list"}, Authorization=f"Bearer {key}")[0] == 200
        assert go("/api/auth/sign-up/email", {**BEN, "password": "long enough"})[0] == 403
        env = {**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness"), "STUDIO3D_CONFIG": str(tmp_path / "cfg")}
        out = json.loads(subprocess.run([sys.executable, "-m", "studio3d.cli", "app", "password"], env=env, capture_output=True, check=True).stdout)
        code = out["open"].split("#join=")[1]
        assert go("/api/auth/people/join", {"code": "main.wrong", "password": "a new password"})[0] == 400
        assert go("/api/auth/people/join", {"code": code, "password": "a new password"})[0] == 200
        assert go("/api/auth/people/join", {"code": code, "password": "a new password"})[0] == 400
        assert go("/api/jobs", cookie=me)[0] == 401                              # everywhere else is signed out
        assert go("/api/auth/sign-in/email", {**ME, "password": "a new password"})[0] == 200


def test_the_admins_address_can_be_set(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_ADMIN", "Boss@example.com")
    with serving(tmp_path) as go:
        assert go("/api/auth/sign-up/email", ME)[0] == 403
        assert go("/api/auth/sign-up/email", {**ME, "email": "boss@example.com"})[0] == 200


def test_strangers_cannot_claim_a_new_app(tmp_path, monkeypatch):
    with serving(tmp_path) as go:
        for who in ({"X-Forwarded-For": "203.0.113.9"}, {"X-Forwarded-For": "192.168.1.5, 203.0.113.9"}, {"X-Real-IP": "2001:db8::1"}, {"X-Forwarded-For": "nonsense"}):
            status, said, _ = go("/api/auth/sign-up/email", ME, **who)
            assert status == 403 and "from the internet" in str(said)
        assert go("/api/auth/sign-up/email", ME, **{"X-Forwarded-For": "192.168.1.5, 100.100.1.2"})[0] == 200
    monkeypatch.setenv("STUDIO3D_ADMIN", ME["email"])
    (tmp_path / "other").mkdir()
    with serving(tmp_path / "other") as go:
        assert go("/api/auth/sign-up/email", ME, **{"X-Forwarded-For": "203.0.113.9"})[0] == 200


def test_nobody_becomes_admin_by_signing_up_with_the_admins_address(tmp_path, monkeypatch):
    with serving(tmp_path) as go:
        me = cookies(go("/api/auth/sign-up/email", ME)[2])
        assert go("/api/auth/people/signups", {"on": True}, me)[0] == 200
    monkeypatch.setenv("STUDIO3D_ADMIN", "boss@example.com")
    with serving(tmp_path) as go:
        assert go("/api/auth/sign-up/email", {**ME, "email": "BOSS@example.com"})[0] == 403
        assert go("/api/auth/sign-up/email", {**ME, "email": "someone@example.com"})[0] == 200


OPEN = """designs/use account/agent/allow account/agent/check account/agent/remove account/agent/rename add/look add/done add/open fins/place fins/try find/add find/fetch find/link find/temp/clear find/use job/edit jobs/delete jobs/hide
    library/use prints/tune plates/start plates/paint plates/save plates/change plates/upload plates/ready plates/delete
    maker/* prepare report/delete report/look shelf/add shelf/copy shelf/delete shelf/edit shelf/keep shelf/mark shelf/share shelf/use print-settings print-settings/check print/refuse templates/bring templates/delete templates/edit templates/mark templates/save
    tools/make tools/piece tools/upload upload""".split()


def test_every_changing_route_is_open_on_purpose():
    """Adding a route? Put it in RULES in web/src/server/rights.ts, or here if anyone signed in may use it."""
    rules = [(m, p) for m, p in re.findall(r'\["(\S+)", "(/api/[^"]+)", (?:"|null)', open(os.path.join(ROOT, "web/src/server/rights.ts")).read())]
    new = []
    for f in load_features():
        for key in f.routes:
            method, path = key.split(" ")
            if method != "GET" and path.removeprefix("/api/") not in OPEN and not any(p == path or p.endswith("*") and path.startswith(p[:-1]) for _, p in rules):
                new.append(key)
    assert not new


def person(go, me, uid):
    return next(p for p in ok(go("/api/auth/people/list", cookie=me))["people"] if p["id"] == uid)


def test_a_role_decides_for_everyone_who_has_it(site):
    me = first(site)
    listed = ok(site("/api/auth/people/list", cookie=me))
    roles = {r["name"]: r for r in listed["roles"]}
    assert {n: r["may"] for n, r in roles.items()} == {"Maker": [r for r in RIGHTS if r != "credits"], "Designer": ["share", "agents"], "Guest": []}
    assert listed["start"] == roles["Designer"]["id"]
    kid = ok(site("/api/auth/people/role", {"name": "Kid", "may": ["prints"]}, me))
    uid, ben = add(site, me)
    ok(site("/api/auth/people/change", {"id": uid, "role": kid["id"], "extra": ["prints", "chat"]}, me))
    p = person(site, me, uid)
    assert (p["role"], p["extra"], p["may"]) == (kid["id"], ["chat"], ["prints", "chat"])             # what the role has is no extra
    assert site("/api/printer/control", {}, ben)[0] == 400
    assert site("/api/printer/filament", {}, ben)[0] == 403 and site("/api/spools/add", {}, ben)[0] == 403 and site("/api/print-settings/save", {}, ben)[0] == 403
    # changing the role changes what they may do, from the next click on
    ok(site("/api/auth/people/role", {"id": kid["id"], "name": "Kid", "may": ["filament"]}, me))
    assert site("/api/printer/control", {}, ben)[0] == 403 and site("/api/printer/filament", {}, ben)[0] == 400
    assert person(site, me, uid)["may"] == ["filament", "chat"]
    # one that is in use, or for new people, stays
    assert site("/api/auth/people/role-remove", {"id": kid["id"]}, me)[0] == 400
    assert site("/api/auth/people/role-remove", {"id": listed["start"]}, me)[0] == 400
    for bad in ({"name": "kid", "may": []}, {"name": "Admin", "may": []}, {"name": "", "may": []}, {"name": "X", "may": ["admin"]}, {"id": "nope", "name": "X", "may": []}):
        assert site("/api/auth/people/role", bad, me)[0] in (400, 404), bad
    for bad in ("user", "can:chat", "admin,user", "nope", "constructor", "__proto__", f"{kid['id']},admin"):
        assert site("/api/auth/people/change", {"id": uid, "role": bad}, me)[0] == 400, bad
    ok(site("/api/auth/people/change", {"id": uid, "role": None, "extra": []}, me))
    ok(site("/api/auth/people/role-remove", {"id": kid["id"]}, me))
    assert person(site, me, uid)["may"] == []
    ok(site("/api/auth/people/start", {"role": roles["Guest"]["id"]}, me))
    ok(site("/api/auth/people/signups", {"on": True}, me))
    ann = cookies(site("/api/auth/sign-up/email", {"name": "Ann", "email": "ann@example.com", "password": "long enough"})[2])
    assert site("/api/account/agent", {"name": "x"}, ann)[0] == 403


def test_sharing_and_agents_can_be_held_back(site):
    me = first(site)
    uid, ben = add(site, me)
    t = ok(site("/api/templates/save", {"tool": "spacer", "name": "Foot", "params": {}}, ben))["id"]
    ok(site("/api/shelf/share", {"id": t, "on": True}, ben))
    _, use_his = agent(site, ben)
    assert use_his("overview")["isError"] is False
    ok(site("/api/auth/people/change", {"id": uid, "extra": []}, me))
    assert use_his("overview") == 401 and site("/api/account/agent", {"name": "x"}, ben)[0] == 403
    ok(site("/api/shelf/share", {"id": t, "on": False}, ben))                      # taking back is always theirs
    assert site("/api/shelf/share", {"id": t, "on": True}, ben)[0] in (400, 403)
    ok(site("/api/auth/people/change", {"id": uid, "extra": ["agents"]}, me))
    assert use_his("overview")["isError"] is False


def test_an_admin_sees_and_ends_sign_ins(site):
    me = first(site)
    uid, ben = add(site, me)
    again = cookies(site("/api/auth/sign-in/email", {**BEN, "password": "battery staple"})[2])
    got = ok(site(f"/api/auth/people/logins?id={uid}", cookie=me))
    assert len(got) == 2 and set(got[0]) == {"id", "on", "made", "seen"}
    assert site(f"/api/auth/people/logins?id={uid}", cookie=ben)[0] == 403
    ok(site("/api/auth/people/sign-out", {"id": uid, "login": got[0]["id"]}, me))
    assert sorted(site("/api/jobs", cookie=c)[0] for c in (ben, again)) == [200, 401]
    mine = next(p["id"] for p in ok(site("/api/auth/people/list", cookie=me))["people"] if p["first"])
    ok(site("/api/auth/people/sign-out", {"id": uid, "login": ok(site(f"/api/auth/people/logins?id={mine}", cookie=me))[0]["id"]}, me))
    assert site("/api/jobs", cookie=me)[0] == 200                                  # someone else's login under this name does nothing
    ok(site("/api/auth/people/sign-out", {"id": uid}, me))
    assert ok(site(f"/api/auth/people/logins?id={uid}", cookie=me)) == []
    _, cat = add(site, me, {"name": "Cat", "email": "cat@example.com"}, admin=True)
    assert site("/api/auth/people/sign-out", {"id": mine}, cat)[0] == 403


def test_the_update_and_going_back_keep_what_people_may_do(tmp_path):
    path = tmp_path / "cfg" / "studio3d" / "accounts.db"

    def columns(change=None):
        with contextlib.closing(sqlite3.connect(path)) as db, db:
            for q in change or ():
                db.execute(*q)
            return {r[0]: r[1:] for r in db.execute('select name, role, prints, chat, credits from "user"')}
    with serving(tmp_path) as go:
        me = first(go)
        ben, _ = add(go, me)
        cat, _ = add(go, me, {"name": "Cat", "email": "cat@example.com"})
    # as the version before left them
    columns([("drop table app_roles",), ("delete from app_settings where name = 'start'",), ("""update "user" set role = 'user', prints = 0, chat = 0, credits = 0 where role != 'admin'""",),
             ("""update "user" set prints = 1, chat = 1 where name = 'Ben'""",)])
    with serving(tmp_path) as go:
        listed = ok(go("/api/auth/people/list", cookie=me))
        named = {r["id"]: r["name"] for r in listed["roles"]}
        assert [(p["name"], named.get(p["role"], p["role"]), p["extra"]) for p in listed["people"]] == [("Ada", "admin", []), ("Ben", "Maker", []), ("Cat", "Designer", [])]
        ok(go("/api/auth/people/change", {"id": cat, "role": None, "extra": ["filament", "credits"]}, me))
    now = columns()
    assert now["Ben"][1:] == (1, 1, 0) and now["Cat"][1:] == (0, 0, 1)            # what an older version reads
    # there, an admin takes Claude from Ben
    columns([("""update "user" set chat = 0 where name = 'Ben'""",)])
    with serving(tmp_path) as go:
        assert person(go, me, ben)["may"] == ["prints", "filament", "settings", "share", "agents"]
        assert person(go, me, cat)["may"] == ["filament", "credits"]
