"""Agents that sign in, such as claude.ai: from the first refused call to a working one. Needs Node and a build of web/."""
import base64
import hashlib
import json
import os
import urllib.parse
import urllib.request

import pytest
from test_app import ME, cookies, serving
from test_app import pytestmark  # noqa: F401  (skips without Node or a build)
from test_people import add

HOSTED, CODE = "https://claude.ai/oauth/hosted", "https://claude.ai/oauth/code"
BACK = "https://claude.ai/api/mcp/auth_callback"
FAKES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fakes", "clients.mjs")
SECRET = "a" * 50
LIST = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "designs_list", "arguments": {}}}


@pytest.fixture
def site(tmp_path, monkeypatch):
    monkeypatch.setenv("NODE_OPTIONS", f"--import={FAKES}")
    monkeypatch.delenv("STUDIO3D_URL", raising=False)
    with serving(tmp_path) as go:
        go.base = f"http://localhost:{go.port}"
        yield go


def form(site, path, **fields):
    """As an agent's server sends it: no cookies, no origin."""
    r = urllib.request.Request(site.base + path, urllib.parse.urlencode(fields).encode(), {"Content-Type": "application/x-www-form-urlencoded"})
    try:
        with urllib.request.urlopen(r, timeout=30) as x:
            return x.status, json.loads(x.read() or "{}")
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or "{}")


def mcp(site, token=None, body=LIST):
    # serving() talks to 127.0.0.1; the app's own address here is localhost
    return site("/mcp", body, Host=f"localhost:{site.port}", Origin=site.base, **({"Authorization": f"Bearer {token}"} if token else {}))


def ask(site, cookie, client=HOSTED, back=BACK, **more):
    q = {"response_type": "code", "client_id": client, "redirect_uri": back, "state": "12345", "scope": "mcp offline_access", "resource": f"{site.base}/mcp",
         "code_challenge": base64.urlsafe_b64encode(hashlib.sha256(SECRET.encode()).digest()).decode().rstrip("="), "code_challenge_method": "S256", **more}
    return site("/api/auth/oauth2/authorize?" + urllib.parse.urlencode(q), cookie=cookie, Host=f"localhost:{site.port}", Origin=site.base)


def packed(site, answer):
    """The signed request, as the Allow page sends it back."""
    status, _, h = answer
    assert status == 302 and "/connect/start?" in h["Location"], h["Location"]
    q = urllib.parse.urlparse(h["Location"]).query
    status, _, h = site(f"/connect/start?{q}")
    assert status == 302
    return base64.urlsafe_b64decode((s := h["Location"].split("q=q")[1]) + "=" * (-len(s) % 4)).decode()


def answer(site, cookie, query, yes=True):
    return site("/api/auth/oauth2/consent", {"accept": yes, "oauth_query": query}, cookie, Host=f"localhost:{site.port}", Origin=site.base)


def connect(site, cookie, client=HOSTED, back=BACK):
    status, body, _ = answer(site, cookie, packed(site, ask(site, cookie, client, back)))
    assert status == 200, body
    url = json.loads(body)["url"]
    assert url.startswith(back + "?")
    q = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(url).query))
    assert q["state"] == "12345"
    status, got = form(site, "/api/auth/oauth2/token", grant_type="authorization_code", code=q["code"], redirect_uri=back, client_id=client, code_verifier=SECRET, resource=f"{site.base}/mcp")
    assert status == 200, got
    return got


def agents(site, cookie):
    return json.loads(site("/api/account", cookie=cookie)[1])["agents"]


def test_claude_finds_the_way_in(site):
    status, _, h = mcp(site)
    assert status == 401
    where = h["WWW-Authenticate"].split('resource_metadata="')[1].split('"')[0]
    page = json.loads(site(where.removeprefix(site.base), Host=f"localhost:{site.port}", Origin=site.base)[1])
    assert page["resource"] == f"{site.base}/mcp" and page["resource_name"] == "Bambuly MCP"
    issuer = page["authorization_servers"][0]
    at = json.loads(site("/.well-known/oauth-authorization-server" + issuer.removeprefix(site.base), Host=f"localhost:{site.port}", Origin=site.base)[1])
    assert at["issuer"] == issuer and at["client_id_metadata_document_supported"] is True and "none" in at["token_endpoint_auth_methods_supported"]
    assert at["code_challenge_methods_supported"] == ["S256"] and "offline_access" in at["scopes_supported"] and "registration_endpoint" not in at


