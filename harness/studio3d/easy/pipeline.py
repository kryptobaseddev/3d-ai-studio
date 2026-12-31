"""One call: any model file -> oriented, supported, explained and ready to slice."""
from __future__ import annotations

import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import time
from urllib.parse import quote

import numpy as np
import trimesh

from .. import journal, keep, know, native, opened, origin, rust
from ..rust import either
from ..spec import slugify
from ..opened import mended
from ..validate import validate
from . import about, colors, settings, strength
from . import fins as finning
from .fins import best_fins, joined

EXTS = opened.EXTS


def load(path: str) -> tuple[trimesh.Trimesh, list[str]]:
    mesh = opened.read(path)
    notes = []
    if not mesh.is_watertight:
        mesh = mended(mesh)
        notes.append("The model had holes, which were repaired." if mesh.is_watertight else
                     "The model has holes that could not be repaired. It may still slice, but check the preview.")
    if max(mesh.extents) < 1.0:
        notes.append("This model is under 1 mm across. It was probably saved in meters or inches; scale it first.")
    return mesh, notes


def keep_as_laid(path: str) -> None:
    """Mark a model that is already laid out for printing. Turning a hinge, a chain or a plate
    of loose pieces, or adding fins to it, would spoil it."""
    with open(path + ".as-is", "w") as f:
        f.write(_digest(path))


def is_laid_out(path: str) -> bool:
    try:
        with open(path + ".as-is") as f:
            return f.read() == _digest(path)          # a new file under the old name is not marked
    except OSError:
        return False


def _digest(path: str) -> str:
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def source_of(job_dir: str, uploads: str | None = None) -> str:
    """The model a job was made from. Older jobs kept no copy: then the upload, or the shape that was made to print."""
    kept = sorted(p for p in glob.glob(os.path.join(glob.escape(job_dir), "source.*")) if p.lower().endswith(EXTS))
    if kept:
        return kept[0]
    with open(os.path.join(job_dir, "plan.json"), encoding="utf-8") as f:
        plan = json.load(f)
    old = os.path.join(uploads or "", os.path.basename(plan.get("source") or ""))
    if uploads and os.path.isfile(old) and old.lower().endswith(EXTS):
        return old
    made = os.path.join(job_dir, "print.stl")
    if not os.path.isfile(made):
        raise FileNotFoundError("the model of this print is gone")
    if (plan.get("fins") or {}).get("fins") or "Kept the way it was designed to print." in plan.get("notes", []):
        keep_as_laid(made)                          # it already has its supports, or must not be turned
    return made


def _keep_source(path: str, job: str) -> None:
    """The job's own copy, so its choices can be changed whatever happens to the first file."""
    to = os.path.join(job, "source" + os.path.splitext(path)[1].lower())
    laid = is_laid_out(path)
    if os.path.abspath(path) != os.path.abspath(to):
        shutil.copyfile(path, to + ".new")
        for old in glob.glob(os.path.join(glob.escape(job), "source.*")):
            if not old.endswith(".new"):
                os.remove(old)
        os.replace(to + ".new", to)
    if laid:
        keep_as_laid(to)


def _free_slug(out: str, slug: str, path: str) -> str:
    """Another model with the same file name must not replace a print. The same model again does."""
    for n in range(1, 1000):
        s = slug if n == 1 else f"{slug}-{n}"
        job = os.path.join(out, s)
        if not os.path.isfile(os.path.join(job, "plan.json")):
            return s
        kept = [p for p in glob.glob(os.path.join(glob.escape(job), "source.*")) if p.lower().endswith(EXTS)]
        if kept and _digest(kept[0]) == _digest(path):
            return s
    raise ValueError("too many prints with that name")


def _in_rust(name: str, asked: dict) -> dict | None:
    """The same job done by rust/job, or None when this file has to do it."""
    if not (rust.on() and native.has("fins_best") and shutil.which("node")):
        return None
    path, pull = asked["path"], asked.get("pull")
    wants = ((designed_for(origin.of(path), None) or {}).get("process") or {})
    node, script, names = finning.places()
    got = rust.ask(name, {**asked, "path": os.path.abspath(path), "out": os.path.abspath(asked["out"]), "wants": wants, "own": know.own(),
                          "pull": None if pull is None else [float(x) for x in pull], "node": node, "script": script, "names": names})
    if got["log"]:
        code, said = got["log"]
        journal.note(code, **{k: rust.error(v, "") if k == "error" else v for k, v in said.items()})
    if "plan" not in got:
        raise rust.error(got["kind"], got["why"])
    return got["plan"]


