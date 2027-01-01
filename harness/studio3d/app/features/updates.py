"""Is there a newer version, and the Update button. docs/UPDATES.md has the whole picture.

Looking is a few small questions to the image's registry, with no account. Updating is done by a helper beside the app
(rust/updater), because whoever controls Docker controls the machine. All this module can do is tell it "fetch" and "install".
Going back to a backup (backups.py) waits and stops the app in the same way, so it goes through here too."""
from __future__ import annotations

import json
import os
import re
import socket
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime

from ... import journal, notices
from ...easy import printer
from ...maker import engines, meshy
from .. import work
from ..changelog import numbered, releases
from ..server import ROOT
from ..web import Feature, Request, Tool

EVERY = 6 * 3600
MOST_WAIT = 24 * 3600                       # for what must not be cut off, before giving up on an update
SILENT = 90                                 # seconds without an answer before the helper counts as gone
KINDS = ", ".join(("application/vnd.oci.image.index.v1+json", "application/vnd.docker.distribution.manifest.list.v2+json",
                   "application/vnd.oci.image.manifest.v1+json", "application/vnd.docker.distribution.manifest.v2+json"))
LABEL = "org.opencontainers.image."
NOTES = "bambuly.notes"                     # which version brought which entry of the changelog. bin/version.mjs writes it
VERSION = r"\d{4}\.\d{1,2}\.\d{1,6}"


