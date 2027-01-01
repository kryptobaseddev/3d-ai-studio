"""Easy printing: settings, print direction, snap-off fins, local page, printer guard."""
import json
import os
import sys
import threading
import time
import urllib.error
import urllib.request
import zipfile

import manifold3d as m3
import numpy as np
import pytest
import trimesh

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))
from conftest import HOME
from studio3d.easy import fins, pipeline, settings, sources, strength  # noqa: E402
from studio3d.app.server import App  # noqa: E402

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
    monkeypatch.setattr(sys, "platform", "linux")
    for k in ("STUDIO3D_BAMBU", "STUDIO3D_BBL_PROFILES"):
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


def test_sunlu_petg_has_its_own_settings_on_the_h3c():
    f = settings.build("h3c", "PETG", "everyday", "sunlu")["filament"]
    assert f["name"] == "Easy SUNLU PETG H3C" and f["filament_flow_ratio"] == ["0.95", "0.95"]
    assert f["textured_plate_temp"] == ["60"]
    assert any("general PLA" in n for n in settings.build("h3c", "PLA", "fast", "Acme")["notes"])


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


def test_downloads_are_filtered(tmp_path):
    for n in ("a.stl", "b.txt", "c.gcode.3mf"):
        (tmp_path / n).write_text("x")
    assert [x["name"] for x in sources.recent_downloads(str(tmp_path))] == ["a.stl"]


# ---- the web app