def prepare(path: str, printer: str = "h3c", material: str = "PLA", goal: str = "everyday",
            pull=None, fins: bool = True, orient: bool = True, out: str = "output/easy",
            name: str | None = None, do_slice: bool = True,
            brand: str | None = None, changes: dict | None = None,
            saved: str | None = None, into: str | None = None, own_fins: list | None = None, one_color: bool = False,
            skip: list | None = None) -> dict:
    """Build a job folder and return its plan. Nothing is ever sent to a printer here.
    `name` or `into` (a job's folder name) makes that job again in place.
    `own_fins` are lines a person placed (fins.lines_of); left out, a job made again keeps the ones it had.
    A 3MF with several colors is printed in them, unless `one_color`; see prepare_plate.
    Settings are fitted to the model (know.tune), except the rules in `skip`; left out, a job made again keeps its own."""
    if plan := _in_rust("pipeline.prepare", dict(locals())):
        return plan
    if saved:                                             # settings kept under a name; anything given here goes on top
        from . import options
        kept = options.recall(saved)
        if kept["printer"].lower() != settings.printer(printer)["tag"].lower() or kept["material"] != material.upper():
            raise ValueError(f"{saved!r} was saved for {kept['material']} on the {kept['printer']}")
        goal, brand = kept["goal"], brand or kept["brand"]
        changes = {k: {**kept["changes"].get(k, {}), **(changes or {}).get(k, {})} for k in options.KINDS}
    if not into:
        changes = designed_for(origin.of(path), changes)
    if not one_color and (has := colors.several(path)):
        return prepare_plate(path, _filaments_again(out, into, has, material, brand), printer, goal, out, name, into, changes, arrange=True, do_slice=do_slice, skip=skip)
    p = settings.printer(printer)
    preset = settings.build(printer, material, goal, brand, changes)
    mesh, notes = load(path)
    mesh = joined(mesh)
    asked_fins, asked_orient = fins, orient
    if is_laid_out(path):
        orient = fins = False
        notes.append("Kept the way it was designed to print.")
    said = about.first_name(path, name)
    slug = into or slugify(name or said) or "model"
    if not (into or name):
        slug = _free_slug(out, slug, path)
    job = os.path.join(out, slug)
    os.makedirs(job, exist_ok=True)
    first, was, stood = os.path.basename(path), {}, None
    if into and os.path.isfile(os.path.join(job, "plan.json")):
        with open(os.path.join(job, "plan.json"), encoding="utf-8") as f:
            was = json.load(f)
        first, said = was.get("source") or first, about.kept_name(slug, was)
    bare = _no_supports(path, changes, was)
    _keep_source(path, job)
    for stale in ("print.gcode.3mf", "ticket.json", "fins.stl", "print.glb", "plate.3mf"):   # never leave an old slice beside a new model
        if os.path.exists(os.path.join(job, stale)):
            os.remove(os.path.join(job, stale))

    if orient:
        o = strength.choose(mesh, bed=p["bed"], pull=pull, goal=goal)
        mesh.apply_transform(o.pop("transform"))
        b = o.pop("before")
        o["before"] = {k: b[k] for k in ("overhang_mm2", "height_mm", "across_layers")}
        if o["as_is"]:
            notes.append("The model was already facing the best way.")
        else:
            notes.append(f"Turned the model: overhangs went from {b['overhang_mm2']:g} to "
                         f"{o['overhang_mm2']:g} mm².")
        if o["pull"] is not None:
            how = ("along the layers, which is the strong way" if o["across_layers"] < 0.35 else
                   "partly across the layers, which is weaker" if o["across_layers"] < 0.8 else
                   "across the layers, which is the weak way; tell me where the force goes, or split the part")
            notes.append(f"The main pull ({o['pull_source']}) runs {how}.")
    else:
        lo, hi = mesh.bounds
        mesh.apply_translation([-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2]])
        o = {"as_is": True}
        if any(e > b for e, b in zip(mesh.extents, p["bed"])):
            raise ValueError("the part is too big for this printer")

    fin_info = {"fins": 0}
    model = mesh
    if fins:
        try:
            fin_info = best_fins(mesh, preset["layer_mm"], preset["material"], preset.get("fins"))
            model = fin_info.pop("mesh")
            if fin_info["covered"] < 0.5 and not bare and "enable_support" not in {**preset["process"], **(changes or {}).get("process", {})}:
                model, fin_info = mesh, {**fin_info, "fins": 0, "teeth": 0}
                preset["process"]["enable_support"] = "1"
                fin_info["warnings"] = ["Fins can't hold most of this overhang, so Bambu's own supports are on. Pull them off after printing."]
            if fin_info["fins"]:
                notes.append(f"Added {fin_info['fins']} snap-off fin{'s' * (fin_info['fins'] > 1)} covering {fin_info['covered']:.0%} of the overhang. "
                             "Leave slicer supports off unless a warning says otherwise.")
            if fin_info.get("braces"):
                notes.append(f"Added {fin_info['braces']} snap-off brace{'s' * (fin_info['braces'] > 1)} to keep it from wobbling.")
            if fin_info.get("screw_holes"):
                notes.append("Added two thin steps inside each sunk screw hole, so it prints cleanly without a fin.")
            notes += fin_info["warnings"]
        except ValueError as e:
            fin_info = {"fins": 0, "warnings": [str(e)]}
            notes.append(f"No fins added: {e}.")
    part, pose = fin_info.pop("part", mesh), _pose(mesh)
    if own_fins is None:
        own_fins, stood = (was.get("asked") or {}).get("own_fins") or [], (was.get("asked") or {}).get("pose")
    own_fins = finning.lines_of(own_fins)
    if own_fins and stood and stood != pose:
        own_fins = []
        notes.append("The fins you placed were left out, because the part now lies differently. Place them again.")
    part.export(os.path.join(job, "part.stl"))
    walls = fin_info.pop("walls", None)
    walls = None if model is mesh else walls              # left out when they held too little
    if walls is not None:                                 # the automatic ones, to show beside the part
        walls.export(os.path.join(job, "fins.stl"))
    fin_info["file"] = walls is not None
    advice = know.tune(preset, os.path.join(job, "part.stl"), printer, goal, brand, changes, _skipped(skip, was), bool(fin_info.get("braces")))
    if own_fins:
        walls = finning.draw(os.path.join(job, "part.stl"), own_fins, preset["layer_mm"], preset["material"], preset.get("fins"))
        good = [finning.solid(w) for w in walls if "triangles" in w]
        if good:
            model = trimesh.util.concatenate([model, *good])
            notes.append(f"Added the {len(good)} fin{'s' * (len(good) > 1)} you placed.")
        if len(good) < len(walls):
            fin_info["warnings"] = [*fin_info.get("warnings", []), f"{len(walls) - len(good)} of the fins you placed no longer fit and were left out."]
        fin_info.update(own=len(good), fins=fin_info["fins"] + len(good))
    if any(model.extents[i] > p["bed"][i] for i in range(3)):
        raise ValueError("the part with its fins is too big for this printer")

    rep = validate(mesh.copy(), material=material.upper(), bed_mm=p["bed"],
                   expected_components=max(1, mesh.body_count))
    files = {"model": "print.stl", "settings": "bambu-settings.zip"}
    model.export(os.path.join(job, files["model"]))
    settings.write_bundle([preset], os.path.join(job, files["settings"]))
    try:
        draw_preview(model, os.path.join(job, "preview.png"))
        files["preview"] = "preview.png"
    except Exception as e:  # a missing picture must not fail the job
        notes.append(f"No preview picture ({type(e).__name__}).")

    sliced = _noted(slice_job, job, printer, preset) if do_slice else {"sliced": False, "reason": "skipped"}
    if sliced["sliced"]:
        files["sliced"] = "print.gcode.3mf"
    plan = {"job": slug, "dir": os.path.abspath(job), "source": first, "name": said, "printer": p["tag"],
            "asked": {"brand": brand, "fins": asked_fins, "pull": list(pull) if pull is not None else None, "orient": asked_orient, **({"no_supports": True} if bare else {}),
                      **({"own_fins": own_fins, "pose": pose} if own_fins else {}), **_skipping(skip, was, advice)},
            "material": material.upper(), "goal": goal, "changes": preset.get("changed") or {}, "tuned_for": preset["known"], "size_mm": [round(float(x), 1) for x in mesh.extents],
            "orientation": o, "fins": fin_info, "slice": sliced, "files": files, "advice": advice,
            "settings": {"process": preset["process"]["name"], "filament": preset["filament"]["name"]},
            "notes": notes + preset["notes"], "issues": rep.issues, "warnings": rep.warnings + fin_info.get("warnings", [])}
    if os.path.dirname(os.path.abspath(path)) != plan["dir"]:       # a remake from the job's own copy keeps what it has
        origin.keep(job, origin.of(path))
    keep.write_json(os.path.join(job, "plan.json"), plan, indent=2)
    return plan


