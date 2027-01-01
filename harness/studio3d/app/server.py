"""The engine: shapes, slicing, printers and spools, behind the web server.

It listens on this computer only and answers only calls that carry a secret made at each start. The web
server (web/, TanStack Start) is the one door: it signs people in and passes their id on.
"""
from __future__ import annotations

import importlib
import json
import os
import pkgutil
import re
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qsl, unquote, urlparse

from .. import journal, rust
from ..easy import printer
from ..profiles import config_dir
from . import agents, auth, front, people
from .web import Feature, Request, Response

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
MAX_BODY = 200 * 1024 * 1024
FRIENDLY = (ValueError, FileNotFoundError, PermissionError, RuntimeError, TimeoutError, KeyError)


def load_features() -> list[Feature]:
    """Every module in features/ that defines FEATURE. One that fails to load never takes the app down."""
    from . import features
    out = []
    for m in sorted(pkgutil.iter_modules(features.__path__), key=lambda m: m.name):
        try:
            f = getattr(importlib.import_module(f"{features.__name__}.{m.name}"), "FEATURE", None)
            if f:
                out.append(f)
        except Exception as e:
            journal.note("server.feature", feature=m.name, error=e)
            print(f"feature {m.name} did not load", file=sys.stderr)
            traceback.print_exc()
    return out


def in_container() -> bool:
    return os.path.exists("/.dockerenv")


def lan_ip() -> str | None:
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))      # picks a route; sends nothing
            return s.getsockname()[0]
    except OSError:
        return None


class Desk:
    """One person's folder, and what they may do. This is what a handler gets as `app`."""

    out: str
    uploads: str
    home: str
    user: str = ""                       # the account's id. It says who, and gives no rights
    name: str = ""                       # what they are called, to show who made something
    may: frozenset[str]
    main: Workspace

    def _open(self, out: str, home: str, may: frozenset[str]) -> None:
        self.out, self.home, self.may = out, home, may
        self.uploads = os.path.join(out, "_uploads")
        os.makedirs(self.uploads, exist_ok=True)

    def need(self, right: str) -> None:
        people.need(self.may, right)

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


class Workspace(Desk):
    """The features and the folder they work in, with or without a server around them. It is also the first account's desk."""

    def __init__(self, out: str = "output/easy", downloads: str | None = None):
        self.downloads = downloads
        self.lock = rust.Turn(rust.WORK)     # one job at a time: slicing is heavy
        self._open(os.path.abspath(out), people.MAIN, frozenset(people.RIGHTS))
        self.features = load_features()
        self.agents = agents.Agents(self)
        self.main, self._desks = self, {people.MAIN: self}

    def desk(self, home: str, may: frozenset[str], user: str = "", name: str = "") -> Desk:
        """The desk for a call. Rights are the newest known, also for work this person started earlier."""
        if home == people.NOBODY:
            return Nobody()
        d = self._desks.get(home)
        if not d:
            d = Visitor(self, people.folder(self.out, home), home)
            d = self._desks.setdefault(home, d)
        d.may, d.user, d.name = may, user or d.user, name or d.name
        return d

    def forget(self, home: str) -> None:
        people.forget(self.out, home)
        self._desks.pop(home, None)


class Nobody(Desk):
    home, may = people.NOBODY, frozenset()


class Visitor(Desk):
    """Anyone but the first account: a folder of their own, the rest shared."""

    def __init__(self, main: Workspace, out: str, home: str):
        self.main, self.lock, self.features, self.agents = main, main.lock, main.features, main.agents
        self._open(out, home, frozenset())
        self.downloads = os.path.join(out, "_downloads")       # never made: the computer's own Downloads belong to its owner


