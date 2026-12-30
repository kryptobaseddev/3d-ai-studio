"""Easy printing: settings, print direction, snap-off fins, local page, printer guard."""
import json
import os
import sys
import threading
import urllib.error
import urllib.request
import zipfile

import manifold3d as m3
import numpy as np
import pytest
import trimesh

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from studio3d.easy import fins, pipeline, printer, settings, sources, strength  # noqa: E402
from studio3d.app import auth  # noqa: E402
from studio3d.app.server import App, host_ok  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def block(x, y, z, at):
    m = trimesh.creation.box((x, y, z))
    m.apply_translation(at)
    return m


def hook():
    return trimesh.boolean.union([block(8, 20, 60, (0, 0, 30)), block(40, 20, 8, (20, 0, 56)),
                                  block(8, 20, 20, (36, 0, 46))])


@pytest.fixture(autouse=True)
def clean_env(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "cfg"))
    monkeypatch.setattr(sys, "platform", "linux")
    for k in ("STUDIO3D_BAMBU", "STUDIO3D_BBL_PROFILES", "STUDIO3D_BAMBU_MCP"):
        monkeypatch.delenv(k, raising=False)


# ---- settings

@pytest.mark.parametrize("pk", ["h3c", "a1"])
@pytest.mark.parametrize("mat", ["PLA", "PETG"])
@pytest.mark.parametrize("goal", list(settings.GOALS))
def test_presets_have_matching_list_lengths(pk, mat, goal):
    r, p = settings.build(pk, mat, goal), settings.PRINTERS[pk]
    for k, v in r["process"].items():
        if k.endswith("_speed"):
            assert len(v) == len(p["process_variants"])
    for k in ("nozzle_temperature", "filament_retraction_length"):
        if k in r["filament"]:
            assert len(r["filament"][k]) == len(p["filament_variants"])
    assert r["process"]["inherits"].endswith(f"@BBL {p['tag']}")


def test_petg_is_cooler_slower_and_says_to_dry():
    r = settings.build("h3c", "petg", "everyday")
    assert r["filament"]["nozzle_temperature"] == ["245", "245"]
    assert r["process"]["outer_wall_speed"] == ["100"] * 3
    assert any("Dry PETG" in n and "6 and 8" in n for n in r["notes"])


def test_unknown_choices_are_refused():
    for a in (("x9", "PLA", "fast"), ("a1", "NYLON", "fast"), ("a1", "PLA", "magic")):
        with pytest.raises(ValueError):
            settings.build(*a)


def test_flatten_resolves_inherits_and_include(tmp_path):
    d = tmp_path / "process"
    d.mkdir()
    (d / "root.json").write_text(json.dumps({"name": "root", "a": "1", "b": "1", "c": "1"}))
    (d / "mix.json").write_text(json.dumps({"name": "mix", "b": "2", "c": "2"}))
    (d / "leaf.json").write_text(json.dumps({"name": "leaf", "inherits": "root", "include": ["mix"], "c": "3"}))
    r = settings.flatten(str(tmp_path), "process", "leaf", {"name": "mine", "a": "9", "inherits": "leaf"})
    assert (r["a"], r["b"], r["c"], r["name"]) == ("9", "2", "3", "mine")
    assert "inherits" not in r and "include" not in r


@pytest.mark.parametrize("pk", ["h3c", "a1"])
def test_slicer_is_told_the_build_plate(tmp_path, pk):
    p, preset = settings.PRINTERS[pk], settings.build(pk, "PETG", "everyday")
    for kind, name in (("machine", p["machine"]), ("process", preset["process"]["inherits"]),
                       ("filament", preset["filament"]["inherits"])):
        (tmp_path / kind).mkdir()
        (tmp_path / kind / f"{name}.json").write_text(json.dumps({"name": name}))
    out = settings.write_slicer_profiles(pk, preset, str(tmp_path), base=str(tmp_path))
    with open(out["process"]) as f:
        assert json.load(f)["curr_bed_type"] == "Textured PEI Plate"


# ---- print direction

