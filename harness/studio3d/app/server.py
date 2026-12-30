"""The web server: screens, API and MCP endpoint on one port."""
from __future__ import annotations

import base64
import hashlib
import importlib
import ipaddress
import json
import mimetypes
import os
import pkgutil
import re
import socket
import ssl
import subprocess
import sys
import threading
import traceback
from http.cookies import CookieError, SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qsl, unquote, urlparse

from ..easy import printer
from ..profiles import config_dir
from . import BRAND, auth, mcp_http
from .web import Feature, Request, Response

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
TYPES = {".webmanifest": "application/manifest+json", ".js": "text/javascript", ".woff2": "font/woff2"}
MAX_BODY = 200 * 1024 * 1024
FRIENDLY = (ValueError, FileNotFoundError, PermissionError, RuntimeError, TimeoutError, KeyError)
CSP = ("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; "
       "connect-src 'self' blob: data:; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; "
       "form-action 'self'; frame-ancestors 'none'")


def load_features() -> list[Feature]:
    """Every module in features/ that defines FEATURE. One that fails to load never takes the app down."""
    from . import features
    out = []
    for m in sorted(pkgutil.iter_modules(features.__path__), key=lambda m: m.name):
        try:
            f = getattr(importlib.import_module(f"{features.__name__}.{m.name}"), "FEATURE", None)
            if f:
                out.append(f)
        except Exception:
            print(f"feature {m.name} did not load", file=sys.stderr)
            traceback.print_exc()
    return out


def web_dir() -> str:
    return os.environ.get("STUDIO3D_WEB") or os.path.join(ROOT, "web", "dist")


def in_container() -> bool:
    return os.path.exists("/.dockerenv")


def page_csp(html: bytes) -> str:
    """The built page starts itself with small inline scripts. Allow exactly those, by their hash."""
    marks = {base64.b64encode(hashlib.sha256(m).digest()).decode()
             for m in re.findall(rb"<script(?![^>]*\ssrc=)[^>]*>(.*?)</script>", html, re.S) if m}
    return CSP.replace("script-src 'self'", " ".join(["script-src 'self'", *sorted(f"'sha256-{m}'" for m in marks)]))


def lan_ip() -> str | None:
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))      # picks a route; sends nothing
            return s.getsockname()[0]
    except OSError:
        return None


def host_ok(header: str | None) -> bool:
    """Block DNS rebinding: a public web name pointed at this machine is refused."""
    h = (header or "").strip().lower()
    h = h[1:].split("]")[0] if h.startswith("[") else h.rsplit(":", 1)[0] if ":" in h else h
    if not h:
        return False
    try:
        ipaddress.ip_address(h)
        return True
    except ValueError:
        extra = {x.strip().lower() for x in os.environ.get("STUDIO3D_HOSTS", "").split(",") if x.strip()}
        return "." not in h or h.endswith(".local") or h in extra


class App(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port: int = 8765, out: str = "output/easy", downloads: str | None = None,
                 host: str = "127.0.0.1", tls: tuple[str, str] | None = None):
        super().__init__((host, port), Handler)
        self.out, self.downloads, self.host = os.path.abspath(out), downloads, host
        self.uploads = os.path.join(self.out, "_uploads")
        self.lock = threading.Lock()     # one job at a time: slicing is heavy
        self.features = load_features()
        self.secure = bool(tls)
        os.makedirs(self.uploads, exist_ok=True)
        if tls:
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(*tls)
            # the handshake runs in the request's own thread, so a silent client can't block others
            self.socket = ctx.wrap_socket(self.socket, server_side=True, do_handshake_on_connect=False)

    def handle_error(self, request, client_address):
        if not isinstance(sys.exc_info()[1], (ConnectionError, ssl.SSLError, TimeoutError)):
            super().handle_error(request, client_address)

    def job_dir(self, job: str) -> str:
        if not re.fullmatch(r"[a-z0-9][a-z0-9_-]*", job or ""):
            raise ValueError("unknown job")
        d = os.path.join(self.out, job)
        if not os.path.isdir(d):
            raise FileNotFoundError("unknown job")
        return d

    def upload_path(self, name: str) -> str:
        """The only way a name sent by a browser becomes a path."""
        p = os.path.join(self.uploads, os.path.basename(name or "").lstrip("."))
        if not os.path.isfile(p):
            raise FileNotFoundError("upload that file again")
        return p