def here() -> dict:
    """Which version runs. Empty when it wasn't built as an image."""
    try:
        with open(os.environ.get("STUDIO3D_VERSION_FILE") or os.path.join(ROOT, "version.json"), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def image() -> str:
    with open(os.path.join(os.path.dirname(os.path.dirname(__file__)), "brand.json"), encoding="utf-8") as f:
        usual = json.load(f)["image"] + ":latest"
    return os.environ.get("STUDIO3D_IMAGE") or usual


# ---- asking the registry

def newest(name: str) -> dict:
    """The commit, time and source of what a tag points at now. Nothing is downloaded but its description."""
    host, _, rest = name.partition("/")
    repo, _, tag = rest.partition("@")[0].rpartition(":")
    base, token = f"{'http' if host.split(':')[0] in ('localhost', '127.0.0.1') else 'https'}://{host}/v2/{repo}", ""

    def get(url: str, auth: bool = True) -> dict:
        r = urllib.request.Request(url, headers={"Accept": KINDS, "User-Agent": "update-check"})
        if auth and token:
            r.add_unredirected_header("Authorization", f"Bearer {token}")     # the registry sends us on to a store that must not get it
        with urllib.request.urlopen(r, timeout=20) as x:
            return json.loads(x.read(4 << 20))

    try:
        m = get(f"{base}/manifests/{tag}")
    except urllib.error.HTTPError as e:
        ask = dict(re.findall(r'(\w+)="([^"]*)"', e.headers.get("WWW-Authenticate") or ""))
        if e.code != 401 or not ask.get("realm", "").startswith("https://"):
            raise
        token = get(ask.pop("realm") + "?" + urllib.parse.urlencode({"service": ask.get("service", host), "scope": f"repository:{repo}:pull"}), auth=False)["token"]
        m = get(f"{base}/manifests/{tag}")
    if "manifests" in m:                                                       # one for each kind of processor
        arch = {"x86_64": "amd64", "aarch64": "arm64"}.get(os.uname().machine, "amd64")
        real = [x for x in m["manifests"] if x.get("platform", {}).get("os") == "linux"]
        m = get(f"{base}/manifests/{next((x for x in real if x['platform'].get('architecture') == arch), real[0])['digest']}")
    labels = get(f"{base}/blobs/{m['config']['digest']}")["config"].get("Labels") or {}
    found = {k: labels.get(LABEL + v) for k, v in (("revision", "revision"), ("at", "created"), ("source", "source"))}
    if re.fullmatch(VERSION, str(labels.get(LABEL + "version") or "")):              # images from before the numbers say "latest" there
        found |= {"version": labels[LABEL + "version"], "notes": {
            m[1]: {"version": m[2], "at": m[3]} for x in str(labels.get(NOTES) or "").split() if (m := re.fullmatch(rf"([\d:TZ-]+)=({VERSION})/([\d:TZ-]+)", x))}}
    return found


def _time(s: str | None) -> datetime | None:
    try:
        return datetime.fromisoformat(s or "")
    except ValueError:
        return None


def _brief(v: dict) -> dict:
    return {"revision": v["revision"], "at": v.get("at"), "version": v.get("version")}


def is_newer(new: dict, old: dict) -> bool:
    if not new.get("revision") or not old.get("revision") or new["revision"] == old["revision"]:
        return False
    a, b = _time(new.get("at")), _time(old.get("at"))
    return not (a and b) or a > b


# ---- what changed

RAW = "https://raw.githubusercontent.com"
MOST_NOTES = 256 << 10


def _ours() -> list[dict]:
    try:
        with open(os.path.join(ROOT, "CHANGELOG.md"), encoding="utf-8") as f:
            return numbered(releases(f.read()), here().get("notes") or {})
    except (OSError, ValueError):
        return []


def _theirs(new: dict) -> list[dict]:
    """The list as it is in exactly the version that is on offer."""
    repo = re.fullmatch(r"https://github\.com/([\w.-]+/[\w.-]+?)(?:\.git)?/?", new.get("source") or "")
    if not repo or not re.fullmatch(r"[0-9a-f]{40}", new["revision"]):
        raise ValueError("no address for its changes")
    r = urllib.request.Request(f"{RAW}/{repo[1]}/{new['revision']}/CHANGELOG.md", headers={"User-Agent": "update-check"})
    with urllib.request.urlopen(r, timeout=8) as x:
        return numbered(releases(x.read(MOST_NOTES).decode("utf-8", "replace")), new.get("notes") or {})


# ---- the helper

def helper(word: str = "status") -> dict | None:
    """One word to the helper, and how it is doing. None when there is no helper."""
    try:
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(5)
            s.connect(os.environ.get("STUDIO3D_UPDATES") or "/run/updates/updates.sock")
            s.sendall(word.encode() + b"\n")
            return json.loads(s.makefile().readline())
    except (OSError, ValueError):
        return None


def _ask(word: str = "status") -> dict | None:
    """The same, for as long as it takes to get an answer. Writing a new version to the disk can keep the whole computer busy, and the helper still
    does what it was told, so after silence it is only asked how it is doing. None when it stays silent."""
    end, said = time.monotonic() + SILENT, helper(word)
    while not said and time.monotonic() < end:
        time.sleep(0.5)
        said = helper()
    return said


def _hold(on: bool) -> None:
    printer.hold(on)
    meshy.hold(on)


def waiting_for(main) -> str | None:
    """What must end before the app may stop, in words that follow "Waiting for". Not what carries on afterwards: docs/APP.md, "Restarts, crashes and
    being away". What is left holds the app's lock (a design tool, a plate, an account being removed) or is an outside agent's work, and nothing repeats those."""
    if why := printer.unfinished():
        return why
    if meshy.unfinished():
        return "Meshy to take an order"
    if (main.lock.locked() and not work.cut_off_safely()) or main.agents.unfinished():
        return "a model that is being made"
    if engines.status()["state"] == "working":
        return "Blender's download"
    return None


class Updates:
    def __init__(self):
        self.lock = threading.Lock()
        self.looking = threading.Lock()
        self.new: dict = {}
        self.checked: float | None = None
        self.problem: str | None = None
        self.state, self.why, self.stop = "idle", None, threading.Event()
        self.back: str | None = None          # the backup it goes back to; None for an update
        self.notes: tuple[str, list[dict]] = ("", [])           # the newer version's changes, by its commit

    def look(self) -> None:
        with self.looking:
            try:
                was = self.new.get("revision")
                self.new, self.problem = newest(image()), None
                if self.new.get("revision") != was and is_newer(self.new, here()):
                    journal.note("updates.found", version=self.new.get("version"))
                    notices.app("update", here()["revision"])                 # once for each version that runs, not for each that comes out
            except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError) as e:
                journal.note("updates.unread", error=e)
                print(f"looking for a newer version failed: {e}", file=sys.stderr)
                self.problem = "Couldn't ask for the newest version. Try again later."
            self.checked = time.time()

    def changes(self) -> dict:
        """Every version and what it brought. Asked for only by someone at the page, so it never holds up looking or updating."""
        new, ours = self.new if is_newer(self.new, here()) else None, _ours()
        if new and self.notes[0] != new["revision"]:
            try:
                self.notes = new["revision"], _theirs(new)
            except (OSError, ValueError) as e:
                journal.note("updates.notes", error=e)
                print(f"reading what the newer version changes failed: {e}", file=sys.stderr)
        read = bool(new) and self.notes[0] == new["revision"]
        known = {r["at"] for r in ours}
        return {"here": _brief(here()) if here().get("revision") else None, "new": _brief(new) if new else None, "update": ("read" if read else "unread") if new else None,
                "coming": [r for r in self.notes[1] if r["at"] not in known] if read else [], "releases": ours}

    def every(self) -> None:
        time.sleep(20)                       # the app's own start comes first
        while True:
            self.look()
            time.sleep(EVERY)

    def show(self) -> dict:
        mine, h = here(), helper()
        new = self.new if is_newer(self.new, mine) else None
        last = (h or {}).get("last")
        if last and last["ok"]:
            last = None
        src = (new or {}).get("source") or ""
        return {"here": _brief(mine) if mine.get("revision") else None, "new": _brief(new) if new else None,
                "changes": f"{src}/compare/{mine['revision'][:12]}...{new['revision'][:12]}" if new and src.startswith("https://github.com/") else None,
                "checked": self.checked, "problem": self.problem, "button": h is not None or self.state != "idle", "state": "idle" if self.back else self.state, "percent": (h or {}).get("percent") or 0,
                "why": None if self.back else self.why, "failed": last["to"] if last else None}

    def begin(self, main, back: str | None = None) -> None:
        with self.lock:
            if self.state != "idle":
                return
            self.back = back
            if not helper():
                raise RuntimeError("the update helper isn't running; see docs/UPDATES.md")
            self.state, self.why = "waiting" if back else "downloading", None
            self.stop.clear()
        threading.Thread(target=self._go, args=(main,), daemon=True).start()

    def cancel(self) -> None:
        self.stop.set()

    def _go(self, main) -> None:
        try:
            self.why = self._run(main)
            if self.why:
                journal.note("updates.failed", step=self.state)
                print(f"the update stopped while {self.state}: {self.why}", file=sys.stderr)
        except Exception as e:  # noqa: BLE001  (whatever happens, prints must be possible again)
            journal.note("updates.failed", step=self.state, error=e)
            print(f"the update stopped: {type(e).__name__}: {e}", file=sys.stderr)
            self.why = "Something went wrong. Nothing was changed."
        finally:
            _hold(False)
            self.state = "idle"

    def _run(self, main) -> str | None:
        """Returns why it didn't happen. When it does happen, this program is gone before the end."""
        if self.back and self.stop.wait(2):              # the page gets its answer before we are stopped
            return None
        s = _ask("status" if self.back else "fetch")
        while s and s["state"] in ("fetching", "copying"):               # a backup being made comes first
            if self.stop.wait(1):
                return None
            s = _ask("fetch" if s["state"] == "copying" and not self.back else "status")
        if not s or not self.back and s["state"] != "ready":
            return _sentence((s or {}).get("why") or "the update helper stopped")
        self.state, end = "waiting", time.monotonic() + MOST_WAIT
        while True:
            if not (why := waiting_for(main)):
                _hold(True)                        # from here nothing new starts, so look once more
                if not (why := waiting_for(main)):
                    mine = main.lock.acquire(blocking=False)
                    if mine or work.cut_off_safely():
                        try:
                            return self._install()
                        finally:
                            if mine:
                                main.lock.release()
                _hold(False)
            self.why = why
            if self.stop.wait(2):
                return None
            if time.monotonic() > end:
                return "Something was busy for a whole day. Try again later."

    def _install(self) -> str | None:
        with self.lock:
            if self.stop.is_set():
                return None
            self.state, self.why = "installing", None
        end = time.monotonic() + (1800 if self.back else 600)                    # it reads the whole backup before it stops us
        s = _ask(f"restore {self.back}" if self.back else "install")
        while s and s["state"] in ("installing", "restoring") and time.monotonic() < end:       # it stops us long before
            time.sleep(0.5)
            s = _ask()
        return _sentence((s or {}).get("why") or "the update helper did not finish")


