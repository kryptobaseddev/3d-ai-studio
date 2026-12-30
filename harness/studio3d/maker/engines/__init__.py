"""Two modelling programs that work with no window, set up by the app itself.

Sculta   small and instant: smooth blends, bends, remeshing. 3 MB, fetched the first time it is needed.
Blender  the full program as a Python package, in a Python of its own. Fetched when the person presses Set up.

Both run as separate programs, one short job at a time: the script goes in, an STL comes out. A script can't reach
files, the network or the person's own Blender documents. Versions are pinned and checked against known hashes.
"""
from __future__ import annotations

import ast
import base64
import hashlib
import io
import json
import os
import platform
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import threading
import urllib.request

from ...profiles import config_dir
from ... import sandbox

HERE = os.path.dirname(os.path.abspath(__file__))
SCULTA = "0.6.0"
SCULTA_URL = f"https://registry.npmjs.org/sculta-3d/-/sculta-3d-{SCULTA}.tgz"
SCULTA_SHA = "PJIgDyjYaMhuuAn9WW5cUXvZ83RAOTLLk0c9W88zGkMyB+ipQj9sEEqhN/FPD2b3C9EBwFRl1BRCloy11ES+yw=="
NAMES = {"sculta": "Sculta", "blender": "Blender"}
ROOM = 3_000_000_000                     # Blender while it unpacks
_busy = {"sculta": threading.Lock(), "blender": threading.Lock()}      # Blender takes a core and 300 MB or more
_setup = {"state": "idle", "text": ""}
_guard = threading.RLock()


def home(*more: str) -> str:
    return os.path.join(os.environ.get("STUDIO3D_ENGINES") or os.path.join(config_dir(), "engines"), *more)


# ---------------------------------------------------------------- what is here

def blender_kind() -> tuple[str, str, str] | None:
    """(Blender, Python, list of packages) for this computer, or None where Blender isn't published."""
    system, arm = platform.system(), platform.machine().lower() in ("arm64", "aarch64")
    if system == "Darwin" and (not arm or int((platform.mac_ver()[0] or "13").split(".")[0]) < 13):
        return "4.5.18", "3.11", "blender-4.5.txt"           # the last line for Intel Macs and older macOS
    if system == "Linux" and arm:
        return None
    return ("5.3.1", "3.13", "blender-5.3.txt") if system in ("Darwin", "Linux", "Windows") else None


def _python() -> str:
    kind = blender_kind()
    d = home(f"blender-{kind[0]}" if kind else "blender")
    return os.path.join(d, "Scripts", "python.exe") if os.name == "nt" else os.path.join(d, "bin", "python")


def ready(engine: str) -> bool:
    if engine == "blender":
        return os.path.isfile(os.path.join(home(), "blender.ok")) and os.path.exists(_python())
    return os.path.isfile(home(f"sculta-{SCULTA}", "lib", "index.mjs"))


def status() -> dict:
    kind = blender_kind()
    with _guard:
        s = dict(_setup)
    if s["state"] == "working" and s["text"].startswith("Downloading"):
        s["text"] += f", {_size(home('.new')) // 1_000_000} MB so far"
    return {"ready": ready("blender"), "possible": bool(kind), "version": kind[0] if kind else None, "state": s["state"], "text": s["text"]}


def _size(d: str) -> int:
    n = 0
    for base, _, names in os.walk(d):
        for x in names:
            try:
                st = os.lstat(os.path.join(base, x))
                n += st.st_size / max(1, st.st_nlink)
            except OSError:
                pass
    return int(n)


# ---------------------------------------------------------------- fetching them

def uv() -> str | None:
    """The installer, which comes with the app's own Python packages."""
    try:
        from uv import find_uv_bin
        return find_uv_bin()
    except (ImportError, FileNotFoundError):
        return shutil.which("uv") or next((p for p in (os.path.expanduser("~/.local/bin/uv"), "/opt/homebrew/bin/uv") if os.path.exists(p)), None)


