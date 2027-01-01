"""Uses a finished image the way a person does, and stops with an error at the first thing that doesn't work.

    python3 docker/check.py ghcr.io/kryptobaseddev/bambuly:latest

It starts its own container on its own port with its own empty data, locked down like compose.yaml, and removes them afterwards."""
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

IMAGE, NAME, VOLUME, PORT = sys.argv[1], "bambuly-check", "bambuly-check-data", 8799
BASE = f"http://127.0.0.1:{PORT}"
ME = {"name": "Check", "email": "check@example.com", "password": "correct horse battery"}
SHELF = tempfile.mkdtemp(prefix="bambuly-check-")          # stands for the NAS's folder of models
cookie = ""
plain = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def docker(*a, ok=True):
    r = subprocess.run(["docker", *a], capture_output=True, text=True)
    if ok and r.returncode:
        raise SystemExit(f"docker {a[0]}: {r.stderr.strip()}")
    return (r.stdout + r.stderr).strip()


def ask(path, body=None, wait=300, raw=False, name=""):
    data = body if isinstance(body, bytes) else None if body is None else json.dumps(body).encode()
    r = urllib.request.Request(BASE + path, data, {"Origin": BASE, "X-App": "1", "Cookie": cookie, "X-File-Name": name,
                                                   "Content-Type": "application/octet-stream" if isinstance(body, bytes) else "application/json"})
    try:
        with plain.open(r, timeout=wait) as x:
            b = x.read()
            return b if raw else (json.loads(b or b"{}"), x.headers)
    except urllib.error.HTTPError as e:
        raise SystemExit(f"FAILED {path}: {e.code} {e.read()[:400].decode(errors='replace')}") from None


def start():
    docker("run", "-d", "--name", NAME, "-p", f"127.0.0.1:{PORT}:8765", "-v", f"{VOLUME}:/data",
           "-v", f"{SHELF}:/library/models:ro", "-e", "STUDIO3D_MODELS_NAME=/nas/models", "-e", "STUDIO3D_TEMPLATES_NAME=",
           "--cap-drop", "ALL", "--security-opt", "no-new-privileges:true", IMAGE)
    began = time.time()
    while time.time() - began < 90:
        try:
            return ask("/health", wait=3)[0]
        except (OSError, SystemExit):
            time.sleep(0.5)
    raise SystemExit("the app did not start:\n" + docker("logs", NAME, ok=False)[-3000:])


def box(x, y, z, at=(0, 0, 0)):
    p = [(at[0] + x * (i & 1), at[1] + y * (i >> 1 & 1), at[2] + z * (i >> 2)) for i in range(8)]
    t = [(0, 2, 1), (1, 2, 3), (4, 5, 6), (5, 7, 6), (0, 1, 4), (1, 5, 4), (2, 6, 3), (3, 6, 7), (0, 4, 2), (2, 4, 6), (1, 3, 5), (3, 7, 5)]
    return [tuple(p[i] for i in f) for f in t]


def stl(tri):
    return b"\0" * 80 + struct.pack("<I", len(tri)) + b"".join(struct.pack("<12fH", 0, 0, 0, *(v for p in f for v in p), 0) for f in tri)


def step(what):
    print(f"ok  {what}", flush=True)


