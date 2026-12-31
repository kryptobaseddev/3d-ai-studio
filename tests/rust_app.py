"""The app's Rust server (rust/app) for the tests: a program of its own, with the few names of Python's App that the tests use."""
import datetime
import json
import os
import secrets
import signal
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def program() -> str | None:
    """The newest one that was built."""
    made = [os.path.join(ROOT, "rust", "target", kind, "examples", "engine") for kind in ("release", "debug")]
    return max((p for p in made if os.access(p, os.X_OK)), key=os.path.getmtime, default=None)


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


_asked = {}                      # one program for each test's own settings


def ask(name, *given):
    """One question to the Rust version, by the name it has in Python."""
    home = (os.environ["STUDIO3D_CONFIG"], os.environ.get("STUDIO3D_VERSION_FILE"))
    if home not in _asked:
        for p in _asked.values():
            p.stdin.close(), p.wait(10), p.stdout.close()
        _asked.clear()
        env = {**os.environ, "STUDIO3D_HOME": ROOT, "STUDIO3D_RUST": "1", "ENGINE_ASK": "1", "ENGINE_OUT": os.path.join(home[0], "nothing-here")}
        _asked[home] = subprocess.Popen([program()], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    p = _asked[home]
    p.stdin.write(json.dumps({"ask": name, "given": given}) + "\n")
    p.stdin.flush()
    a = json.loads(p.stdout.readline())
    assert a["took"] < 6, "a question that anyone can ask must not take long"
    if "wrong" in a:
        raise (ValueError if a["kind"] == "value" else RuntimeError)(a["wrong"])
    return a["said"]


def moved(name, out, *given):
    """The same for the reports that wait, which count days: Python's clock counts, for the tests that move it."""
    from studio3d.app import prepared
    path, by = os.path.join(out, "_reports.json"), prepared.time.time() - datetime.datetime.now().timestamp()

    def shift(by):
        broken = path.replace(".json", ".broken.json")
        if os.path.exists(broken):
            os.utime(broken, (at := os.stat(broken).st_mtime + by, at))
        try:
            with open(path) as f:
                d = json.load(f)
            for r in d["waiting"]:
                r["at"] += by
            d["made"] = {k: [t + by for t in v] for k, v in d["made"].items()}
        except (OSError, ValueError, TypeError, KeyError):
            return
        with open(path, "w") as f:
            json.dump(d, f)
    if abs(by) < 1:
        return ask(name, out, *given)
    shift(-by)
    try:
        said = ask(name, out, *given)
    finally:
        shift(by)
    for r in said if isinstance(said, list) else [said] if said else []:
        r["at"] += by
    return said


def answer_for_python():
    """From now on these Python functions ask the Rust version."""
    from studio3d.app import prepared
    from studio3d.app.features import backups, report, updates
    for module, names in ((prepared, "clean"), (report, "look"), (updates, "newest is_newer _ours"), (backups, "still")):
        for n in names.split():
            setattr(module, n, lambda *a, _as=f"{module.__name__.rpartition('.')[2]}.{n}": ask(_as, *a))
    backups.due = lambda now, w, last: ask("backups.due", now.isoformat(), w, last)
    for n in ("waiting", "delete", "add"):
        setattr(prepared, n, lambda out, *a, _as=f"prepared.{n}": moved(_as, str(out), *a))
    report.details = lambda home, may: ask("report.details", home, sorted(may))