def _clean_env(**more) -> dict:
    keep = ("PATH", "HOME", "LANG", "SYSTEMROOT", "TEMP", "TMP", "TMPDIR", "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR",
            "USERPROFILE", "LOCALAPPDATA", "APPDATA")
    return {**{k: v for k, v in os.environ.items() if k.upper() in keep}, **more}


def set_up_blender(wait: bool = False) -> dict:
    """Start fetching Blender, unless it is here or on its way. Only after a person said yes."""
    with _guard:
        if _setup["state"] == "working" or ready("blender"):
            going = _setup.get("thread")
        else:
            going = _setup["thread"] = threading.Thread(target=_fetch_blender, daemon=True)
            _setup.update(state="working", text="Checking this computer")
            going.start()
    if wait and going:
        going.join()
    return status()


def _say(text: str, state: str = "working") -> None:
    with _guard:
        _setup.update(state=state, text=text)


def _fetch_blender() -> None:
    new = home(".new")
    try:
        kind, tool = blender_kind(), uv()
        if not kind:
            raise RuntimeError("There is no Blender for this kind of computer. Sculta works here instead")
        if not tool:
            raise RuntimeError("The installer that comes with the app is missing. Update the app and try again")
        os.makedirs(home(), exist_ok=True)
        shutil.rmtree(new, ignore_errors=True)
        if shutil.disk_usage(home()).free < ROOM:
            raise RuntimeError(f"Blender needs {ROOM // 10**9} GB free on this computer while it is set up")
        version, py, wants = kind
        # everything it fetches stays in one folder, and nothing of the person's own Python setup is read
        env = _clean_env(UV_CACHE_DIR=os.path.join(new, "cache"), UV_PYTHON_INSTALL_DIR=home("python"), UV_PYTHON_PREFERENCE="only-managed", UV_NO_CONFIG="1", UV_NO_PROGRESS="1",
                         UV_HTTP_TIMEOUT="120")
        place = os.path.dirname(os.path.dirname(_python()))
        shutil.rmtree(place, ignore_errors=True)
        _say("Downloading Blender")
        for cmd in ([tool, "venv", "--python", py, place],
                    [tool, "pip", "install", "--python", _python(), "--require-hashes", "--only-binary", ":all:", "-r", os.path.join(HERE, wants)]):
            r = subprocess.run(cmd, env=env, capture_output=True, text=True, errors="replace", timeout=3600)
            if r.returncode:
                print(r.stderr[-3000:], file=sys.stderr)
                raise RuntimeError(_why(r.stderr))
        _say("Trying it out")
        got = _blender("bpy.ops.mesh.primitive_cube_add(size=10)", {}, None, 180)
        if not got[0]:
            raise RuntimeError("Blender was downloaded but made nothing")
        with open(home("blender.ok"), "w") as f:
            f.write(version)
        _say(f"Blender {version} is ready", "done")
    except subprocess.TimeoutExpired:
        _say("The download took too long. Try again", "failed")
    except (RuntimeError, ValueError, OSError) as e:
        _say(str(e)[:400], "failed")
    finally:
        shutil.rmtree(new, ignore_errors=True)


def _why(err: str) -> str:
    low = err.lower()
    if "no space" in low:
        return "This computer ran out of space"
    if "hash" in low and "mismatch" in low:
        return "The download was not the file it should be, so it was thrown away"
    if any(w in low for w in ("dns", "connect", "timed out", "network", "failed to fetch")):
        return "Couldn't download Blender. Check the internet connection and try again"
    return "Blender couldn't be set up: " + (err.strip().splitlines() or ["no reason given"])[-1][:200]


def remove_blender() -> dict:
    with _busy["blender"]:
        if status()["state"] == "working":
            raise ValueError("Blender is still being set up")
        if os.path.exists(home("blender.ok")):
            os.remove(home("blender.ok"))
        shutil.rmtree(os.path.dirname(os.path.dirname(_python())), ignore_errors=True)
        shutil.rmtree(home("python"), ignore_errors=True)
        _say("", "idle")
    return status()