def designed_for(made: dict | None, changes: dict | None) -> dict | None:
    """The settings a ready-made design asks for, under whatever the person chose."""
    from ..tools import core
    t = core.TOOLS.get(((made or {}).get("design") or {}).get("tool"))
    if not t or not t.print_with or not settings.profiles_dir():        # without Bambu Studio's own list no single setting can be changed
        return changes
    return {**(changes or {}), "process": {**t.print_with, **(changes or {}).get("process", {})}}


def _no_supports(path: str, changes: dict | None, was: dict) -> bool:
    """Whether the design or the person wants none. It lasts when the print is made again: a plan leaves out a setting that is
    the usual one, so its list of changes alone would forget it and supports would come on by themselves."""
    said = (changes or {}).get("process", {}).get("enable_support")
    if said is not None:
        return str(said) == "0"
    asks = ((designed_for(origin.of(path), None) or {}).get("process") or {}).get("enable_support")
    return bool((was.get("asked") or {}).get("no_supports")) or asks == "0"


def _skipped(skip: list | None, was: dict) -> list:
    return list(skip if skip is not None else (was.get("asked") or {}).get("skip") or [])


def _skipping(skip: list | None, was: dict, advice: dict | None) -> dict:
    """What the plan remembers of the rules a person turned off."""
    off = advice["skip"] if advice else _skipped(skip, was)
    return {"skip": off} if off else {}