class Handler(BaseHTTPRequestHandler):
    server: App
    timeout = 120

    def log_message(self, *a):
        pass

    # ---- sending

    def _send(self, r: Response):
        self.send_response(r.status)
        size = {} if r.stream is not None else {"Content-Length": str(len(r.body))}
        for k, v in {"Content-Type": r.ctype, **size, "Cache-Control": "no-store",
                     "X-Content-Type-Options": "nosniff", "Referrer-Policy": "same-origin",
                     "Content-Security-Policy": CSP, **r.headers}.items():
            self.send_header(k, v)
        self.end_headers()
        if r.stream is not None:
            self.close_connection = True
            try:
                for part in r.stream if self.command != "HEAD" else ():
                    self.wfile.write(part)
                    self.wfile.flush()
            except (OSError, RuntimeError):
                pass                                     # the browser left, or the source ended
            finally:
                getattr(r.stream, "close", lambda: None)()
        elif self.command != "HEAD":
            self.wfile.write(r.body)

    def _json(self, obj, status: int = 200, headers: dict | None = None):
        self._send(Response(json.dumps(obj).encode(), "application/json", status, headers or {}))

    # ---- checks

    def _session(self) -> dict | None:
        try:
            c = SimpleCookie(self.headers.get("Cookie") or "").get(auth.COOKIE)
        except CookieError:
            return None
        return auth.person(c.value if c else None)

    def _same_site(self) -> bool:
        origin = self.headers.get("Origin")
        return origin is None or urlparse(origin).netloc == self.headers.get("Host")

    def _body(self, limit: int = MAX_BODY) -> bytes | None:
        try:
            n = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            n = -1
        if not 0 <= n <= limit:
            self.close_connection = True
            self._json({"error": "that file is too big"}, 413)
            return None
        return self.rfile.read(n)

    # ---- routing

    def _handle(self):
        u = urlparse(self.path)
        path = unquote(u.path)
        if path == "/health":
            return self._json({"ok": True})
        if not host_ok(self.headers.get("Host")) or not self._same_site():
            return self._json({"error": "not allowed"}, 403)
        if path == "/mcp":
            return self._mcp()
        change = self.command not in ("GET", "HEAD")
        # Another website cannot add this header without permission, which the server never gives.
        if change and self.headers.get("X-App") != "1":
            return self._json({"error": "not allowed"}, 403)
        if path == "/api/session":
            return self._session_route(change)
        api = path.startswith(("/api/", "/files/"))
        if not api:
            return self._json({"error": "not found"}, 404) if change else self._static(path)
        if not self._session():
            return self._json({"error": "sign in first"}, 401)
        fn = next((h for f in self.server.features if (h := f.find("GET" if self.command == "HEAD" else self.command, path))), None)
        if not fn:
            return self._json({"error": "not found"}, 404)
        body = self._body() if change else b""
        if body is None:
            return
        self._run(lambda: fn(Request(self.command, path, dict(parse_qsl(u.query)), self.headers, body, self.server)))

    do_GET = do_HEAD = do_POST = do_PUT = do_DELETE = _handle

    def _run(self, fn):
        try:
            r = fn()
        except FRIENDLY as e:
            return self._json({"error": f"missing {e}" if isinstance(e, KeyError) else str(e)}, 400)
        except Exception as e:
            traceback.print_exc()
            return self._json({"error": f"Something went wrong ({type(e).__name__})."}, 500)
        self._send(r) if isinstance(r, Response) else self._json(r)

    def _session_route(self, change: bool):
        if not change:
            s = self._session()
            return self._json({"signed_in": bool(s), "new": auth.is_new(), "password": auth.has_password(), "name": BRAND["name"], "device": s and s["id"]})
        body = self._body(4096)
        if body is None:
            return
        cookie = f"{auth.COOKIE}={{}}; Path=/; HttpOnly; SameSite=Lax; Max-Age={{}}" + ("; Secure" if self.server.secure else "")
        if self.command == "DELETE":
            s = self._session()
            if s:
                auth.remove_device(s["id"])
            return self._json({"signed_in": False}, headers={"Set-Cookie": cookie.format("", 0)})
        try:
            d = json.loads(body or b"{}")
            device, word = str(d.get("device", "")), str(d.get("password", ""))
            token = (auth.set_up(word, device) if d.get("new") else auth.sign_in_password(word, device) if word
                     else auth.sign_in(str(d.get("code", "")), device))
        except auth.TooManyTries as e:
            return self._json({"error": str(e)}, 429)
        except (PermissionError, ValueError, AttributeError) as e:
            return self._json({"error": "bad request" if isinstance(e, (json.JSONDecodeError, AttributeError)) else str(e)}, 403)
        self._json({"signed_in": True}, headers={"Set-Cookie": cookie.format(token, auth.SESSION_DAYS * 86400)})

    def _mcp(self):
        if not auth.agent(self.headers.get("Authorization")):
            return self._json({"error": "a valid agent key is needed"}, 401, {"WWW-Authenticate": "Bearer"})
        if self.command != "POST":
            return self._json({"error": "use POST"}, 405, {"Allow": "POST"})
        body = self._body(8 * 1024 * 1024)
        if body is None:
            return
        status, reply = mcp_http.answer(body)
        self._send(Response(b"" if reply is None else json.dumps(reply).encode(), "application/json", status))

    def _static(self, path: str):
        base = os.path.realpath(web_dir())
        f = os.path.realpath(os.path.join(base, path.lstrip("/")))
        inside = f.startswith(base + os.sep) and os.path.isfile(f)
        if not inside:
            if os.path.splitext(path)[1]:
                return self._json({"error": "not found"}, 404)
            f = os.path.join(base, "index.html")          # a screen address, handled in the browser
            if not os.path.isfile(f):
                return self._send(Response(b"The screens are not built yet. Run: cd web && npm ci && npm run build",
                                           "text/plain; charset=utf-8", 503))
        with open(f, "rb") as fh:
            body = fh.read()
        cache = "public, max-age=31536000, immutable" if "/assets/" in f else "no-cache"
        extra = {"Content-Security-Policy": page_csp(body)} if f.endswith(".html") else {}
        self._send(Response(body, TYPES.get(os.path.splitext(f)[1]) or mimetypes.guess_type(f)[0] or "application/octet-stream",
                            headers={"Cache-Control": cache, **extra}))


