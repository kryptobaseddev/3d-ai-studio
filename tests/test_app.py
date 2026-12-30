"""The whole app as people meet it: the web server in front, the engine behind. Needs Node and a build of web/."""
import base64
import contextlib
import hmac
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

import pytest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
pytestmark = pytest.mark.skipif(not shutil.which("node") or not os.path.exists(os.path.join(ROOT, "web/dist/server/server.js")),
                                reason="needs Node and `npm run build` in web/")
ME = {"name": "Ada", "email": "ada@example.com", "password": "correct horse"}


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a):
        return None


@contextlib.contextmanager
def serving(tmp_path):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    env = {**os.environ, "PYTHONPATH": os.path.join(ROOT, "harness"), "STUDIO3D_CONFIG": str(tmp_path / "cfg")}
    log = open(tmp_path / "log", "w+")
    p = subprocess.Popen([sys.executable, "-m", "studio3d.cli", "app", "serve", "--port", str(port), "--out", str(tmp_path / "out")],
                         env=env, stdout=log, stderr=log)
    opener = urllib.request.build_opener(NoRedirect)

    def go(path, body=None, cookie=None, **headers):
        h = {"Origin": base, "X-App": "1", "Content-Type": "application/json", **({"Cookie": cookie} if cookie else {}),
             **{k.replace("_", "-"): v for k, v in headers.items()}}
        r = urllib.request.Request(base + path, None if body is None else json.dumps(body).encode(), h)
        try:
            with opener.open(r, timeout=30) as x:
                return x.status, x.read(), x.headers
        except urllib.error.HTTPError as e:
            return e.code, e.read(), e.headers

    for _ in range(100):
        try:
            if go("/health")[0] == 200:
                break
        except OSError:
            time.sleep(0.2)
    else:
        raise AssertionError((tmp_path / "log").read_text())
    go.port = port
    try:
        yield go
    finally:
        p.terminate()
        p.wait(15)
        log.close()


@pytest.fixture
def site(tmp_path):
    with serving(tmp_path) as go:
        yield go


def cookies(headers):
    return "; ".join(c.split(";")[0] for c in headers.get_all("Set-Cookie") or [])


def test_one_owner_and_a_real_login(site):
    status, _, h = site("/")
    assert status in (302, 307) and h["Location"].endswith("/welcome")
    assert site("/api/home")[0] == 401
    assert site("/api/auth/sign-up/email", {**ME, "password": "short"})[0] == 400
    status, _, h = site("/api/auth/sign-up/email", ME)
    me = cookies(h)
    assert status == 200 and site("/api/jobs", cookie=me)[0] == 200
    assert site("/api/auth/sign-up/email", {**ME, "email": "eve@example.com"})[0] == 403
    assert site("/api/auth/sign-in/email", {**ME, "password": "wrong horse"})[0] == 401
    code = json.loads(site("/api/auth/pair/start", {}, me)[1])["code"]           # the QR code for a phone
    assert site("/api/auth/pair/start", {})[0] == 401
    status, _, h = site("/api/auth/pair/finish", {"code": code})
    assert status == 200 and site("/api/jobs", cookie=cookies(h))[0] == 200
    assert site("/api/auth/pair/finish", {"code": code})[0] >= 400


