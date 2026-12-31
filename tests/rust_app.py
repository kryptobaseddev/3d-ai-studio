"""The app's Rust server (rust/app) for the tests: a program of its own, with the few names of Python's App that the tests use."""
import os
import secrets
import signal
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def program() -> str | None:
    for kind in ("release", "debug"):
        p = os.environ.get("STUDIO3D_TEST_APP") or os.path.join(ROOT, "rust", "target", kind, "examples", "engine")
        if os.access(p, os.X_OK):
            return p
    return None


def command() -> list[str]:
    """`studio3d`, in the language that TEST_APP names."""
    if os.environ.get("TEST_APP") != "rust":
        return [sys.executable, "-m", "studio3d.cli"]
    return [os.path.join(os.path.dirname(os.path.dirname(program())), "studio3d")]


class App:
    def __init__(self, port=0, out="output/easy", downloads=None, secret=None, **more):
        from studio3d.app.server import Workspace
        self.python = Workspace(str(out), downloads)      # for tests that look at the same folders with Python
        self.secret, self.out, self.port = secret or secrets.token_urlsafe(32), str(out), port
        self.given = {"ENGINE_OUT": self.out, "ENGINE_SECRET": self.secret, **({"ENGINE_DOWNLOADS": str(downloads)} if downloads else {}), **more}
        self.begin()

    def __getattr__(self, name):
        return getattr(self.__dict__["python"], name)

    def begin(self):
        env = {**os.environ, "STUDIO3D_HOME": ROOT, "STUDIO3D_RUST": "1", "ENGINE_PORT": str(self.port), **self.given}
        self.run = subprocess.Popen([program()], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.port = int(self.run.stdout.readline())
        self.server_address = ("127.0.0.1", self.port)

    def again(self):
        """Start once more, so that it sees what a test changed in the environment."""
        self.shutdown()
        self.begin()

    def serve_forever(self):
        self.run.wait()

    def shutdown(self):
        self.run.stdin.close()
        try:
            self.run.wait(10)
        except subprocess.TimeoutExpired:
            self.run.send_signal(signal.SIGKILL)
            raise
        self.run.stdout.close()

    def server_close(self):
        pass