def _filaments_again(out: str, into: str | None, has: list[str], material: str, brand: str | None) -> list[dict]:
    """A print made again keeps the filament and slot of each color, unless the material is another one."""
    try:
        with open(os.path.join(out, into or "", "plan.json"), encoding="utf-8") as f:
            was = (json.load(f).get("asked") or {}).get("filaments") or []
    except OSError:
        was = []
    if len(was) == len(has) and was[0]["material"] == material.upper():
        return was
    return [{"color": c, "material": material, "filament": brand, "slot": None} for c in has]


def prepare_plate(path: str, filaments: list[dict], printer: str = "h3c", goal: str = "everyday", out: str = "output/easy", name: str | None = None,
                  into: str | None = None, changes: dict | None = None, arrange: bool = False, do_slice: bool = True,
                  skip: list | None = None) -> dict:
    """Get a colored 3MF ready: the parts stay as they lie, each color with its own filament. Nothing is sent to a printer here.
    `filaments`, in the order the file numbers them: [{color, material, filament: "SUNLU PETG" or None, slot: [unit, slot] or None}].
    `arrange` puts everything, as one group, in the middle of the plate; without it 0, 0 is the front left corner."""
    if plan := _in_rust("pipeline.prepare_plate", dict(locals())):
        return plan
    if not into:
        changes = designed_for(origin.of(path), changes)
    p, plate = settings.printer(printer), colors.Plate(path)
    if plate.plates > 1:
        raise ValueError("that file has more than one plate. Save the one you want on its own first")
    if not isinstance(filaments, list) or not 1 <= len(filaments) <= colors.MOST:
        raise ValueError(f"use 1 to {colors.MOST} colors")
    if max(plate.used) > len(filaments):
        raise ValueError(f"the model uses {max(plate.used)} colors, but only {len(filaments)} filaments were given")
    kept = []
    for f in filaments:
        slot = f.get("slot")
        kept.append({"color": colors.clean(f.get("color")), "material": str(f.get("material") or "").upper(), "filament": f.get("filament") or None,
                     "slot": [int(x) for x in slot] if slot is not None else None})
        if slot is not None and len(slot) != 2:
            raise ValueError("a slot is its unit and its slot number")
    used = sorted(plate.used)
    kinds = {kept[n - 1]["material"] for n in used}
    if len({colors.FAMILY.get(k, k) for k in kinds}) > 1:
        raise ValueError(f"{' and '.join(sorted(kinds))} don't stick to each other and need different heat. Use one material for all colors")
    presets = [settings.build(printer, f["material"], goal, f["filament"], changes) for f in kept]
    main = presets[used[0] - 1]
    mesh = plate.mesh
    lo, hi = mesh.bounds
    move = [p["bed"][0] / 2 - (lo[0] + hi[0]) / 2, p["bed"][1] / 2 - (lo[1] + hi[1]) / 2, -lo[2]] if arrange else [0, 0, 0]
    lo, hi = lo + move, hi + move
    if lo[0] < -.01 or lo[1] < -.01 or any(hi[i] > p["bed"][i] + .01 for i in range(3)):
        raise ValueError("the parts don't fit on this printer's plate" if arrange else "a part hangs over the edge of the plate")
    if abs(lo[2]) > .05:
        raise ValueError("the parts must stand on the plate")

    slug = into or slugify(name or about.first_name(path)) or "model"
    if not (into or name):
        slug = _free_slug(out, slug, path)
    job = os.path.join(out, slug)
    first, said, was = os.path.basename(path), about.first_name(path, name), {}
    if into and os.path.isfile(os.path.join(job, "plan.json")):
        with open(os.path.join(job, "plan.json"), encoding="utf-8") as f:
            was = json.load(f)
        first, said = was.get("source") or first, about.kept_name(slug, was)
    bare = _no_supports(path, changes, was)
    boxes = [_box(g, move) for g in plate.groups]
    several = len(used) > 1
    spot = colors.room(boxes, p["bed"], (46, 46)) or colors.room(boxes, p["bed"], (36, 36)) if several else None
    if several and not spot:
        raise ValueError("there is no room left for the small tower that keeps the colors clean. It needs a free spot of about 4 x 4 cm")
    os.makedirs(job, exist_ok=True)
    _keep_source(path, job)
    for stale in ("print.gcode.3mf", "ticket.json", "fins.stl", "part.stl"):
        if os.path.exists(os.path.join(job, stale)):
            os.remove(os.path.join(job, stale))
    plate.write(os.path.join(job, "plate.3mf"), move)
    mesh.apply_translation(move)
    mesh.export(os.path.join(job, "print.stl"))
    shown = plate.by_color([f["color"] for f in kept])
    colors.write_glb(shown, os.path.join(job, "print.glb"))
    files = {"model": "print.stl", "colored": "print.glb", "plate": "plate.3mf", "settings": "bambu-settings.zip"}
    notes = [] if arrange else ["Kept the way you laid it out."]
    need = finning.overhang(joined(mesh))                # a letter standing on its tag hangs over nothing
    if need > 20 and not bare and "enable_support" not in {**main["process"], **(changes or {}).get("process", {})}:
        main["process"]["enable_support"] = "1"
        notes.append("Some of it hangs in the air, so Bambu's own supports are on. Snap-off fins don't work with several colors yet.")
    advice = know.tune(main, os.path.join(job, "print.stl"), printer, goal, kept[used[0] - 1]["filament"], changes, _skipped(skip, was))
    settings.write_bundle([presets[n - 1] for n in used], os.path.join(job, files["settings"]))
    try:
        from ..tools.export import picture
        picture(shown, os.path.join(job, "preview.png"), 720)
        files["preview"] = "preview.png"
    except Exception as e:  # a missing picture must not fail the job
        notes.append(f"No preview picture ({type(e).__name__}).")
    sliced = _noted(slice_plate, job, printer, main, presets, [f["color"] for f in kept], boxes, spot) if do_slice else {"sliced": False, "reason": "skipped"}
    tower, cost, grams = sliced.pop("tower", None), sliced.pop("cost", None), sliced.pop("grams", {})
    if sliced["sliced"]:
        files["sliced"] = "print.gcode.3mf"
    rep = validate(mesh.copy(), material=main["material"], bed_mm=p["bed"], expected_components=max(1, mesh.body_count))
    plan = {"job": slug, "dir": os.path.abspath(job), "source": first, "name": said, "printer": p["tag"],
            "asked": {"brand": kept[used[0] - 1]["filament"], "fins": False, "pull": None, "orient": False, "filaments": kept, "arrange": arrange, **({"no_supports": True} if bare else {}), **_skipping(skip, was, advice)},
            "material": main["material"], "goal": goal, "changes": main.get("changed") or {}, "tuned_for": main["known"],
            "size_mm": [round(float(x), 1) for x in mesh.extents], "orientation": {"as_is": True}, "fins": {"fins": 0}, "slice": sliced, "files": files, "advice": advice,
            "colors": [{"filament": n, **{k: kept[n - 1][k] for k in ("color", "material", "slot")}, "tuned_for": presets[n - 1]["known"], "grams": grams.get(str(n))} for n in used],
            "filaments_in_file": len(kept), "tower": tower, "color_cost": cost,
            "settings": {"process": main["process"]["name"], "filament": main["filament"]["name"]},
            "notes": [*notes, *_notes_by_color(used, presets)], "issues": rep.issues, "warnings": rep.warnings}
    if os.path.dirname(os.path.abspath(path)) != plan["dir"]:
        origin.keep(job, origin.of(path))
    keep.write_json(os.path.join(job, "plan.json"), plan, indent=2)
    return plan