class App(Workspace, ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 128         # the usual 5 turns callers away when a page asks for many things at once

    def __init__(self, port: int = 0, out: str = "output/easy", downloads: str | None = None, secret: str | None = None):
        ThreadingHTTPServer.__init__(self, ("127.0.0.1", port), Handler)
        self.secret = secret or secrets.token_urlsafe(32)
        Workspace.__init__(self, out, downloads)

    def handle_error(self, request, client_address):
        if not isinstance(sys.exc_info()[1], (ConnectionError, TimeoutError)):
            super().handle_error(request, client_address)


class Handler(BaseHTTPRequestHandler):
    server: App
    timeout = 120

    def log_message(self, *a):
        pass

    # ---- sending

    def _send(self, r: Response):
        self.send_response(r.status)
        size = {} if r.stream is not None else {"Content-Length": str(len(r.body))}
        for k, v in {"Content-Type": r.ctype, **size, "Cache-Control": "no-store", **r.headers}.items():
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
        if not secrets.compare_digest(self.headers.get("X-Engine-Secret") or "", self.server.secret):
            return self._json({"error": "not allowed"}, 403)
        if path.startswith("/mcp/files/"):
            return self._agent_file(path.removeprefix("/mcp/files/"))
        try:
            say = lambda k: self.headers.get(k) or ""  # noqa: E731
            desk = self.server.desk(say("X-Home"), people.rights(say("X-May")), say("X-User"), unquote(say("X-Name")))
        except PermissionError as e:
            return self._json({"error": str(e)}, 403)
        people.enter(desk)
        if path == "/mcp":
            return self._mcp(desk, "tools=all" in u.query)
        person, private = self.headers.get("X-Person") or "", self.headers.get("X-Private") == "1"
        if not person and not private:
            return self._json({"error": "sign in first"}, 401)
        method = "GET" if self.command == "HEAD" else self.command
        fn, at = next(((h, f.id) for f in self.server.features if (h := f.find(method, path, private))), (None, ""))
        if not fn:
            return self._json({"error": "not found"}, 404)
        body = self._body() if self.command not in ("GET", "HEAD") else b""
        if body is None:
            return
        self._run(lambda: fn(Request(self.command, path, dict(parse_qsl(u.query)), self.headers, body, "" if private else person, desk)), at)

    do_GET = do_HEAD = do_POST = do_PUT = do_DELETE = _handle

    def _run(self, fn, feature: str = ""):
        try:
            r = fn()
        except FRIENDLY as e:
            return self._json({"error": f"missing {e}" if isinstance(e, KeyError) else str(e)}, 400)
        except Exception as e:
            traceback.print_exc()
            journal.note("server.request", feature=feature, error=e)
            return self._json({"error": f"Something went wrong ({type(e).__name__})."}, 500)
        self._send(r) if isinstance(r, Response) else self._json(r)

    def _mcp(self, desk: Desk, every: bool):
        aid = self.headers.get("X-Agent")         # one that signed in at the web server, which checked it
        who = auth.of(desk.home, aid=aid) if aid else auth.agent(self.headers.get("Authorization"))
        if not who or who["home"] != desk.home:
            return self._json({"error": "a valid agent key is needed"}, 401, {"WWW-Authenticate": "Bearer"})
        if self.command != "POST":
            return self._json({"error": "use POST"}, 405, {"Allow": "POST"})
        body = self._body(agents.MAX_MESSAGE)
        if body is None:
            return
        status, reply = self.server.agents.http(desk, body, self.headers, who, every)
        self._send(Response(b"" if reply is None else json.dumps(reply).encode(), "application/json", status))

    def _agent_file(self, ticket: str):
        """A file an agent sends or fetches with an address one of its tools gave it. The address is the permission."""
        if self.command in ("GET", "HEAD"):
            return self._run(lambda: self.server.agents.files.fetch(ticket))
        if self.command not in ("PUT", "POST"):
            return self._json({"error": "use GET or PUT"}, 405, {"Allow": "GET, PUT"})
        if not self.server.agents.files.check(ticket):
            self.close_connection = True
            return self._json({"error": "this address has expired; ask the tool for a new one"}, 404)
        body = self._body()
        if body is not None:
            self._run(lambda: self.server.agents.files.receive(ticket, body))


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


def web_entry() -> str:
    return os.path.join(ROOT, "web", "serve.mjs")


class Web:
    """The web server beside us. If it stops or no longer answers it is started again, while prints, models and printer connections
    in here carry on. If it can't stay up, we give up, and whatever started us (Docker) starts everything afresh."""

    EVERY, MISSES, WAIT = 15, 4, 10        # a look every so many seconds, how many may fail in a row, and how long one may take
    GRACE = 5                              # seconds it gets to stop

    def __init__(self, cmd: list[str], env: dict, health: str):
        self._cmd, self._env, self._health = cmd, env, health
        self._closed, self._lock = threading.Event(), threading.Lock()
        self._run: subprocess.Popen | None = None

    def run(self) -> int:
        falls: list[float] = []
        while True:
            with self._lock:
                if self._closed.is_set():
                    return 0
                # it stops by itself when its input closes, so it can't outlive us and keep the port
                self._run = run = subprocess.Popen(self._cmd, env=self._env, stdin=subprocess.PIPE)
            threading.Thread(target=self._watch, args=(run,), daemon=True).start()
            code = self._ended(run)
            if self._closed.is_set():
                return 0
            journal.note("server.web_stopped", exit=code)
            falls = [t for t in falls if time.monotonic() - t < 120] + [time.monotonic()]
            if len(falls) >= 5 or (len(falls) == 1 and not self._answered):
                return code or 1
            print(f"the web server stopped ({code}); starting it again", file=sys.stderr)
            if self._closed.wait(min(5, len(falls) - 1)):
                return 0

    def _ended(self, run: subprocess.Popen) -> int:
        """Wait until it ends. Never in one endless wait: a stop signal may reach another thread, and Python only acts on it when this one wakes up."""
        done, left = threading.Event(), self.GRACE
        threading.Thread(target=lambda: (run.wait(), done.set()), daemon=True).start()
        while not done.wait(1):
            if self._closed.is_set():
                left -= 1
                if left <= 0:
                    run.kill()                     # it keeps nothing, and Docker would kill all of us
        return run.returncode

    _answered = False

    def _watch(self, run: subprocess.Popen) -> None:
        import ssl
        import urllib.request
        ctx = ssl._create_unverified_context() if self._health.startswith("https") else None      # our own certificate, on this machine
        web = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=ctx))
        misses, up = 0, False
        while run.poll() is None and not self._closed.wait(self.EVERY if up else 0.25):
            try:
                web.open(self._health, timeout=self.WAIT).close()
                misses, up, self._answered = 0, True, True
            except OSError:
                misses += up                           # a slow first start is not a failure
            if misses >= self.MISSES and run.poll() is None:
                print("the web server no longer answers", file=sys.stderr)
                journal.note("server.web_silent")
                run.kill()
                return

    def close(self) -> None:
        self._closed.set()
        run = self._run
        if run and run.poll() is None:
            run.terminate()