def test_upright_rod_is_laid_down():
    r = strength.choose(block(8, 8, 100, (0, 0, 50)))
    assert r["height_mm"] == 8 and r["across_layers"] < 0.05


def test_stated_pull_beats_the_easy_pose():
    # a plate pulled through its thickness is stood on edge so the pull runs along the layers
    r = strength.choose(block(40, 40, 12, (0, 0, 6)), pull=[0, 0, 1], goal="strong")
    assert r["across_layers"] < 0.05 and r["height_mm"] == 40


def test_too_big_and_bad_pull_are_refused():
    with pytest.raises(ValueError, match="too big"):
        strength.choose(block(400, 400, 400, (0, 0, 200)))
    with pytest.raises(ValueError):
        strength.choose(block(5, 5, 5, (0, 0, 2)), pull=[0, 0, 0])


# ---- fins

def test_fins_hold_the_overhang_and_leave_a_snap_gap():
    part, s = hook(), fins.FinSpec()
    r = fins.add_fins(part, s)
    out = r["mesh"]
    assert r["fins"] >= 4 and r["teeth"] > 10 and r["covered"] > 0.9
    assert out.is_watertight and out.body_count == 1          # teeth join fins to part
    assert np.allclose(out.bounds[1][2], 60)
    # everything touching the underside is teeth: a small, perforated share of it
    pm, om = fins._to_manifold(part), fins._to_manifold(out)
    extra = om - pm
    gap = m3.Manifold.cube([200, 200, 0.02], True).translate([0, 0, 52 - 0.1])
    touching = (extra ^ gap).volume() / 0.02
    assert 0 < touching < 0.2 * 28 * 20
    # and the part itself is untouched
    assert (pm - om).volume() < 1e-3


def test_no_overhang_means_no_fins():
    c = block(20, 20, 20, (0, 0, 10))
    r = fins.add_fins(c)
    assert r["fins"] == 0 and r["covered"] == 1.0 and r["mesh"] is c


def test_overhang_above_the_part_is_reported_not_hidden():
    # a shelf over a bigger base: the bed cannot reach it
    m = trimesh.boolean.union([block(60, 60, 5, (0, 0, 2.5)), block(10, 10, 40, (0, 0, 25)),
                               block(40, 40, 5, (0, 0, 47.5))])
    r = fins.add_fins(m)
    assert r["fins"] == 0 and r["uncovered_mm2"] > 1000 and r["warnings"]


def test_open_mesh_is_refused():
    m = hook()
    m.update_faces(np.arange(len(m.faces)) > 1)
    with pytest.raises(ValueError, match="closed solid"):
        fins.add_fins(m)


# ---- the whole job