def main():
    global cookie
    build = start().get("build")
    step(f"starts, build {build}")
    _, h = ask("/api/auth/sign-up/email", ME)
    cookie = "; ".join(c.split(";")[0] for c in h.get_all("Set-Cookie") or [])
    assert cookie, "no sign-in cookie"
    step("makes an account and signs in")

    for page in ("/", "/prints", "/tools", "/printers", "/spools", "/find", "/settings", "/tools/name_sign"):
        assert b"<html" in ask(page, raw=True), page
    step("shows every screen")

    made, _ = ask("/api/tools/make", {"tool": "name_sign", "params": {"text": "Ada"}})
    assert made["upload"] and made["files"]
    rack, _ = ask("/api/tools/make", {"tool": "key-rack", "params": {}})
    assert ask(f"/api/tools/file?name={rack['name']}&file={rack['files']['step']}", raw=True).startswith(b"ISO-10303-21")
    plate, _ = ask("/api/plates/start", {"source": f"design:{made['name']}", "printer": "h3c"})
    painted, _ = ask("/api/plates/ready", {"id": plate["id"]})
    step("makes a template, saves one as STEP, and slices one in its two colors from the build plate")

    up, _ = ask("/api/upload", stl(box(30, 20, 10)), name="block.stl")
    os.chmod(SHELF, 0o755)
    with open(os.path.join(SHELF, "shelf block.stl"), "wb") as f:
        f.write(stl(box(12, 12, 12)))
    hit, = ask("/api/library?q=shelf")[0]["files"]
    assert ask("/api/library/use", {"path": hit["path"]})[0]["upload"]
    places = {p["id"]: p for p in ask("/api/storage")[0]["places"]}
    assert places["data"]["ready"] and places["models"]["ready"] and places["models"]["name"] == "/nas/models" and not places["templates"]["set"], places
    step("uses a model from a folder of the NAS")
    home, _ = ask("/api/home")
    jobs = [painted["job"]]
    for printer, material in (("H3C", "PETG"), ("A1", "PLA")):
        for f in (up["upload"], made["upload"]):
            j, _ = ask("/api/prepare", {"upload": f, "printer": printer, "material": material, "goal": next(iter(home["goals"])), "fins": True, "brand": None})
            assert j["slice"]["sliced"], f"{printer}: {j['slice']['reason']}"
            assert len(ask(f"/files/{j['job']}/print.gcode.3mf", raw=True)) > 10_000
            jobs.append(j["job"])
            step(f"slices for the {printer} in {material}, takes {j['slice']['print_time']}, uses {j['slice']['filament_g']} g")

    ask("/api/spools")
    settings, _ = ask("/api/print-settings", {"printer": "h3c", "material": "PETG", "goal": "everyday", "every": True})
    assert len(settings["settings"]) > 300
    step("lists filament and print settings")

    inside = docker("exec", NAME, "sh", "-c", "cat /proc/[0-9]*/comm; id -u; command -v ffmpeg uv node")
    assert "studio3d\n" in inside and "python" not in inside, "the app's server should be the Rust one, and no Python"
    assert "\n1000\n" in inside, "it runs as the wrong user"
    docker("exec", NAME, "/app/.venv/bin/python", "-c", "import sys; sys.path.insert(0, '/app/harness'); import studio3d_native; studio3d_native.recipe; from uv import find_uv_bin; find_uv_bin()")
    made = docker("exec", "-w", "/tmp", NAME, "studio3d", "run-script", "--code", "import numpy as np\nresult = box(*np.array([20, 10, 5])) - cylinder(9, d=4)")
    assert json.loads(made)["ok"], made
    step("runs the Rust server as an ordinary user, with its helpers, and runs a model script")

    docker("rm", "-f", NAME)
    start()
    assert {j["job"] for j in ask("/api/jobs")[0]["jobs"]} == set(jobs)
    ask("/api/auth/sign-in/email", ME)
    step("keeps the account, sign-in and prints when the container is replaced, as in an update")

    for _ in range(40):
        if docker("inspect", "-f", "{{.State.Health.Status}}", NAME) == "healthy":
            break
        time.sleep(1)
    else:
        raise SystemExit("Docker does not see it as healthy")
    began = time.time()
    docker("stop", "-t", "20", NAME)
    assert time.time() - began < 15, "it had to be killed"
    bad = [x for x in docker("logs", NAME).splitlines() if "Traceback" in x or "Error:" in x]
    assert not bad, bad
    step("reports healthy, stops cleanly, and logs no errors")


try:
    docker("rm", "-f", NAME, ok=False), docker("volume", "rm", VOLUME, ok=False)
    main()
    print("everything works")
except BaseException:
    print(docker("logs", "--tail", "40", NAME, ok=False), file=sys.stderr)
    raise
finally:
    shutil.rmtree(SHELF, ignore_errors=True)
    docker("rm", "-f", NAME, ok=False), docker("volume", "rm", VOLUME, ok=False)