def _fetch_sculta() -> None:
    if ready("sculta"):
        return
    try:
        with urllib.request.urlopen(SCULTA_URL, timeout=60) as r:
            body = r.read(20_000_000)
    except OSError:
        raise RuntimeError("Sculta couldn't be downloaded. Check the internet connection") from None
    if base64.b64encode(hashlib.sha512(body).digest()).decode() != SCULTA_SHA:
        raise RuntimeError("The Sculta download was not the file it should be, so it was thrown away")
    os.makedirs(home(), exist_ok=True)
    tmp = tempfile.mkdtemp(dir=home())
    with tarfile.open(fileobj=io.BytesIO(body)) as t:
        for m in t.getmembers():
            name = m.name.removeprefix("package/")
            if m.isfile() and (name in ("LICENSE", "package.json") or name.startswith(("lib/", "wasm/"))) and ".." not in name:
                p = os.path.join(tmp, *name.split("/"))
                os.makedirs(os.path.dirname(p), exist_ok=True)
                with open(p, "wb") as f:
                    f.write(t.extractfile(m).read())
    place = home(f"sculta-{SCULTA}")
    shutil.rmtree(place, ignore_errors=True)
    os.replace(tmp, place)


# ---------------------------------------------------------------- running a script

def run(engine: str, script: str, params: dict | None = None, start: str | None = None, timeout: float = 240) -> tuple[list, str]:
    """-> (the meshes it made, what it printed). `start` is an STL: `current` in Blender, load("current.stl") in Sculta."""
    if engine not in NAMES:
        raise ValueError("choose sculta or blender")
    if len(script) > 200_000:
        raise ValueError("that script is too long")
    if engine == "blender":
        if not ready("blender"):
            raise RuntimeError("Blender isn't set up here. " + ("The person can press Set up in Settings, and the app does the rest"
                               if blender_kind() else "There is none for this kind of computer. Use Sculta"))
        with _busy["blender"]:
            return _blender(script, params or {}, start, timeout)
    with _busy["sculta"]:
        _fetch_sculta()
        return _sculta(script, params or {}, start, min(timeout, 120))


def _job(cmd, script: str, params: dict, start: str | None, timeout: float, env: dict, **more) -> tuple[list, str]:
    import trimesh
    with tempfile.TemporaryDirectory(prefix="studio3d_") as d:
        d = os.path.realpath(d)
        with open(os.path.join(d, "job.json"), "w", encoding="utf-8") as f:
            json.dump({"script": script, "params": params, "start": bool(start), **more}, f)
        if start:
            shutil.copyfile(start, os.path.join(d, "current.stl"))
        with open(os.path.join(d, "log"), "w+b") as log:
            p = subprocess.Popen(cmd(d), cwd=d, env={**env, "HOME": d, "TMPDIR": d}, stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                                 start_new_session=os.name != "nt")
            try:
                p.wait(timeout)
            except subprocess.TimeoutExpired:
                raise RuntimeError(f"the script was still going after {timeout:g} seconds, so it was stopped. Use fewer faces or a bigger voxel size") from None
            finally:
                if p.poll() is None:
                    os.killpg(p.pid, signal.SIGKILL) if os.name != "nt" else p.kill()
                    p.wait()
            log.seek(0)
            raw = log.read().decode(errors="replace")
        try:
            with open(os.path.join(d, "out.json"), encoding="utf-8") as f:
                out = json.load(f)
        except (OSError, ValueError):
            lib = next((x for x in raw.splitlines() if "cannot open shared object" in x), "")
            raise RuntimeError(f"it stopped without an answer. {lib or raw.strip()[-600:]}") from None
        if out.get("error"):
            raise RuntimeError(out["error"][-2500:] + (f"\nIt printed: {out['said'][-800:]}" if out.get("said") else ""))
        made = []
        for n in out["files"]:
            m = trimesh.load(os.path.join(d, os.path.basename(n)), force="mesh")
            if len(m.faces):
                m.merge_vertices()
                made.append(m)
        return made, out.get("said", "")[:20_000]