def test_an_agent_signs_in_as_the_person_who_allowed_it(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    got = connect(site, me)
    status, body, _ = mcp(site, got["access_token"])
    assert status == 200 and "result" in json.loads(body)
    [a] = agents(site, me)
    assert (a["name"], a["site"], a["prints"], a["credits"]) == ("Claude", "claude.ai", False, False)

    status, fresh = form(site, "/api/auth/oauth2/token", grant_type="refresh_token", refresh_token=got["refresh_token"], client_id=HOSTED)
    assert status == 200 and mcp(site, fresh["access_token"])[0] == 200

    # a token opens /mcp and nothing else
    assert site("/api/jobs", Authorization=f"Bearer {fresh['access_token']}")[0] == 401
    # changing one letter spoils it
    assert mcp(site, fresh["access_token"][:-8] + "AAAAAAAA")[0] == 401

    # removed in Settings: out at once, and back only when the person says so again
    assert site("/api/account/agent/remove", {"id": a["id"]}, me)[0] == 200
    status, _, h = mcp(site, fresh["access_token"])
    assert status == 401 and "resource_metadata" in h["WWW-Authenticate"]
    packed(site, ask(site, me))
    assert agents(site, me) == []


def test_switches_stay_and_people_stay_apart(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    ann_id, ann = add(site, me)
    connect(site, me)
    [mine] = agents(site, me)
    site("/api/account/agent/allow", {"id": mine["id"], "what": "prints", "on": True}, me)
    hers = connect(site, ann)
    [a] = agents(site, ann)
    assert a["id"] != mine["id"] and a["prints"] is False
    connect(site, me)
    assert [x["prints"] for x in agents(site, me)] == [True]
    assert mcp(site, hers["access_token"])[0] == 200
    assert site("/api/auth/people/change", {"id": ann_id, "blocked": True}, me)[0] == 200
    assert mcp(site, hers["access_token"])[0] == 401


def test_an_agent_that_signed_in_needs_the_switch_for_reports_too(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    token = connect(site, me)["access_token"]
    ask = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "report_prepare", "arguments": {"kind": "idea", "title": "A clock", "want": "See the time.", "why": "It is small."}}}
    names = lambda: [r["agent"] for r in json.loads(site("/api/report/prepared", cookie=me)[1])["waiting"]]
    assert "only the person can allow this" in mcp(site, token, ask)[1].decode() and names() == []
    [a] = agents(site, me)
    assert a["reports"] is False and site("/api/account/agent/allow", {"id": a["id"], "what": "reports", "on": True}, me)[0] == 200
    assert "Nothing was sent" in mcp(site, token, ask)[1].decode() and names() == ["Claude"]
    assert site("/api/report/prepared", Authorization=f"Bearer {token}")[0] == 401
    site("/api/account/agent/remove", {"id": a["id"]}, me)
    assert mcp(site, token, ask)[0] == 401 and names() == ["Claude"]


def test_claude_code_comes_back_on_any_port(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    assert mcp(site, connect(site, me, CODE, "http://localhost:53118/callback")["access_token"])[0] == 200


def test_what_is_refused(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    # someone else's address to go back to, and no address of its own
    for client, back in ((HOSTED, "https://evil.example/cb"), ("https://claude.ai/oauth/unknown", BACK), ("made-up", BACK)):
        status, _, h = ask(site, me, client, back)
        assert "/connect/start" not in (h["Location"] or "") and "evil.example" not in (h["Location"] or "")
    query = packed(site, ask(site, me))
    assert answer(site, me, query.replace("claude.ai", "evil.example", 1))[0] == 400          # changed on the way
    assert answer(site, None, query)[0] == 401                                                  # nobody signed in
    status, body, _ = answer(site, me, query, yes=False)
    assert status == 200 and "error=access_denied" in json.loads(body)["url"]
    assert agents(site, me) == []
    # asks again even when the agent says it needn't
    _, _, h = ask(site, me, prompt="none")
    assert "/connect/start" in h["Location"]
    # signed out, the same page is where they sign in first
    packed(site, ask(site, None))


def test_the_plugins_other_addresses_are_shut(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    for path in ("oauth2/create-client", "oauth2/register", "oauth2/get-clients", "oauth2/userinfo", "oauth2/introspect", "oauth2/continue", "admin/oauth2/create-client",
                 "admin/oauth2/resources", "admin/oauth2/resources/x", "%6fauth2/get-clients", "oauth2/consent/", "token", "admin/list-users"):
        for body in (None, {}):
            assert site(f"/api/auth/{path}", body, me)[0] == 404, path


def test_no_sign_in_for_agents_without_a_safe_address(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_URL", "http://192.168.1.20:8765")
    with serving(tmp_path) as go:
        status, _, h = go("/mcp", LIST, Host="192.168.1.20:8765", Origin="http://192.168.1.20:8765")
        assert status == 401 and h["WWW-Authenticate"] == "Bearer"
        assert go("/.well-known/oauth-protected-resource/mcp")[0] == 404
        assert go("/api/auth/oauth2/authorize?client_id=x")[0] == 404


@pytest.mark.parametrize("q", ["", "?q=", "?q=1", "?q=qAAAA", "?q=q" + "A" * 9000])
def test_the_allow_page_without_a_request_says_so(site, q):
    assert site(f"/connect{q}")[0] in (302, 307)                                                 # signed out: sign in first
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    status, page, h = site(f"/connect{q}", cookie=me)
    if status == 307:                                                                            # the router drops what makes no sense
        assert h["Location"].endswith("/connect")
        status, page, _ = site("/connect", cookie=me)
    assert status == 200 and b"Start again" in page


def listed(site, cookie):
    return json.loads(site("/api/connected", cookie=cookie)[1])


def checked(site, cookie, aid):
    status, body, _ = site("/api/connected", {"do": "check", "id": aid}, cookie)
    assert status == 200, body
    return {(x["is"], x["says"].split(" ")[0]) for x in json.loads(body)["lines"]}


def test_connections_tell_what_is_used(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    got = connect(site, me)
    [a] = listed(site, me)["agents"]
    assert a["site"] == "claude.ai" and a["seen"] is None and a["used"] is None and a["until"] > a["made"] + 20 * 86400
    # looking at what there is, is not using it
    hello = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": "claude-ai", "version": "1.2"}}}
    name = json.loads(mcp(site, got["access_token"], hello)[1])["result"]["serverInfo"]
    assert name["title"] == "Bambuly MCP" and name["icons"][0]["src"] == f"{site.base}/icon-192.png"
    [a] = listed(site, me)["agents"]
    assert a["seen"] and a["used"] is None and (a["app"], a["version"], a["month"]) == ("claude-ai", "1.2", 0)
    for _ in range(3):
        mcp(site, got["access_token"])
    [a] = listed(site, me)["agents"]
    assert a["used"] and a["last"] == {"tool": "designs_list", "ok": True} and (a["today"], a["month"]) == (3, 3)
    bad = {**LIST, "params": {"name": "use_tool", "arguments": {"name": "print_get", "inputs": {"job": "nothing"}}}}
    mcp(site, got["access_token"], bad)
    [a] = listed(site, me)["agents"]
    assert a["last"] == {"tool": "print_get", "ok": False} and a["today"] == 4
    assert ("good", "Signed") in checked(site, me, a["id"])
    # the sign-in still counts after it has renewed itself, and no longer once it was taken back
    status, fresh = form(site, "/api/auth/oauth2/token", grant_type="refresh_token", refresh_token=got["refresh_token"], client_id=HOSTED)
    assert status == 200 and listed(site, me)["agents"][0]["until"] > 0
    form(site, "/api/auth/oauth2/revoke", token=fresh["refresh_token"], token_type_hint="refresh_token", client_id=HOSTED)
    assert listed(site, me)["agents"][0]["until"] == 0 and ("bad", "Its") in checked(site, me, a["id"])


def test_connections_have_names_and_stay_with_their_person(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    _, ann = add(site, me)
    first, second = (json.loads(site("/api/account/agent", {"name": "Claude Code"}, me)[1])["id"] for _ in range(2))
    assert [a["name"] for a in listed(site, me)["agents"]] == ["Claude Code", "Claude Code 2"]
    rename = lambda who, **d: site("/api/account/agent/rename", d, who)[0]  # noqa: E731
    assert rename(me, id=second, name="Mac mini") == 200 and rename(me, id=second, name="  ") == 400
    assert rename(ann, id=second, name="Hers") == 400 and site("/api/connected", {"do": "check", "id": second}, ann)[0] == 400
    assert [a["name"] for a in listed(site, me)["agents"]] == ["Claude Code", "Mac mini"] and listed(site, ann)["agents"] == []

    code = json.loads(site("/api/auth/pair/start", {}, me)[1])["code"]
    phone = cookies(site("/api/auth/pair/finish", {"code": code}, User_Agent="iPhone Safari")[2])
    devices = listed(site, me)["devices"]
    other = next(d for d in devices if not d["here"])
    assert len(devices) == 2 and other["what"] == "iPhone, Safari" and "token" not in other
    assert site("/api/connected", {"do": "name", "id": other["id"], "name": "My phone"}, me)[0] == 200
    for do in ({"do": "name", "name": "x"}, {"do": "end"}):
        assert site("/api/connected", {**do, "id": other["id"]}, ann)[0] == 400
    assert [d["name"] for d in listed(site, phone)["devices"] if d["here"]] == ["My phone"]
    assert site("/api/connected", {"do": "end", "id": other["id"]}, me, X_App="")[0] == 403
    assert site("/api/connected", {"do": "end", "id": other["id"]}, me)[0] == 200
    assert site("/api/connected", cookie=phone)[0] == 401 and len(listed(site, me)["devices"]) == 1
    assert site("/api/connected")[0] == 401
