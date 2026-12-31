"""Starts the Rust front of the engine (rust/engine), which answers the web server and passes on what is still Python.

It is optional. If it was never built, or STUDIO3D_RUST=0, the web server talks to Python directly, as before."""
from __future__ import annotations

import json
import os
import socket
import subprocess
import sys
import threading
import time
import urllib.request

from .. import journal, rust

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))


def program() -> str | None:
    if os.environ.get("STUDIO3D_RUST") == "0":
        return None
    p = os.environ.get("STUDIO3D_ENGINE") or os.path.join(ROOT, "rust", "target", "release", "studio3d-engine")
    return p if os.access(p, os.X_OK) else None


class Front:
    """The running program. It is started again if it ever stops, at the same address."""

    def __init__(self, exe: str, python_port: int, secret: str, app=None):
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.url = f"http://127.0.0.1:{self.port}"
        self._exe, self._closed, self._lock = exe, threading.Event(), threading.Lock()
        self._env = {**os.environ, "ENGINE_PORT": str(self.port), "ENGINE_SECRET": secret, "PYTHON_ENGINE": f"127.0.0.1:{python_port}",
                     "ENGINE_PLACES": json.dumps({**rust.places(), **({"out": app.out, "downloads": app.downloads} if app else {})})}
        self._run = self._start()

    def _start(self) -> subprocess.Popen:
        # it stops by itself when its input closes, so it can't outlive us. Its own session keeps Ctrl-C from reaching it first
        return subprocess.Popen([self._exe], env=self._env, stdin=subprocess.PIPE, start_new_session=True)

    def ready(self, wait: float = 5) -> bool:
        end = time.monotonic() + wait
        while time.monotonic() < end and self._run.poll() is None:
            try:
                with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(self.url + "/health", timeout=2) as r:
                    return r.status == 200
            except OSError:
                time.sleep(0.05)
        return False

    def watch(self) -> None:
        threading.Thread(target=self._watch, daemon=True).start()

    def _watch(self) -> None:
        rest = 0.0
        while True:
            began = time.monotonic()
            code = self._run.wait()
            rest = min(5.0, rest + 0.5) if time.monotonic() - began < 30 else 0.0       # don't spin if it can't run
            if self._closed.wait(rest):
                return
            journal.note("engine.stopped", exit=code)
            print(f"the Rust engine stopped ({code}); starting it again", file=sys.stderr)
            with self._lock:
                if self._closed.is_set():
                    return
                self._run = self._start()

    def close(self) -> None:
        with self._lock:
            self._closed.set()
            self._run.kill()                   # it keeps nothing, so there is nothing to finish
            self._run.wait()


def start(python_port: int, secret: str, app=None) -> Front | None:
    """The running front, or None when the web server should talk to Python directly. Without `app`, calls about its files stay in Python."""
    exe = program()
    if not exe:
        return None
    try:
        f = Front(exe, python_port, secret, app)
    except OSError as e:
        journal.note("engine.fallback", why="did not start", error=e)
        print(f"the Rust engine did not start ({e}); using Python alone", file=sys.stderr)
        return None
    if f.ready():
        f.watch()
        return f
    f.close()
    journal.note("engine.fallback", why="did not answer")
    print("the Rust engine did not answer; using Python alone", file=sys.stderr)
    return None