def _notes_by_color(used: list, presets: list) -> list[str]:
    """What holds for all colors once, and the rest with the color it is about."""
    every = [presets[n - 1]["notes"] for n in used]
    shared = [x for x in every[0] if all(x in e for e in every)]
    return shared + [f"Color {i}: {x}" for i, e in enumerate(every, 1) for x in e if x not in shared]


def _box(group: list, move) -> list:
    pts = np.vstack([m.vertices for m, _ in group])[:, :2] + move[:2]
    return [*pts.min(0).tolist(), *pts.max(0).tolist()]


def _pose(mesh: trimesh.Trimesh) -> str:
    """The same for the same part lying the same way, so placed fins are only used where they were placed."""
    return hashlib.sha256(np.round(np.sort(mesh.triangles_center, axis=0), 1).astype(np.float32).tobytes()).hexdigest()[:16]


def draw_preview(mesh: trimesh.Trimesh, path: str, width: int = 720) -> None:
    """Shaded picture with true hidden surfaces: dense surface points, nearest one wins each pixel."""
    from PIL import Image, ImageFilter
    a, e = np.radians(-55), np.radians(24)
    toward = np.array([np.cos(e) * np.cos(a), np.cos(e) * np.sin(a), np.sin(e)])   # part -> viewer
    right = np.array([-np.sin(a), np.cos(a), 0.0])
    up = np.cross(toward, right)
    v = mesh.vertices @ np.column_stack([right, up])
    lo, span = v.min(0), np.ptp(v, axis=0)
    k = 0.88 * width / max(span)
    w, h = (np.ceil(span * k) + 0.06 * width * 2).astype(int)
    light, color = np.array([0.35, -0.55, 0.76]), [255.0, 107.0, 53.0]
    front = mesh.face_normals @ toward > 0
    # a sampled point lands in the pixel it is inside of, so pixel middles are half a pixel in
    at = np.column_stack([(v - lo) * k + 0.06 * width - 0.5, mesh.vertices @ toward])
    img = native.call("draw", [(native.points(at), native.faces(mesh.faces[front]),
                                native.points(0.35 + 0.65 * np.clip(mesh.face_normals[front] @ light, 0, 1)), color)], int(w), int(h), 255)
    if img is not None:
        Image.fromarray(img.reshape(h, w, 3)).filter(ImageFilter.MedianFilter(5)).save(path)
        return
    pts, face = trimesh.sample.sample_surface(mesh, 3_000_000, seed=1)
    n = mesh.face_normals[face]
    front = n @ toward > 0
    pts, n = pts[front], n[front]
    xy = ((pts @ np.column_stack([right, up]) - lo) * k + 0.06 * width).astype(int)
    order = np.argsort(pts @ toward)                       # far to near, so near overwrites
    shade = 0.35 + 0.65 * np.clip(n @ light, 0, 1)
    img = np.full((h, w, 3), 255, np.uint8)
    img[h - 1 - xy[order, 1], xy[order, 0]] = (np.array(color) * shade[order, None]).astype(np.uint8)
    Image.fromarray(img).filter(ImageFilter.MedianFilter(5)).save(path)   # fills missed pixels