def certificate() -> tuple[str, str] | None:
    """Your own files, or a self-made certificate when STUDIO3D_HTTPS=1 (browsers warn once)."""
    own = os.environ.get("STUDIO3D_TLS_CERT"), os.environ.get("STUDIO3D_TLS_KEY")
    if all(own):
        return own                                                                  # type: ignore[return-value]
    if os.environ.get("STUDIO3D_HTTPS") != "1":
        return None
    cert, key = (os.path.join(config_dir(), n) for n in ("app-cert.pem", "app-key.pem"))
    if not (os.path.exists(cert) and os.path.exists(key)):
        names = ["DNS:localhost", "IP:127.0.0.1"] + [f"DNS:{h.strip()}" for h in os.environ.get("STUDIO3D_HOSTS", "").split(",") if h.strip()]
        if ip := lan_ip():
            names.append(f"IP:{ip}")
        old = os.umask(0o077)
        try:
            subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "825", "-subj", "/CN=print-app",
                            "-addext", "subjectAltName=" + ",".join(names), "-keyout", key, "-out", cert],
                           check=True, capture_output=True)
        finally:
            os.umask(old)
    return cert, key


def serve(port: int = 8765, out: str = "output/easy", host: str = "127.0.0.1") -> None:
    app = App(port, out, host=host, tls=certificate())
    os.environ["STUDIO3D_APP_OUT"] = app.out             # the MCP tools use the same jobs and chats
    scheme = "https" if app.secure else "http"
    base = os.environ.get("STUDIO3D_URL") or f"{scheme}://127.0.0.1:{app.server_address[1]}"
    info = {"ok": True, "url": base + "/"}
    if auth.is_new():
        info["next"] = "open the address and choose a password"
    print(json.dumps(info), flush=True)
    for f in app.features:
        if f.start:
            f.start(app)
    try:
        app.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        printer.close_all()