@pytest.fixture
def page(tmp_path):
    dl = tmp_path / "dl"
    dl.mkdir()
    hook().export(dl / "hook.stl")
    s = App(0, str(tmp_path / "out"), str(dl))
    threading.Thread(target=s.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{s.server_address[1]}"

    def req(path, body=None, person=None, headers=None):
        h = {**HOME, "X-Engine-Secret": s.secret, **({"X-Person": person} if person else {}), **(headers or {})}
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
    return "person-1"


def test_page_prepares_a_download(page, me):
    code, body = page("/api/prepare", {"download": "hook.stl", "printer": "H3C", "material": "PLA", "goal": "fast"}, me)
    assert code == 200, body
    job = json.loads(body)["job"]
    assert page(f"/files/{job}/print.stl", person=me)[0] == 200
    assert page(f"/files/{job}/plan.json", person=me)[0] == 404
    jobs = json.loads(page("/api/jobs", person=me)[1])["jobs"]
    assert [j["job"] for j in jobs] == [job] and "dir" not in jobs[0]


def test_prints_can_be_hidden_and_deleted(page, me, tmp_path):
    out = tmp_path / "out"
    make = {"download": "hook.stl", "printer": "H3C", "material": "PLA", "goal": "fast"}
    job = json.loads(page("/api/prepare", make, me)[1])["job"]
    hidden = lambda: [j["hidden"] for j in json.loads(page("/api/jobs", person=me)[1])["jobs"]]
    assert hidden() == [False]
    assert page("/api/jobs/hide", {"jobs": [job], "on": True}, me)[0] == 200 and hidden() == [True]
    assert page("/api/jobs/hide", {"jobs": [job], "on": False}, me)[0] == 200 and hidden() == [False]
    page("/api/jobs/hide", {"jobs": [job], "on": True}, me)
    os.utime(out / job / "plan.json", (time.time() + 60,) * 2)                           # made again
    assert hidden() == [False]
    d = out / "_builds" / "clip"
    d.mkdir(parents=True)
    hook().export(d / "model.stl")
    (d / "report.json").write_text('{"print_ready": true}')
    (out / "camera").mkdir()
    for bad in ({"jobs": [job, "nope"]}, {"jobs": ["../x"]}, {"jobs": ["_uploads"]}, {"jobs": ["camera"]}, {"jobs": [job], "designs": ["../clip"]}):
        assert page("/api/jobs/delete", bad, me)[0] == 400
    assert (out / job).exists() and d.exists() and (out / "_uploads" / "hook.stl").exists()
    assert page("/api/jobs/delete", {"jobs": [job]}, headers={"X-Private": "1"})[0] == 404   # not for a model to press
    assert page("/api/jobs/delete", {"jobs": [job], "designs": ["clip"]}, me)[0] == 200
    assert not (out / job).exists() and not d.exists() and not (out / "_uploads" / "hook.stl").exists() and hidden() == []
    assert (tmp_path / "dl" / "hook.stl").exists()                                       # the person's own download stays


def test_deleting_a_print_keeps_a_model_others_still_use(page, me, tmp_path):
    out = tmp_path / "out"
    job = json.loads(page("/api/prepare", {"download": "hook.stl", "printer": "H3C", "material": "PLA", "goal": "fast"}, me)[1])["job"]
    chat = out / "_maker" / "abc"
    chat.mkdir(parents=True)
    (chat / "events.jsonl").write_text(json.dumps({"type": "model", "upload": "hook.stl"}) + "\n")
    assert page("/api/jobs/delete", {"jobs": [job]}, me)[0] == 200
    assert not (out / job).exists() and (out / "_uploads" / "hook.stl").exists()


def test_a_print_can_be_changed_without_its_first_file(page, me, tmp_path):
    out, jobs = tmp_path / "out", lambda: json.loads(page("/api/jobs", person=me)[1])["jobs"]
    make = {"printer": "H3C", "material": "PLA", "goal": "fast"}
    job = json.loads(page("/api/prepare", {**make, "download": "hook.stl", "fins": False}, me)[1])["job"]
    assert page("/api/job/edit", {"job": job, "name": "  Coat   hook ", "note": "for the hall"}, me)[0] == 200
    (out / "_uploads" / "hook.stl").unlink()
    code, body = page("/api/prepare", {**make, "job": job, "goal": "strong"}, me)
    assert code == 200 and json.loads(body)["job"] == job and json.loads(body)["source"] == "hook.stl"
    j, = jobs()
    assert (j["name"], j["note"], j["goal"]) == ("Coat hook", "for the hall", "strong")
    # a print from before the app kept copies: only the finished shape is left, and its supports are not added twice
    (out / job / "source.stl").unlink()
    plan = json.loads((out / job / "plan.json").read_text())
    (out / job / "plan.json").write_text(json.dumps({**{k: v for k, v in plan.items() if k not in ("name", "asked")}, "source": "model.stl", "fins": {"fins": 3}}))
    before = trimesh.load(out / job / "print.stl").bounds
    assert page("/api/prepare", {**make, "job": job}, me)[0] == 200
    assert np.allclose(trimesh.load(out / job / "print.stl").bounds, before, atol=.01)
    for bad in ({"job": job, "name": " "}, {"job": job, "name": "x" * 81}, {"job": "../x", "name": "a"}, {"job": "gone", "name": "a"}):
        assert page("/api/job/edit", bad, me)[0] == 400


def test_another_model_with_the_same_file_name_is_another_print(tmp_path):
    out = str(tmp_path / "out")
    for i, d in enumerate(("bambuly-tag", "bird-house")):
        (tmp_path / d).mkdir()
        trimesh.creation.box((20, 20, 10 + i)).export(tmp_path / d / "model.stl")
    make = lambda d: pipeline.prepare(str(tmp_path / d / "model.stl"), out=out, do_slice=False)
    a, b = make("bambuly-tag"), make("bird-house")
    assert (a["name"], b["name"]) == ("bambuly tag", "bird house") and a["job"] != b["job"]
    assert make("bambuly-tag")["job"] == a["job"]


def test_agents_designs_show_up_and_can_be_printed(page, me, tmp_path):
    d = tmp_path / "out" / "_builds" / "clip"
    d.mkdir(parents=True)
    hook().export(d / "model.stl")
    (d / "report.json").write_text('{"print_ready": true}')
    assert "clip" in [x["id"] for x in json.loads(page("/api/designs", person=me)[1])["designs"]]
    assert json.loads(page("/api/designs/use", {"id": "clip"}, me)[1]) == {"upload": "clip.stl"}
    assert (tmp_path / "out" / "_uploads" / "clip.stl").exists()
    assert page("/api/designs/use", {"id": "../clip"}, me)[0] == 400


def test_nothing_works_before_signing_in(page):
    for path, body in (("/api/home", None), ("/files/x/print.stl", None), ("/api/print/approve", {"job": "x", "ticket": "y"}),
                       ("/api/account/agent", {"on": True})):
        assert page(path, body)[0] == 401


def test_the_engine_answers_only_its_own_web_server(page, me):
    for wrong in ("", "guess"):
        assert page("/api/home", None, me, {"X-Engine-Secret": wrong})[0] == 403
        assert page("/mcp", {}, headers={"X-Engine-Secret": wrong})[0] == 403


def test_what_a_model_steers_can_never_press_a_persons_button(page, me):
    for path in ("/api/print/approve", "/api/printer/save", "/api/printer/allow", "/api/account/agent"):
        assert page(path, {}, headers={"X-Private": "1"})[0] == 404
        assert page(path, {}, me, {"X-Private": "1"})[0] == 404          # adding a person does not help


def test_page_refuses_paths(page, me):
    assert page("/files/..%2f..%2fetc/passwd", person=me)[0] == 404
    assert page("/api/prepare", {"download": "../../etc/passwd", "printer": "A1", "material": "PLA", "goal": "fast"}, me)[0] == 400
    assert page("/api/open", {"job": "../x"}, me)[0] == 400


def test_agent_key_opens_mcp_and_nothing_else(page, me):
    ask = {"jsonrpc": "2.0", "id": 1, "method": "tools/list"}
    assert page("/mcp", ask)[0] == 401
    assert page("/mcp", ask, me)[0] == 401                                               # being signed in is not a key
    a = json.loads(page("/api/account/agent", {"name": "Mine"}, me)[1])
    h = {"Authorization": f"Bearer {a['key']}"}
    code, body = page("/mcp", ask, headers=h)
    names = {t["name"] for t in json.loads(body)["result"]["tools"]}
    assert code == 200 and "print_prepare" in names
    assert not any(w in n for n in names for w in ("approve", "allow", "key"))
    assert page("/mcp", {"jsonrpc": "2.0", "method": "notifications/initialized"}, headers=h)[0] == 202
    for p in ("/api/print/approve", "/api/printer/save", "/api/account/agent/allow", "/api/account/agent"):
        assert page(p, {}, headers=h)[0] == 401
        assert page(p, {}, headers={**h, "X-Private": "1"})[0] == 404
    seen = json.loads(page("/api/account", person=me)[1])["agents"]
    assert seen[0]["name"] == "Mine" and seen[0]["seen"] and not seen[0]["prints"] and not seen[0]["credits"] and "hash" not in seen[0]
    page("/api/account/agent/remove", {"id": a["id"]}, me)
    assert page("/mcp", ask, headers=h)[0] == 401


def test_a_print_an_agent_asked_for_waits_until_answered(tmp_path):
    import time
    from studio3d.easy import printer
    t = {"id": "t1", "printer": "Big", "made": time.time(), "approved": False, "filament": {"label": "Slot 2"}}
    printer._save_ticket(str(tmp_path), t)
    assert printer.waiting(str(tmp_path)) == {"ticket": "t1", "printer": "Big", "filament": {"label": "Slot 2"}}
    printer.refuse(str(tmp_path))
    assert printer.waiting(str(tmp_path)) is None
    printer._save_ticket(str(tmp_path), {**t, "made": time.time() - printer.TICKET_TTL - 1})
    assert printer.waiting(str(tmp_path)) is None


def test_mcp_lists_easy_tools_and_none_of_them_starts_a_print():
    import subprocess
    msgs = [{"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "find_models", "arguments": {"query": "hook"}}}]
    r = subprocess.run([sys.executable, os.path.join(ROOT, "mcp", "server.py"), "--all-tools"], input="\n".join(map(json.dumps, msgs)),
                       capture_output=True, text=True, timeout=90)
    a, b = sorted((json.loads(x) for x in r.stdout.splitlines()), key=lambda x: x["id"])
    names = {t["name"] for t in a["result"]["tools"]}
    assert {"print_prepare", "find_models", "find_import", "print_open", "printer_status"} <= names
    actions = next(t for t in a["result"]["tools"] if t["name"] == "printer_control")["inputSchema"]["properties"]["action"]["enum"]
    assert not {"approve", "start", "request-print"} & set(actions)
    assert "makerworld.com" in b["result"]["content"][0]["text"]


def test_letters_standing_on_a_plate_are_not_an_overhang(tmp_path):
    plate, a, b = (trimesh.creation.box(e) for e in ((60, 16, 2.6), (6, 8, 1), (6, 8, 1)))
    plate.apply_translation([0, 0, 1.3])
    a.apply_translation([-10, 0, 3.1])
    b.apply_translation([10, 0, 3.1])
    path = str(tmp_path / "tag.stl")
    trimesh.util.concatenate([plate, a, b]).export(path)
    plan = pipeline.prepare(path, "h3c", "PETG", out=str(tmp_path), do_slice=False)
    assert not plan["warnings"] and not any("overhang" in n for n in plan["notes"])
    apart = trimesh.util.concatenate([plate, a.copy().apply_translation([0, 0, 5])])
    assert fins.joined(apart).body_count == 2                     # a real gap stays one


def test_a_slicer_stopped_for_memory_says_so():
    from studio3d.slicer import _run
    assert "too big for the memory" in _run(["sh", "-c", "kill -9 $$"], 10, dict(os.environ))["tail"]


def test_what_the_check_finds_is_said_in_plain_words():
    """validate.py speaks to agents; web/src/lib/checks.ts says it to people."""
    import subprocess
    from studio3d.validate import validate
    open_box, far, wide = trimesh.creation.box([20, 20, 0.3]), trimesh.creation.box([5, 5, 5]), trimesh.creation.box([900, 20, 20])
    open_box.update_faces([i > 1 for i in range(len(open_box.faces))])
    far.apply_translation([50, 0, 0])
    found = []
    for m in (open_box, trimesh.util.concatenate([trimesh.creation.box([20, 20, 0.3]), far]), wide):
        r = validate(m, do_repair=False)
        found += r.issues + r.warnings
    assert {f[:2] for f in found} == {"D1", "D3"} and len(found) >= 4
    lib = "file://" + os.path.join(ROOT, "web", "src", "lib", "checks.ts")
    code = f"import {{ plain }} from {json.dumps(lib)}; console.log(JSON.stringify(plain({json.dumps(found + ['Fins are off.'])})))"
    r = subprocess.run(["node", "--experimental-strip-types", "--no-warnings", "--input-type=module", "-e", code], capture_output=True, text=True, timeout=60)
    said = json.loads(r.stdout)
    assert "Fins are off." in said and len(said) == 5 and not any(s.startswith("D") or "—" in s for s in said), said