def bambu_exe() -> str | None:
    """Bambu Studio on this computer, or the copy inside the container (STUDIO3D_BAMBU)."""
    from ..slicer import _macos_app_path
    exe = os.environ.get("STUDIO3D_BAMBU") or _macos_app_path("bambustudio")
    return exe if exe and os.path.exists(exe) and settings.profiles_dir() else None


def slicer_status() -> dict:
    return {"ready": bool(bambu_exe()), "where": "container" if os.path.exists("/.dockerenv") else "computer"}


def can_open() -> bool:
    return bool(shutil.which("open") and bambu_exe())


def _no_slicer() -> dict:
    return {"sliced": False, "reason": "Bambu Studio was not found on this computer." if not os.path.exists("/.dockerenv") else
            "This machine can't make the final print file, because Bambu Lab has no Bambu Studio for its processor."}


def _noted(slicing, *a) -> dict:
    """Slices, and leaves a line in the activity log."""
    began, seconds = time.monotonic(), lambda: time.monotonic() - began
    try:
        r = slicing(*a)
    except Exception as e:
        journal.note("slicing.failed", seconds=seconds(), error=e)
        raise
    code = r.pop("exit", None)
    if r["sliced"]:
        journal.note("slicing.finished", seconds=seconds())
    elif not bambu_exe():
        journal.note("slicing.missing")
    else:
        journal.note("slicing.failed", seconds=seconds(), exit=code)
    return r