def test_outsiders_and_agents_stay_out(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    assert site("/", Host="evil.example")[0] == 403                              # DNS rebinding
    assert site("/api/jobs", cookie=me, Origin="https://evil.example")[0] == 403
    assert site("/api/account/agent", {}, me, X_App="")[0] == 403      # another site's form
    for forged in ({"X_Person": "x"}, {"X_Private": "1"}, {"X_Engine_Secret": "x", "X_Person": "x"}):
        assert site("/api/jobs", **forged)[0] == 401                             # the engine's own headers mean nothing here
    assert site("/api/printer/allow", {}, me, X_Private="1")[0] == 400           # still an ordinary call by a person
    key = json.loads(site("/api/account/agent", {}, me)[1])["key"]
    ask = {"jsonrpc": "2.0", "id": 1, "method": "tools/list"}
    assert site("/mcp", ask, Authorization=f"Bearer {key}")[0] == 200 and site("/mcp", ask)[0] == 401
    assert site("/api/print/approve", {}, Authorization=f"Bearer {key}")[0] == 401
    csp = site("/welcome")[2]["Content-Security-Policy"]
    assert "'unsafe-inline'" not in csp.split("script-src")[1].split(";")[0]


def test_dropped_connections_do_not_stop_the_app(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    for _ in range(15):
        s = socket.create_connection(("127.0.0.1", site.port))
        s.sendall(f"POST /api/upload HTTP/1.1\r\nHost: 127.0.0.1:{site.port}\r\nCookie: {me}\r\nX-App: 1\r\nContent-Length: 9000\r\n\r\nhalf".encode())
        time.sleep(0.03)
        s.close()
    time.sleep(0.5)
    assert site("/api/jobs", cookie=me)[0] == 200


@pytest.fixture
def behind_a_proxy(monkeypatch):
    monkeypatch.setenv("STUDIO3D_PROXIES", "10.9.0.0/16, 127.0.0.1")


def _guess(site, seen):
    return site("/api/auth/sign-in/email", {**ME, "password": "wrong horse"}, X_Forwarded_For=seen)[0]


def test_a_stranger_behind_the_proxy_cannot_lock_the_owner_out(behind_a_proxy, site):
    site("/api/auth/sign-up/email", ME)
    # what a caller writes itself comes first, and is not believed
    assert [_guess(site, f"9.9.9.{i}, 203.0.113.5") for i in range(12)][-2:] == [429, 429]
    assert site("/api/auth/sign-in/email", ME, X_Forwarded_For="198.51.100.7")[0] == 200


def test_without_a_known_proxy_nobody_can_pretend_to_be_someone_else(site):
    site("/api/auth/sign-up/email", ME)
    assert [_guess(site, f"203.0.113.{i}") for i in range(12)][-2:] == [429, 429]


def _code(uri, ahead=0):
    """What an authenticator app shows."""
    key = base64.b32decode((s := urllib.parse.parse_qs(urllib.parse.urlparse(uri).query)["secret"][0]) + "=" * (-len(s) % 8))
    d = hmac.new(key, struct.pack(">Q", int(time.time()) // 30 + ahead), "sha1").digest()
    return f"{(struct.unpack('>I', d[d[-1] & 15:][:4])[0] & 0x7FFFFFFF) % 10**6:06d}"


def test_two_step_sign_in(site):
    me = cookies(site("/api/auth/sign-up/email", ME)[2])
    pw = {"password": ME["password"]}
    assert site("/api/auth/two-factor/enable", {"password": "wrong horse"}, me)[0] == 400
    setup = json.loads(site("/api/auth/two-factor/enable", pw, me)[1])
    assert site("/api/jobs", cookie=cookies(site("/api/auth/sign-in/email", ME)[2]))[0] == 200     # not on until a code was right
    status, _, h = site("/api/auth/two-factor/verify-totp", {"code": _code(setup["totpURI"])}, me)
    assert status == 200
    me = cookies(h) or me

    status, body, h = site("/api/auth/sign-in/email", ME)
    half = "; ".join(c for c in cookies(h).split("; ") if not c.endswith("="))
    assert status == 200 and json.loads(body)["twoFactorRedirect"] is True
    assert site("/api/jobs", cookie=half)[0] == 401                                                # the password alone opens nothing
    assert site("/api/auth/two-factor/verify-totp", {"code": "000000"}, half)[0] == 401
    status, _, h = site("/api/auth/two-factor/verify-totp", {"code": _code(setup["totpURI"], 1)}, half)
    assert status == 200 and site("/api/jobs", cookie=cookies(h))[0] == 200

    backup = {"code": setup["backupCodes"][0]}
    for expected in (200, 401):                                                                    # a backup code works once
        half = "; ".join(c for c in cookies(site("/api/auth/sign-in/email", ME)[2]).split("; ") if not c.endswith("="))
        assert site("/api/auth/two-factor/verify-backup-code", backup, half)[0] == expected
    assert site("/api/auth/two-factor/disable", pw, me)[0] == 200
    assert "twoFactorRedirect" not in json.loads(site("/api/auth/sign-in/email", ME)[1])


def test_a_shared_link_and_an_installed_app_have_their_pictures(tmp_path, monkeypatch):
    """Someone who is not signed in, such as a messaging app, sees the picture; a phone finds every icon the manifest names."""
    import io
    from PIL import Image
    monkeypatch.setenv("STUDIO3D_URL", "https://bambuly.example.com/")
    with serving(tmp_path) as go:
        page = go("/welcome")[1].decode()
        assert '<meta property="og:image" content="https://bambuly.example.com/share.jpg"' in page and 'content="summary_large_image"' in page
        status, picture, headers = go("/share.jpg")
        assert status == 200 and headers["Content-Type"] == "image/jpeg" and len(picture) < 300_000
        assert Image.open(io.BytesIO(picture)).size == (1200, 630)
        icons = json.loads(go("/app.webmanifest")[1])["icons"]
        assert {i["purpose"] for i in icons} == {"any", "maskable", "monochrome"}
        for i in icons:
            if i["type"] == "image/png":
                assert "x".join(map(str, Image.open(io.BytesIO(go(i["src"])[1])).size)) == i["sizes"]
        for link in ("/favicon.ico", "/icon-180.png"):
            assert f'href="{link}"' in page and go(link)[0] == 200