def _sculta(script, params, start, timeout, **more):
    node = shutil.which("node")
    if not node:
        raise RuntimeError("Sculta needs Node.js, which the app itself runs on. Start the app from a computer that has it")
    lib = os.path.realpath(home(f"sculta-{SCULTA}"))
    # its engine is WebAssembly, which can't touch the computer; Node itself may only read it and write the job's folder
    return _job(lambda d: [node, "--permission", *(f"--allow-fs-read={x}" for x in (lib, HERE, d)), f"--allow-fs-write={d}",
                           os.path.join(HERE, "sculta_job.mjs"), lib, d],
                script, params, start, timeout, _clean_env(), **more)


def _blender(script, params, start, timeout):
    refuse(script)
    return _job(lambda d: [_python(), "-I", os.path.join(HERE, "blender_job.py"), d], script, params, start, timeout,
                _clean_env(OMP_NUM_THREADS="4"), builtins=sorted(sandbox._SAFE_BUILTIN_NAMES - {"getattr", "hasattr"}))


def sculta_guide(topic: str = "short") -> str:
    """Sculta's own short reference for its language, or one of its topics."""
    with _busy["sculta"]:
        _fetch_sculta()
        return _sculta("", {}, None, 30, guide=topic)[1]


# ---------------------------------------------------------------- what a Blender script may say

OPS = {"object", "mesh", "curve", "curves", "surface", "mball", "transform", "sculpt", "geometry", "lattice", "armature", "pose", "particle",
       "cloth", "node", "collection", "uv", "rigidbody", "paint"}
IMPORTS = {"bpy", "bmesh", "mathutils", "mathutils.noise", "mathutils.geometry", "mathutils.kdtree", "mathutils.bvhtree", "math", "numpy", "random",
           "itertools", "functools"}
_NO = {"app", "utils", "wm", "libraries", "texts", "handlers", "timers", "msgbus", "driver_add", "drivers", "preferences", "expression", "types",
       "path_resolve", "driver_namespace", "script", "extensions"}
_PART = ("filepath", "filename", "directory", "cache_file", "cache_path", "save", "driver", "export", "import_")


def refuse(script: str) -> None:
    """Stop a script that reaches past modelling, before it runs. The job also refuses files and programs while it runs."""
    try:
        tree = ast.parse(script, "<script>")
    except SyntaxError as e:
        raise ValueError(f"line {e.lineno}: {e.msg}") from None

    def no(what, node):
        raise ValueError(f"line {node.lineno}: {what} isn't available to modelling scripts")
    for n in ast.walk(tree):
        if isinstance(n, (ast.Import, ast.ImportFrom)):
            if isinstance(n, ast.ImportFrom) and (n.level or n.module == "bpy"):
                no("importing parts of bpy", n)
            for name in [n.module] if isinstance(n, ast.ImportFrom) else [a.name for a in n.names]:
                if name not in IMPORTS:
                    no(name, n)
        names = [n.attr] if isinstance(n, ast.Attribute) else [a.name for a in n.names] if isinstance(n, ast.ImportFrom) else \
            [n.arg] if isinstance(n, ast.keyword) and n.arg else [n.id] if isinstance(n, ast.Name) else []
        for name in names:
            if name.startswith("__") or (not isinstance(n, ast.Name) and (sandbox._blocked(name) or name in _NO)) or any(p in name.lower() for p in _PART):
                no(name, n)
        if isinstance(n, ast.Call) and any(k.arg is None for k in n.keywords):
            no("** in a call", n)
    # bpy.ops only as bpy.ops.<area>.<tool>
    fine = {id(n.value) for n in ast.walk(tree) if isinstance(n, ast.Attribute) and isinstance(n.value, ast.Attribute)
            and n.value.attr == "ops" and n.attr in OPS}
    # bmesh.ops.<tool>(...) only when called on the spot, which does nothing if `bmesh` was made to mean bpy
    fine |= {id(n.func.value) for n in ast.walk(tree) if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute)
             and isinstance(n.func.value, ast.Attribute) and isinstance(n.func.value.value, ast.Name) and n.func.value.value.id == "bmesh"}
    for n in ast.walk(tree):
        if isinstance(n, ast.Attribute) and n.attr == "ops" and id(n) not in fine:
            no("that part of bpy.ops", n)
