"""The local page for people: http://127.0.0.1:8765

Listens on loopback only. Every request must carry a local Host header (blocks DNS
rebinding) and every change needs the per-run token embedded in the page, so another
website open in the browser cannot drive the printer.
"""
from __future__ import annotations

import json
import mimetypes
import os
import re
import secrets
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import unquote, urlparse, parse_qs

from ..bambu.discover import discover
from . import pipeline, printer, settings, sources

PAGE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "page.html")
MAX_UPLOAD = 200 * 1024 * 1024
JOB_FILES = {"print.stl", "print.gcode.3mf", "bambu-settings.zip", "preview.png", "camera.jpg"}


class Studio(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port: int = 8765, out: str = "output/easy", downloads: str | None = None):
        super().__init__(("127.0.0.1", port), Handler)
        self.out, self.downloads = os.path.abspath(out), downloads
        self.token = secrets.token_urlsafe(24)
        self.lock = threading.Lock()     # one job at a time: slicing is heavy
        os.makedirs(self.out, exist_ok=True)

    def job_dir(self, job: str) -> str:
        if not re.fullmatch(r"[a-z0-9][a-z0-9_-]*", job or ""):
            raise ValueError("unknown job")
        d = os.path.join(self.out, job)
        if not os.path.isdir(d):
            raise FileNotFoundError("unknown job")
        return d