def _sentence(s: str) -> str:
    return s[:1].upper() + s[1:].rstrip(".") + "."


_it = Updates()


def _show(req: Request) -> dict:
    return _it.show()


def _changes(req: Request) -> dict:
    return _it.changes()


def _check(req: Request) -> dict:
    _it.look()
    return _it.show()


def _install(req: Request) -> dict:
    req.app.need("admin")
    _it.begin(req.app.main)
    return _it.show()


def _cancel(req: Request) -> dict:
    _it.cancel()
    return _it.show()


def _start(app) -> None:
    last = (helper() or {}).get("last") or {}
    if last.get("ok") is False and time.time() - last["at"] < 900:          # it just put us back
        journal.note("updates.undone")
    if here().get("revision"):
        threading.Thread(target=_it.every, daemon=True).start()


def _t_status(call) -> dict:
    s = _it.show()
    return {k: s[k] for k in ("here", "new", "changes", "checked", "problem", "state")} | {"brings": _it.changes()["coming"], "to_update": f"An admin presses Update at {call.page('/settings/system')}. There is no tool for it."}


# Installing has no private route and no tool: only an admin at the page may replace the app.
FEATURE = Feature("updates", {
    "GET /api/updates": _show,
    "GET /api/updates/changes": _changes,
    "POST /api/updates/check": _check,
    "POST /api/updates/install": _install,
    "POST /api/updates/cancel": _cancel,
}, start=_start, tools=[
    Tool("app_version", "Which version of this app runs, if there is a newer one, and what that brings. Installing it is a button only an admin can press.", _t_status, kind="read", needs="admin"),
])