@either
def slice_plate(job: str, printer: str, main: dict, presets: list, hues: list, boxes: list, spot, timeout: float = 300) -> dict:
    """Slice in several colors, exactly as laid out. Then once more in one color, to say what the colors cost."""
    from ..slicer import _parse_gcode_text, _read_gcode_from_3mf, _run
    from ..spools.api import usage_in_file
    exe = bambu_exe()
    if not exe:
        return _no_slicer()
    job = os.path.abspath(job)
    prof = settings.write_slicer_profiles(printer, main, job)
    each = settings.write_filaments(printer, presets, hues, job)

    code = None

    def go(model: str, filaments: list, to: str, at, seconds: float) -> str:
        nonlocal code
        with open(prof["process"], encoding="utf-8") as f:
            d = json.load(f)
        if at:
            d.update(wipe_tower_x=[f"{at[0]:.1f}"], wipe_tower_y=[f"{at[1]:.1f}"])
            with open(prof["process"], "w", encoding="utf-8") as f:
                json.dump(d, f)
        if os.path.exists(to):
            os.remove(to)
        res = _run([exe, "--load-settings", f"{prof['machine']};{prof['process']}", "--load-filaments", ";".join(filaments),
                    "--arrange", "0", "--orient", "0", "--slice", "0", "--export-3mf", to, model], seconds, dict(os.environ), cwd=job)
        code, text = res.get("rc"), _read_gcode_from_3mf(to) if os.path.exists(to) else ""
        if not text:
            raise RuntimeError((res.get("tail") or "Bambu Studio made no print file.")[-500:])
        return text

    out, tower = os.path.join(job, "print.gcode.3mf"), None
    try:
        text = go(os.path.join(job, "plate.3mf"), each, out, spot, timeout)
        tower = colors.tower_in(out)
        if tower and _touches(tower, boxes, settings.printer(printer)["bed"]):      # it came out bigger than the spot
            again = colors.room(boxes, settings.printer(printer)["bed"], (tower[2] - tower[0] + 8, tower[3] - tower[1] + 8))
            if not again:
                raise RuntimeError("There is no room left for the small tower that keeps the colors clean. Make space on the plate.")
            text = go(os.path.join(job, "plate.3mf"), each, out, again, timeout)
            tower = colors.tower_in(out)
            if tower and _touches(tower, boxes, settings.printer(printer)["bed"]):
                raise RuntimeError("The small tower that keeps the colors clean doesn't fit beside the parts. Make space on the plate.")
    except RuntimeError as e:
        if os.path.exists(out):
            os.remove(out)
        return {"sliced": False, "reason": str(e), "exit": code}
    _name_printer(out, settings.model_id(printer))
    made = {"sliced": True, **_parse_gcode_text(text, main["material"]), "grams": {str(u["filament"]): round(u["grams"], 2) for u in usage_in_file(out)}}
    if tower:
        made["tower"] = {"x": tower[0], "y": tower[1], "width": round(tower[2] - tower[0], 1), "depth": round(tower[3] - tower[1], 1)}
        made["cost"] = _color_cost(job, go, each, made, text, main["material"])
    for f in each:
        os.remove(f)
    return made


def _color_cost(job: str, go, each: list, made: dict, text: str, material: str) -> dict:
    from ..slicer import _parse_gcode_text
    cost = {"changes": text.count("\n; CP TOOLCHANGE START")}
    one, to = os.path.join(job, "one-color.3mf"), os.path.join(job, "one-color.gcode.3mf")
    try:
        colors.Plate(os.path.join(job, "plate.3mf")).write(one, one=True)
        plain = _parse_gcode_text(go(one, each[:1], to, None, 120), material)
        cost.update(minutes=round((_seconds(made["print_time"]) - _seconds(plain["print_time"])) / 60), grams=round(made["filament_g"] - plain["filament_g"], 1))
    except (RuntimeError, KeyError):
        pass                                             # the print is ready; only the comparison is missing
    finally:
        for f in (one, to):
            if os.path.exists(f):
                os.remove(f)
    return cost