class Handler(BaseHTTPRequestHandler):
    server: Studio

    def log_message(self, *a):
        pass

    def _send(self, code: int, body: bytes, ctype: str, extra: dict | None = None):
        self.send_response(code)
        for k, v in {"Content-Type": ctype, "Content-Length": str(len(body)), "Cache-Control": "no-store",
                     "X-Content-Type-Options": "nosniff", "X-Frame-Options": "DENY",
                     "Content-Security-Policy": "default-src 'self'; style-src 'unsafe-inline'; "
                                                "script-src 'unsafe-inline'; img-src 'self' blob: data:",
                     **(extra or {})}.items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def _json(self, obj, code: int = 200):
        self._send(code, json.dumps(obj).encode(), "application/json")

    def _guard(self, change: bool) -> bool:
        port = self.server.server_address[1]
        ok = self.headers.get("Host") in (f"127.0.0.1:{port}", f"localhost:{port}")
        if change:
            ok = ok and secrets.compare_digest(self.headers.get("X-Studio-Token") or "", self.server.token)
        if not ok:
            self._json({"error": "not allowed"}, 403)
        return ok

    def _run(self, fn):
        try:
            self._json(fn())
        except (ValueError, FileNotFoundError, PermissionError, RuntimeError, TimeoutError, KeyError) as e:
            msg = f"missing {e}" if isinstance(e, KeyError) else str(e)
            self._json({"error": msg}, 400)
        except Exception as e:
            self._json({"error": f"Something went wrong ({type(e).__name__}: {e})"}, 500)

    def do_GET(self):
        if not self._guard(False):
            return
        u = urlparse(self.path)
        if u.path == "/":
            with open(PAGE, encoding="utf-8") as f:
                self._send(200, f.read().replace("__TOKEN__", self.server.token).encode(), "text/html; charset=utf-8")
        elif u.path == "/api/home":
            self._run(lambda: {
                "goals": {k: {"label": g["label"], "why": g["why"]} for k, g in settings.GOALS.items()},
                "materials": sorted(settings.MATERIALS), "models": [p["tag"] for p in settings.PRINTERS.values()],
                "printers": printer.list_printers(),
                "downloads": [{"name": d["name"]} for d in sources.recent_downloads(self.server.downloads)]})
        elif u.path == "/api/links":
            self._run(lambda: {"links": sources.search_links(parse_qs(u.query).get("q", [""])[0])})
        elif u.path == "/api/printer/live":
            self._live(parse_qs(u.query).get("name", [""])[0])
        elif u.path == "/api/printer/camera.mjpg":
            self._camera(parse_qs(u.query).get("name", [""])[0])
        elif u.path.startswith("/files/"):
            self._file(u.path)
        else:
            self._json({"error": "not found"}, 404)

    def _start_stream(self, ctype: str):
        self.close_connection = True
        self.send_response(200)
        for k, v in {"Content-Type": ctype, "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff",
                     "Cross-Origin-Resource-Policy": "same-origin"}.items():
            self.send_header(k, v)
        self.end_headers()

    def _live(self, name: str):
        """Server-sent events: the printer summary, each time it changes."""
        try:
            l = printer.link(name)
        except (ValueError, RuntimeError) as e:
            return self._json({"error": str(e)}, 400)
        self._start_stream("text/event-stream")
        seen = -1
        try:
            while True:
                seen = l.wait_change(seen)
                self.wfile.write(f"data: {json.dumps({'name': name, **l.summary()})}\n\n".encode())
                self.wfile.flush()
                if not l.online:
                    return           # the page reconnects, which reopens the link
        except OSError:
            pass                     # the page was closed

    def _camera(self, name: str):
        """Moving picture for an <img>. A1 only; the H3C gives single pictures."""
        try:
            if not printer._get(name)["model"].startswith("a1"):
                raise ValueError("this printer has no simple local video")
            frames = printer.link(name).frames()
            img = next(frames)
        except (ValueError, RuntimeError) as e:
            return self._json({"error": str(e)}, 400)
        self._start_stream("multipart/x-mixed-replace; boundary=frame")
        try:
            while True:
                self.wfile.write(b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: %d\r\n\r\n" % len(img)
                                 + img + b"\r\n")
                img = next(frames)
        except (OSError, RuntimeError, StopIteration):
            pass
        finally:
            frames.close()

    def _file(self, path: str):
        try:
            _, _, job, name = unquote(path).split("/")
            if name not in JOB_FILES:
                raise FileNotFoundError(name)
            with open(os.path.join(self.server.job_dir(job), name), "rb") as f:
                body = f.read()
        except (ValueError, FileNotFoundError):
            return self._json({"error": "not found"}, 404)
        extra = {} if name.endswith((".png", ".jpg")) else {"Content-Disposition": f'attachment; filename="{job}-{name}"'}
        self._send(200, body, mimetypes.guess_type(name)[0] or "application/octet-stream", extra)

    def do_POST(self):
        if not self._guard(True):
            return
        try:
            n = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            n = -1
        if not 0 <= n <= MAX_UPLOAD:
            self.close_connection = True
            return self._json({"error": "that file is too big"}, 413)
        body = self.rfile.read(n)
        path = urlparse(self.path).path
        if path == "/api/upload":
            return self._run(lambda: self._upload(body))
        routes = {"/api/prepare": self._prepare, "/api/open": self._open, "/api/printer/save": self._save,
                  "/api/printer/read": self._read, "/api/printer/stop": self._stop,
                  "/api/printer/control": lambda d: printer.control(d["name"], d["action"], d.get("value")),
                  "/api/printer/filament": lambda d: printer.set_filament(d["name"], int(d["unit"]), int(d["slot"]),
                                                                          d["material"], d["color"]),
                  "/api/printer/discover": lambda d: {"printers": discover()},
                  "/api/print/request": self._request, "/api/print/approve": self._approve}
        if path not in routes:
            return self._json({"error": "not found"}, 404)

        def go():
            d = json.loads(body or b"{}")
            if not isinstance(d, dict):
                raise ValueError("bad request")
            return routes[path](d)
        self._run(go)

    def _upload(self, body: bytes) -> dict:
        name = os.path.basename(unquote(self.headers.get("X-File-Name") or "")).lstrip(".")
        if not name.lower().endswith(pipeline.EXTS):
            raise ValueError(f"use one of {', '.join(pipeline.EXTS)}")
        up = os.path.join(self.server.out, "_uploads")
        os.makedirs(up, exist_ok=True)
        with open(os.path.join(up, name), "wb") as f:
            f.write(body)
        return {"upload": name}

    def _prepare(self, d: dict) -> dict:
        # the page names a file; only the uploads and downloads folders are ever read
        if d.get("upload"):
            path = os.path.join(self.server.out, "_uploads", os.path.basename(d["upload"]))
        else:
            hit = [x for x in sources.recent_downloads(self.server.downloads) if x["name"] == d.get("download")]
            if not hit:
                raise ValueError("pick a model first")
            path = hit[0]["path"]
        with self.server.lock:
            return pipeline.prepare(path, d["printer"], d["material"], d["goal"], pull=d.get("pull"),
                                    fins=bool(d.get("fins", True)), out=self.server.out, brand=d.get("brand"))

    def _open(self, d):
        return pipeline.open_in_studio(self.server.job_dir(d["job"]))

    def _save(self, d):
        return printer.save_printer(d["name"], d["model"], d["host"], d["serial"], d["access_code"],
                                    bool(d.get("allow_start")))

    def _read(self, d):
        if d["what"] == "camera":
            job = os.path.join(self.server.out, "camera")
            os.makedirs(job, exist_ok=True)
            printer.read(d["name"], "camera", os.path.join(job, "camera.jpg"))
            return {"image": "/files/camera/camera.jpg"}
        return printer.read(d["name"], d["what"])

    def _stop(self, d):
        return printer.stop(d["name"], d["action"])

    def _request(self, d):
        return printer.request_start(d["name"], self.server.job_dir(d["job"]), d.get("slot"))

    def _approve(self, d):
        job = self.server.job_dir(d["job"])
        printer.approve(job, d["ticket"])
        return printer.start(job)


def serve(port: int = 8765, out: str = "output/easy") -> None:
    s = Studio(port, out)
    print(json.dumps({"ok": True, "url": f"http://127.0.0.1:{s.server_address[1]}/"}), flush=True)
    try:
        s.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        printer.close_all()