def test_prepare_writes_a_complete_job_and_clears_old_slices(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_BAMBU", str(tmp_path / "missing"))
    src = tmp_path / "Wall Hook.stl"
    hook().export(src)
    old = tmp_path / "out" / "wall-hook"
    old.mkdir(parents=True)
    (old / "print.gcode.3mf").write_text("old")
    (old / "ticket.json").write_text("{}")
    p = pipeline.prepare(str(src), "h3c", "PETG", "strong", pull=[0, 0, 1], out=str(tmp_path / "out"))
    assert p["job"] == "wall-hook" and p["slice"]["sliced"] is False
    for f in p["files"].values():
        assert os.path.exists(os.path.join(p["dir"], f))
    assert not (old / "print.gcode.3mf").exists() and not (old / "ticket.json").exists()
    with zipfile.ZipFile(os.path.join(p["dir"], "bambu-settings.zip")) as z:
        assert len(z.namelist()) == 2


def test_links_are_escaped_and_downloads_are_filtered(tmp_path):
    assert all(" " not in x["url"] for x in sources.search_links("phone stand & clip"))
    for n in ("a.stl", "b.txt", "c.gcode.3mf"):
        (tmp_path / n).write_text("x")
    assert [x["name"] for x in sources.recent_downloads(str(tmp_path))] == ["a.stl"]


# ---- printer guard, against a stand-in MCP server

FAKE = '''
import sys, json, os
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m: continue
    if m["method"] == "initialize": r = {"protocolVersion": "2024-11-05", "capabilities": {}, "serverInfo": {"name": "f", "version": "1"}}
    else:
        open(os.environ["CALLS"], "a").write(json.dumps(m["params"]) + "\\n")
        r = {"content": [{"type": "text", "text": "ok " + os.environ["BAMBU_TOKEN"]}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
'''


@pytest.fixture
def fake(tmp_path, monkeypatch):
    (tmp_path / "fake.py").write_text(FAKE)
    monkeypatch.setenv("CALLS", str(tmp_path / "calls"))
    monkeypatch.setenv("STUDIO3D_BAMBU_MCP", json.dumps([sys.executable, str(tmp_path / "fake.py")]))
    job = tmp_path / "jobs" / "thing"
    job.mkdir(parents=True)
    (job / "print.gcode.3mf").write_bytes(b"sliced")
    (job / "plan.json").write_text(json.dumps({"printer": "H3C"}))

    def calls():
        p = tmp_path / "calls"
        return [json.loads(x) for x in p.read_text().splitlines()] if p.exists() else []
    return job, calls


def test_access_code_is_private(fake):
    printer.save_printer("Big", "H3C", "10.0.0.5", "S1", "secret99")
    assert os.stat(printer._cfg_path()).st_mode & 0o777 == 0o600
    assert "secret99" not in json.dumps(printer.list_printers())
    assert "secret99" not in printer.read("Big", "status")["text"]


def test_print_needs_permission_approval_and_the_same_file(fake):
    job, calls = fake
    j = str(job)
    printer.save_printer("Big", "h3c", "10.0.0.5", "S1", "code")
    with pytest.raises(PermissionError):
        printer.request_start("Big", j)                        # off by default
    printer.save_printer("Big", "h3c", "10.0.0.5", "S1", "code", allow_start=True)
    printer.save_printer("Small", "a1", "10.0.0.6", "S2", "code", allow_start=True)
    with pytest.raises(PermissionError, match="made for"):
        printer.request_start("Small", j)                      # wrong printer
    t = printer.request_start("Big", j)
    with pytest.raises(PermissionError, match="not approved"):
        printer.start(j)
    with pytest.raises(PermissionError):
        printer.approve(j, "wrong")
    printer.approve(j, t["ticket"])
    (job / "print.gcode.3mf").write_bytes(b"swapped")
    with pytest.raises(PermissionError, match="changed"):
        printer.start(j)
    assert calls() == []                                       # nothing reached the printer
    t = printer.request_start("Big", j)
    printer.approve(j, t["ticket"])
    printer.start(j)
    assert [c["name"] for c in calls()] == ["print_3mf"] and calls()[0]["arguments"]["bambu_model"] == "h3c"
    with pytest.raises(PermissionError):
        printer.start(j)                                       # one approval, one print


# ---- the web app

@pytest.fixture
def page(tmp_path, monkeypatch):
    web = tmp_path / "web"
    web.mkdir()
    (web / "index.html").write_text("<title>app</title>")
    monkeypatch.setenv("STUDIO3D_WEB", str(web))
    auth._fails.clear()
    dl = tmp_path / "dl"
    dl.mkdir()
    hook().export(dl / "hook.stl")
    s = App(0, str(tmp_path / "out"), str(dl))
    threading.Thread(target=s.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{s.server_address[1]}"

    def req(path, body=None, cookie=None, headers=None):
        h = {"X-App": "1", **({"Cookie": f"{auth.COOKIE}={cookie}"} if cookie else {}), **(headers or {})}
        r = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(), headers=h)
        try:
            with urllib.request.urlopen(r, timeout=60) as x:
                return x.status, x.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()
    yield req
    s.shutdown()
    s.server_close()


@pytest.fixture
def me(page):
    return auth.sign_in(auth.new_code(), "test")


def test_page_prepares_a_download(page, me):
    code, body = page("/api/prepare", {"download": "hook.stl", "printer": "H3C", "material": "PLA", "goal": "fast"}, me)
    assert code == 200, body
    job = json.loads(body)["job"]
    assert page(f"/files/{job}/print.stl", cookie=me)[0] == 200
    assert page(f"/files/{job}/plan.json", cookie=me)[0] == 404
    jobs = json.loads(page("/api/jobs", cookie=me)[1])["jobs"]
    assert [j["job"] for j in jobs] == [job] and "dir" not in jobs[0]


def test_nothing_works_before_signing_in(page):
    for path, body in (("/api/home", None), ("/files/x/print.stl", None), ("/api/print/approve", {"job": "x", "ticket": "y"}),
                       ("/api/account/code", {}), ("/api/account/agent", {"on": True})):
        assert page(path, body)[0] == 401
    assert page("/", None)[0] == 200                       # only the empty shell


def test_a_code_works_once_and_guessing_is_slowed(page):
    code = auth.new_code()
    assert page("/api/session", {"code": code.lower().replace("-", " "), "device": "Phone"})[0] == 200
    assert page("/api/session", {"code": code})[0] == 403
    for _ in range(19):
        page("/api/session", {"code": "WRONG"})
    assert page("/api/session", {"code": auth.new_code()})[0] == 429


def test_signed_out_device_loses_access(page, me):
    sid = auth.devices()[0]["id"]
    assert page("/api/account/remove", {"id": sid}, me)[0] == 200
    assert page("/api/home", cookie=me)[0] == 401


def test_page_refuses_outsiders(page, me):
    assert page("/api/open", {"job": "x"}, me, {"X-App": ""})[0] == 403                  # another site's form
    assert page("/api/home", None, me, {"Origin": "https://evil.example"})[0] == 403
    assert page("/", None, None, {"Host": "evil.example"})[0] == 403                     # DNS rebinding
    assert page("/files/..%2f..%2fetc/passwd", cookie=me)[0] == 404
    assert page("/..%2f..%2fetc/passwd.txt")[0] == 404
    assert page("/api/prepare", {"download": "../../etc/passwd", "printer": "A1", "material": "PLA", "goal": "fast"}, me)[0] == 400
    assert page("/api/open", {"job": "../x"}, me)[0] == 400
    assert host_ok("192.168.1.9:8765") and host_ok("[::1]:8765") and host_ok("mini.local") and not host_ok("a.example:8765")


def test_agent_key_opens_mcp_and_nothing_else(page, me):
    ask = {"jsonrpc": "2.0", "id": 1, "method": "tools/list"}
    assert page("/mcp", ask)[0] == 401
    assert page("/mcp", ask, me)[0] == 401                                               # a person's cookie is not a key
    key = json.loads(page("/api/account/agent", {"on": True}, me)[1])["key"]
    h = {"Authorization": f"Bearer {key}"}
    code, body = page("/mcp", ask, headers=h)
    names = {t["name"] for t in json.loads(body)["result"]["tools"]}
    assert code == 200 and "easy_prepare" in names
    assert not any(w in n for n in names for w in ("approve", "start_print"))
    assert page("/mcp", {"jsonrpc": "2.0", "method": "notifications/initialized"}, headers=h)[0] == 202
    for p in ("/api/print/approve", "/api/printer/save", "/api/account/code"):
        assert page(p, {}, headers=h)[0] == 401
        assert page(p, {}, key)[0] == 401
    page("/api/account/agent", {"on": False}, me)
    assert page("/mcp", ask, headers=h)[0] == 401


def test_mcp_lists_easy_tools_and_none_of_them_starts_a_print():
    import subprocess
    msgs = [{"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "easy_find_models", "arguments": {"query": "hook"}}}]
    r = subprocess.run([sys.executable, os.path.join(ROOT, "mcp", "server.py")], input="\n".join(map(json.dumps, msgs)),
                       capture_output=True, text=True, timeout=90)
    a, b = [json.loads(x) for x in r.stdout.splitlines()]
    names = {t["name"] for t in a["result"]["tools"]}
    assert {"easy_prepare", "easy_find_models", "easy_open", "easy_printer"} <= names
    actions = next(t for t in a["result"]["tools"] if t["name"] == "easy_printer")["inputSchema"]["properties"]["action"]["enum"]
    assert not {"approve", "start", "request-print"} & set(actions)
    assert "makerworld.com" in b["result"]["content"][0]["text"]