def serve(port: int = 8765, out: str = "output/easy", host: str = "127.0.0.1") -> int:
    """Run the engine here and the web server beside it, until either stops."""
    node = shutil.which("node")
    if not node:
        raise RuntimeError("Node.js 22.18 or newer is needed. Get it from https://nodejs.org")
    if not os.path.exists(os.path.join(ROOT, "web", "dist", "server", "server.js")):
        raise RuntimeError("the screens are not built yet. Run: cd web && npm ci && npm run build")
    app = App(0, out)
    journal.begin()
    tls = certificate()
    os.environ.update(APP_PORT=str(port), APP_HOST=host)
    threading.Thread(target=app.serve_forever, daemon=True).start()
    rust = front.start(app.server_address[1], app.secret, app)
    env = {**os.environ, "NODE_ENV": "production", "ENGINE_URL": rust.url if rust else f"http://127.0.0.1:{app.server_address[1]}",
           "ENGINE_SECRET": app.secret, "APP_CONFIG": config_dir(), **({"APP_TLS_CERT": tls[0], "APP_TLS_KEY": tls[1]} if tls else {})}
    for f in app.features:
        if f.start:
            f.start(app)
    web = Web([node, "--disable-warning=ExperimentalWarning", web_entry()], {**env, "APP_PARENT": "1"}, f"http{'s' if tls else ''}://127.0.0.1:{port}/health")
    signal.signal(signal.SIGTERM, lambda *_: web.close())
    code = 1
    try:
        code = web.run()
    except KeyboardInterrupt:
        web.close()
        code = 0
    finally:
        if rust:
            rust.close()
        printer.close_all()
        app.shutdown()
        if not code:
            journal.note("server.stopped")
        journal.close()
        last = threading.Timer(3, os._exit, [code])        # all is kept by now: a thread that is still waiting for something must not hold up an update
        last.daemon = True
        last.start()
    return code