def _seconds(said: str) -> int:
    return sum(int(n) * {"d": 86400, "h": 3600, "m": 60, "s": 1}[u] for n, u in re.findall(r"(\d+)\s*([dhms])", said))


def _touches(t: list, boxes: list, bed) -> bool:
    return t[0] < 0 or t[1] < 0 or t[2] > bed[0] or t[3] > bed[1] or any(t[0] < b[2] and t[2] > b[0] and t[1] < b[3] and t[3] > b[1] for b in boxes)


@either
def slice_job(job: str, printer: str, preset: dict, timeout: float = 300) -> dict:
    """Slice with the installed Bambu Studio, keeping OUR orientation."""
    from ..slicer import _parse_gcode_text, _read_gcode_from_3mf, _run
    exe = bambu_exe()
    if not exe:
        return _no_slicer()
    job = os.path.abspath(job)
    prof = settings.write_slicer_profiles(printer, preset, job)
    out = os.path.join(job, "print.gcode.3mf")
    res = _run([exe, "--load-settings", f"{prof['machine']};{prof['process']}", "--load-filaments", prof["filament"],
                "--arrange", "1", "--orient", "0", "--slice", "0", "--export-3mf", out,
                os.path.join(job, "print.stl")], timeout, dict(os.environ),
               cwd=job)   # Bambu Studio drops a result.json where it runs
    text = _read_gcode_from_3mf(out) if os.path.exists(out) else ""
    if not text:
        if os.path.exists(out):
            os.remove(out)
        return {"sliced": False, "reason": (res.get("tail") or "Bambu Studio made no print file.")[-500:], "exit": res.get("rc")}
    _name_printer(out, settings.model_id(printer))
    return {"sliced": True, **_parse_gcode_text(text, preset["material"])}


@either
def _name_printer(path: str, code: str | None) -> None:
    """Bambu Studio's command line leaves the printer model blank in the file; its window fills it in. So do we."""
    import zipfile
    info, blank = "Metadata/slice_info.config", b'key="printer_model_id" value=""'
    with zipfile.ZipFile(path) as z:
        if not code or info not in z.namelist() or blank not in z.read(info):
            return
        with zipfile.ZipFile(path + ".new", "w", zipfile.ZIP_DEFLATED) as new:
            for i in z.infolist():
                data = z.read(i)
                new.writestr(i, data.replace(blank, blank[:-1] + code.encode() + b'"') if i.filename == info else data)
    os.replace(path + ".new", path)


def can_connect() -> bool:
    return bool(shutil.which("open") and any(glob.glob(os.path.join(d, "Bambu*Connect*.app"))
                                             for d in ("/Applications", os.path.expanduser("~/Applications"))))


def open_in_connect(job_dir: str) -> dict:
    """Hand a sliced job to Bambu Connect, Bambu's own sender. The person picks the printer and presses Send there,
    so the printer can stay in cloud mode. Link format: wiki.bambulab.com/en/software/bambu-connect"""
    path = os.path.abspath(os.path.join(job_dir, "print.gcode.3mf"))
    if not os.path.exists(path):
        raise FileNotFoundError("this job has not been sliced yet")
    if not can_connect():
        raise RuntimeError("Bambu Connect is not installed on the computer running this app")
    url = f"bambu-connect://import-file?path={quote(path, safe='')}&name={quote(os.path.basename(os.path.abspath(job_dir)), safe='')}&version=1.0.0"
    r = subprocess.run(["open", url], capture_output=True, text=True, timeout=30)
    return {"opened": r.returncode == 0, "path": path, **({"reason": r.stderr[-300:]} if r.returncode else {})}


def open_in_studio(job_dir: str) -> dict:
    """Hand the job to Bambu Studio. The person checks it and presses Print there."""
    names = ("print.gcode.3mf", "print.stl")
    path = next((os.path.join(job_dir, n) for n in names if os.path.exists(os.path.join(job_dir, n))), None)
    if not path:
        raise FileNotFoundError("prepare the model first")
    if not shutil.which("open"):
        return {"opened": False, "path": path, "reason": "open this file in Bambu Studio yourself"}
    r = subprocess.run(["open", "-a", "BambuStudio", path], capture_output=True, text=True, timeout=30)
    return {"opened": r.returncode == 0, "path": path, **({"reason": r.stderr[-300:]} if r.returncode else {})}
