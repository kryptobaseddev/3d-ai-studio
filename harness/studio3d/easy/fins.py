"""Snap-off support fins.

`best_fins` is what the app uses: the printfins.com engine (vendor/THIRD-PARTY.md), whose shapes and gaps come from
its author's real prints. `add_fins`, below it, is our own simpler version for computers without Node.

A fin is a thin wall on the bed that stops one layer short of the overhang. Small
teeth bridge that gap every few millimeters, so the contact is perforated: it holds
while printing and snaps off after. Dimensions follow the approach Slant 3D describes
publicly (0.2 mm gap, 0.4-0.8 mm teeth one layer tall, a wide foot).

Only bed-reachable overhangs get fins. Anything hanging over the part itself is
REPORTED as uncovered, never silently skipped.
"""
from __future__ import annotations

import json
import math
import os
import shutil
import subprocess
import tempfile
from dataclasses import dataclass

import manifold3d as m3
import numpy as np
import trimesh

from .. import helper, native, opened, rust


@dataclass
class FinSpec:
    layer: float = 0.2        # tooth height and gap: exactly one printed layer
    thick: float = 0.84       # two 0.42 mm lines
    spacing: float = 6.0      # between fins; also the longest bridge left between them
    tooth: float = 0.6
    tooth_every: float = 4.0
    clearance: float = 0.5    # sideways air between a fin and the part
    foot: float = 4.0
    foot_h: float = 0.6
    min_height: float = 3.0   # shorter than this is not worth a fin
    limit_deg: float = 50.0
    step: float = 0.5


def _to_manifold(mesh: trimesh.Trimesh) -> m3.Manifold:
    m = mesh.copy()
    m.merge_vertices()
    try:
        out = m3.Manifold(m3.Mesh(np.asarray(m.vertices, np.float32), np.asarray(m.faces, np.uint32)))
    except Exception as e:   # some manifold3d versions raise, others return a status
        raise ValueError("this model is not a closed solid; repair it first") from e
    if out.status() != m3.Error.NoError or out.is_empty():
        raise ValueError("the model is not a closed solid, so fins cannot be added; repair it first")
    return out


def _to_mesh(man: m3.Manifold) -> trimesh.Trimesh:
    d = man.to_mesh()
    return trimesh.Trimesh(np.asarray(d.vert_properties)[:, :3], np.asarray(d.tri_verts), process=True)


def _bottoms(mesh: trimesh.Trimesh, xy: np.ndarray, limit_deg: float):
    """First surface met going up from the bed at each point: (z, needs_support)."""
    z = np.full(len(xy), np.nan)
    need = np.zeros(len(xy), bool)
    if not len(xy):
        return z, need
    o = np.column_stack([xy, np.full(len(xy), -1.0)])
    loc, ray, tri = mesh.ray.intersects_location(o, np.tile([0, 0, 1.0], (len(xy), 1)), multiple_hits=True)
    order = np.lexsort((loc[:, 2], ray))
    rays, first = np.unique(ray[order], return_index=True)
    hit = order[first]
    z[rays] = loc[hit, 2]
    down = np.clip(-mesh.face_normals[tri[hit], 2], 0, 1)
    need[rays] = (np.degrees(np.arcsin(down)) > limit_deg) & (loc[hit, 2] > 0.6)
    return z, need


def _runs(mask: np.ndarray):
    edges = np.flatnonzero(np.diff(np.r_[False, mask, False].astype(int)))
    return zip(edges[::2], edges[1::2])


ENGINE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "vendor", "support-fins.mjs")


NAMES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "fin_settings.json")


def _rust(name: str, mesh, *more):
    """What rust/shape/src/fins.rs says, as (answer,), or None when this file has to do it."""
    if not (rust.on() and native.has(name)):
        return None
    return (getattr(native.module(), name)(native.points(mesh.vertices), native.faces(mesh.faces), *more),)


def _mesh(made) -> trimesh.Trimesh:
    return trimesh.Trimesh(np.array(made[0], float), np.array(made[1], np.int64), process=False)


def places() -> tuple:
    """Node, the engine that draws fins, and what it calls our settings."""
    return shutil.which("node"), ENGINE, NAMES


def gap_for(layer: float, material: str) -> str:
    """The gap a fin leaves under the part: two layers for PETG, which welds to a closer support, one for the rest."""
    return f"{min(0.6, max(0.2, layer * (2 if material.upper().startswith('PETG') else 1))):g}"


def _flags(choices: dict) -> list[str]:
    """Our fin settings (data/fin_settings.json) as the engine's own words."""
    from .options import catalog
    out = []
    for key, v in choices.items():
        e = catalog()["fins"][key]
        if e["type"] == "yes_no":
            out.append(f"--{'' if v == '1' else 'no-'}{e['flag']}")
        elif key != "fin_mode":
            out += [f"--{e['flag']}", v.rstrip("%")]
    return out


def _engine(path: str, out: str, layer: float, material: str, mode: str, choices: dict, alone: bool = True) -> dict:
    """Run the fin engine once. `alone` writes only the fins; otherwise the part comes with them, its screw holes stepped."""
    r = helper.run([shutil.which("node"), ENGINE, path, "-o", out, *(["--fins-only"] if alone else []), "--json", "--mode", mode,
                        "--layer-height", f"{layer:g}", *_flags({"fin_gap": gap_for(layer, material), **choices})], capture_output=True, text=True, timeout=120)
    try:
        got = json.loads(r.stdout.strip().splitlines()[-1])
    except (IndexError, ValueError):
        raise RuntimeError((r.stderr or "the fin engine gave no answer")[-300:]) from None
    if r.returncode or got.get("error"):
        raise RuntimeError(str(got.get("error") or r.stderr)[-300:])
    return got["stats"]


MOST_OWN = 60


def lines_of(given) -> list:
    """Fins a person placed: pairs of points on the underside, in mm, with the part as it lies on the plate."""
    if not isinstance(given, list) or len(given) > MOST_OWN:
        raise ValueError(f"place up to {MOST_OWN} fins")
    try:
        at = np.asarray(given, float).reshape(len(given), 2, 3)
    except (TypeError, ValueError):
        raise ValueError("a fin is two points, each x, y and z") from None
    if not np.isfinite(at).all() or np.abs(at).max(initial=0) > 1000:
        raise ValueError("a fin's points must be on the plate")
    return at.round(3).tolist()


def draw(part: str, lines: list, layer: float, material: str, choices: dict | None = None) -> list[dict]:
    """One fin under each line on the part in this STL file: {triangles, length, height, tines} or {reason}."""
    c = {"fin_gap": gap_for(layer, material), **(choices or {})}
    if not lines:
        return []
    if not shutil.which("node"):
        raise ValueError("placing fins by hand needs Node on the computer that runs this app")
    if rust.on() and native.has("fins_draw"):
        return json.loads(native.module().fins_draw(os.path.abspath(part), [tuple(map(tuple, x)) for x in lines], layer, material, json.dumps(choices or {}), places()))
    o = {"layerHeight": layer, "gap": float(c["fin_gap"]), "tines": c.get("fin_teeth") != "0", "bottomAnchors": c.get("fin_foot_lines") == "1",
         "tineDensity": float(c.get("fin_grip", "0").rstrip("%")) / 100, "plateOnly": c.get("fin_plate_only") == "1"}
    for key, name in (("fin_side_gap", "sideClearance"), ("fin_foot_gap", "bottomGap")):
        if key in c:
            o[name] = float(c[key])
    r = helper.run([shutil.which("node"), ENGINE, "draw"], input=json.dumps({"part": os.path.abspath(part), "lines": lines, "options": o}),
                       capture_output=True, text=True, timeout=120)
    try:
        drawn = json.loads(r.stdout)
    except ValueError:
        raise RuntimeError((r.stderr or "the fin engine gave no answer")[-300:]) from None
    return [{**w, "reason": w["reason"].replace(" — ", ": ")} if "reason" in w else w if ok else {"reason": "both ends must be on the underside of the part"}
            for w, ok in zip(drawn, _under(part, lines), strict=True)]


def _under(part: str, lines: list) -> np.ndarray:
    """Which lines have both ends on an underside. The engine doesn't ask, and would draw a loose wall beside the part."""
    mesh = opened.read(part)
    down = np.flatnonzero((mesh.face_normals[:, 2] < -0.05) & (mesh.triangles_center[:, 2] > 0.05))
    if not len(down):
        return np.zeros(len(lines), bool)
    _, away, _ = trimesh.proximity.closest_point(mesh.submesh([down], append=True), np.asarray(lines, float).reshape(-1, 3))
    return (away.reshape(-1, 2) < 0.3).all(axis=1)


def solid(wall: dict) -> trimesh.Trimesh:
    at = np.asarray(wall["triangles"], float).reshape(-1, 3)
    return trimesh.Trimesh(at, np.arange(len(at)).reshape(-1, 3), process=True)


MODES = {"automatic": ("auto", "full"), "fewer": ("auto",), "every overhang": ("full",)}


def best_fins(mesh: trimesh.Trimesh, layer: float = 0.2, material: str = "PLA", choices: dict | None = None) -> dict:
    """Same answer as add_fins, from the better engine when Node is here. `choices` are checked settings (options.check).
    The part itself changes only where a screw head is sunk into its underside, which gets two thin steps instead of a fin."""
    choices, spec = choices or {}, FinSpec(layer=layer)
    if not shutil.which("node"):
        r = add_fins(mesh, spec)
        if choices:
            r["warnings"].append("The fin settings were left out, because they need Node on the computer that runs this app.")
        return r
    if abs(float(mesh.bounds[0][2])) > 0.01:
        raise ValueError("put the model on the bed (z = 0) before adding fins")
    try:
        got = _rust("fins_best", mesh, layer, material, json.dumps(choices), places())
    except RuntimeError:                            # the engine stopped or took too long
        return add_fins(mesh, spec)
    if got:
        facts, part, walls = got[0]
        part, walls = _mesh(part) if part else mesh, _mesh(walls) if walls else None
        return {"mesh": part if walls is None else trimesh.util.concatenate([part, walls]), "part": part, "walls": walls, **json.loads(facts)}
    if "fin_threshold" in choices:
        spec.limit_deg = max(spec.limit_deg, 90 - float(choices["fin_threshold"]))
    best, whole = None, None
    with tempfile.TemporaryDirectory() as tmp:
        src = os.path.join(tmp, "part.stl")
        light = _lighter(mesh)
        light.export(src)
        for mode in MODES[choices.get("fin_mode", "automatic")]:
            out = os.path.join(tmp, mode + ".stl")
            try:
                st = _engine(src, out, layer, material, mode, choices)
            except (RuntimeError, subprocess.TimeoutExpired):
                if best:
                    break
                return add_fins(mesh, spec)
            fins = trimesh.load(out, force="mesh") if os.path.exists(out) else None
            if fins is not None and not len(fins.faces):
                fins = None
            need, held = _held(mesh, spec, fins)
            if best is None or held > best[2] * 1.05:
                best = (fins, need, held, st, mode)
            if need == 0 or held >= 0.9 * need:
                break                               # the light version is enough
        if light is mesh and best[1] and choices.get("fin_screw_holes") != "0":
            whole = _stepped(mesh, src, os.path.join(tmp, "whole.stl"), layer, material, best[4], choices)
    fins, need, held, st, _ = best
    warnings, steps = [], 0
    if whole:
        model, fins, st, steps = whole
        need, held = _held(model, spec, fins)
        if not st.get("unserved") and not st.get("fullBare"):
            held = need                             # what is left bare are the steps, which bridge
        mesh = model
    cov = held / need if need else 1.0
    if need and cov < 0.9:
        warnings.append(f"Fins reach {cov:.0%} of the overhang; turn on slicer supports for the rest." if fins is not None
                        else "No fins fit under this overhang; use slicer supports.")
    if st.get("floating"):
        warnings.append("Part of this model starts in mid-air. Look at the preview before printing.")
    braces = int(st.get("swayBraces", 0))
    if choices.get("fin_braces") == "1" and not braces:
        warnings.append("No side of this part suits a brace.")
    count = 0 if fins is None else int(st.get("braces", 0) + st.get("props", 0)) or (0 if braces else 1)
    return {"mesh": mesh if fins is None else trimesh.util.concatenate([mesh, fins]), "part": mesh, "walls": fins,
            "fins": count, "braces": braces, "screw_holes": steps, "teeth": int(st.get("tines", 0)) + int(st.get("swayTines", 0)),
            "covered": round(cov, 3), "uncovered_mm2": round(need - held, 1), "engine": "printfins",
            "fin_volume_mm3": 0.0 if fins is None else round(abs(float(fins.volume)), 1), "foot": bool(st.get("padTriangles")), "warnings": warnings}


def _stepped(mesh, src: str, out: str, layer: float, material: str, mode: str, choices: dict):
    """(part with its sunk screw holes stepped, fins or None, stats, how many), or None when it has none."""
    try:
        st = _engine(src, out, layer, material, mode, choices, alone=False)
    except (RuntimeError, subprocess.TimeoutExpired):
        return None
    if not st.get("counterbores"):
        return None
    bodies = trimesh.load(out, force="mesh").split(only_watertight=True)
    if not len(bodies):
        return None
    part = max(bodies, key=lambda b: float(np.prod(b.extents)))
    if not part.is_watertight or not np.allclose(part.bounds, mesh.bounds, atol=0.02) or not 0.9 < part.volume / mesh.volume <= 1.0001:
        return None
    rest = [b for b in bodies if b is not part and len(b.faces) > 3 and abs(b.volume) > 1e-3]
    return part, trimesh.util.concatenate(rest) if rest else None, st, int(st["counterbores"])


def joined(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    """Bodies that touch or overlap made into one, so that a letter standing on a plate isn't taken for an overhang."""
    if got := _rust("joined", mesh):
        return _mesh(got[0]) if got[0] else mesh
    if mesh.body_count < 2:
        return mesh
    try:
        parts = _to_manifold(mesh).decompose()
        if any(p.volume() <= 0 for p in parts):                  # a hollow inside, not a part of its own
            return mesh
        one = _to_mesh(m3.Manifold.batch_boolean(parts, m3.OpType.Add))
    except ValueError:                                           # not a closed solid
        return mesh
    return one if len(one.faces) and one.is_watertight and np.allclose(one.bounds, mesh.bounds, atol=0.01) else mesh


def _lighter(mesh: trimesh.Trimesh, many: int = 100_000) -> trimesh.Trimesh:
    """A copy with fewer triangles for the engine to look at, at most a quarter of the fin gap away from the real shape."""
    if many == 100_000 and (got := _rust("lighter", mesh)):
        return _mesh(got[0]) if got[0] else mesh
    if len(mesh.faces) <= many:
        return mesh
    try:
        small = _to_mesh(_to_manifold(mesh).simplify(0.02 if len(mesh.faces) < 6 * many else 0.05))
    except (ValueError, AttributeError):                         # not a closed solid, or an older manifold3d
        return mesh
    return small if len(small.faces) else mesh


def _held(mesh, s: FinSpec, fins) -> tuple[float, float]:
    """Overhang area, and how much of it has a fin just below or a short bridge away."""
    tz = mesh.triangles[:, :, 2]
    ang = np.degrees(np.arcsin(np.clip(-mesh.face_normals[:, 2], 0, 1)))
    idx = np.flatnonzero((ang > s.limit_deg) & (tz.max(axis=1) > float(mesh.bounds[0][2]) + 0.6))
    if not len(idx):
        return 0.0, 0.0
    total = float(mesh.area_faces[idx].sum())
    if fins is None:
        return total, 0.0
    pts, _ = trimesh.sample.sample_surface(mesh.submesh([idx], append=True, repair=False), 1500, seed=0)
    _, dist, _ = trimesh.proximity.closest_point(fins, pts)
    return total, total * float(np.mean(dist <= 6.5))             # it spaces walls up to 12 mm apart


def overhang(mesh: trimesh.Trimesh) -> float:
    """How much of the part hangs too flat over the air to print, in mm²."""
    got = _rust("overhang", mesh)
    return got[0] if got else _held(mesh, FinSpec(), None)[0]


def add_fins(mesh: trimesh.Trimesh, spec: FinSpec | None = None) -> dict:
    """Return {mesh, fins, teeth, covered, uncovered_mm2, fin_volume_mm3, warnings}."""
    s = spec or FinSpec()
    lo, hi = mesh.bounds
    if abs(float(lo[2])) > 0.01:
        raise ValueError("put the model on the bed (z = 0) before adding fins")
    part = _to_manifold(mesh)
    # walls run along the shorter side, so each one is short and stiff
    along = 0 if (hi[0] - lo[0]) <= (hi[1] - lo[1]) else 1
    cross = 1 - along
    ts = np.arange(lo[along] + s.step / 2, hi[along], s.step)
    # evenly spaced, with one fin at each outer edge
    width = float(hi[cross] - lo[cross])
    if width < s.spacing:
        cs = np.array([(lo[cross] + hi[cross]) / 2])
    else:
        n = int(math.ceil((width - 2 * s.thick) / s.spacing)) + 1
        cs = np.linspace(lo[cross] + s.thick, hi[cross] - s.thick, max(2, n))

    bodies, teeth = [], []
    half = s.thick / 2
    for c in cs:
        zs, needs = [], []
        for off in (-half, 0.0, half):
            xy = np.empty((len(ts), 2))
            xy[:, along], xy[:, cross] = ts, c + off
            z, n = _bottoms(mesh, xy, s.limit_deg)
            zs.append(z)
            needs.append(n)
        ok = np.all(needs, axis=0)
        z = np.where(ok, np.min(np.where(np.isnan(zs), np.inf, zs), axis=0), np.nan)
        ok &= np.where(ok, z, 0) >= s.min_height
        for a, b in _runs(ok):
            # a jump in height is a different ledge: split there
            cuts = [a, *(a + 1 + np.flatnonzero(np.abs(np.diff(z[a:b])) > 2.0)), b]
            for i, j in zip(cuts, cuts[1:]):
                if ts[j - 1] - ts[i] < 2.0:
                    continue
                t, top = ts[i:j], z[i:j] - s.layer
                pts = [(t[0], 0.0), (t[-1], 0.0), *zip(t[::-1], top[::-1])]
                wall = m3.Manifold.extrude(m3.CrossSection([np.array(pts)]), s.thick)
                bodies.append(_place(wall, along, c - half))
                foot = m3.Manifold.cube([t[-1] - t[0] + s.foot, s.foot, s.foot_h])
                pos = [0.0, 0.0, 0.0]
                pos[along], pos[cross] = t[0] - s.foot / 2, c - s.foot / 2
                if along == 1:
                    foot = m3.Manifold.cube([s.foot, t[-1] - t[0] + s.foot, s.foot_h])
                bodies.append(foot.translate(pos))
                n = max(2, int(round((t[-1] - t[0]) / s.tooth_every)) + 1)
                for tc in np.linspace(t[0] + s.tooth, t[-1] - s.tooth, n):
                    zt = float(np.interp(tc, t, top))
                    # rooted 0.8 mm down in the fin, just kissing the part
                    size = [0.0, 0.0, 0.8 + s.layer + 0.06]
                    p = [0.0, 0.0, zt - 0.8]
                    size[along], size[cross] = s.tooth, s.thick
                    p[along], p[cross] = tc - s.tooth / 2, c - half
                    teeth.append((m3.Manifold.cube(size).translate(p), (tc, c)))

    warnings = []
    before = _need_area(mesh, s, None, along)
    if not bodies:
        return {"mesh": mesh, "fins": 0, "teeth": 0, "covered": 1.0 if before[0] == 0 else 0.0,
                "uncovered_mm2": round(before[0], 1), "fin_volume_mm3": 0.0, "warnings":
                ["No fins fit under this overhang; use slicer supports."] if before[0] > 0 else []}

    # carve sideways air around the part, leaving only the one-layer gap under it
    keep = m3.Manifold.batch_boolean(bodies, m3.OpType.Add)
    moat = [part.translate([dx * s.clearance, dy * s.clearance, 0])
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))]
    keep = keep - m3.Manifold.batch_boolean(moat + [part.translate([0, 0, -s.layer * 0.99])], m3.OpType.Add)
    # drop crumbs the carving left floating
    solid = [b for b in keep.decompose() if b.bounding_box()[2] < 0.01 and b.volume() > 1.0]
    tall = [b for b in solid if b.bounding_box()[5] > s.foot_h + 0.5]
    keep = m3.Manifold.batch_boolean(tall, m3.OpType.Add) if tall else m3.Manifold()
    good = [t for t, _ in teeth if (t ^ keep).volume() > 1e-3 and (t ^ part).volume() > 1e-4]
    whole = m3.Manifold.batch_boolean([part, keep, *good], m3.OpType.Add)
    loose = len(whole.decompose()) - len(part.decompose())
    if loose > 0:
        warnings.append(f"{loose} fin(s) stand free with no teeth touching the part.")
    out = _to_mesh(whole)
    need, held = _need_area(mesh, s, keep, along)
    cov = held / need if need else 1.0
    if cov < 0.9:
        warnings.append(f"Fins reach {cov:.0%} of the overhang; turn on slicer supports for the rest.")
    return {"mesh": out, "fins": len(tall), "teeth": len(good), "covered": round(cov, 3),
            "uncovered_mm2": round(need - held, 1), "fin_volume_mm3": round(keep.volume(), 1), "warnings": warnings}


def _place(wall: m3.Manifold, along: int, c0: float) -> m3.Manifold:
    """Stand an extruded (t, z) profile up along x or y with one face at c0."""
    if along == 0:   # (x, y, z) -> (x, z', y): rotate about x, thickness goes to -y
        return wall.rotate([90, 0, 0]).translate([0, c0 + _thickness(wall), 0])
    return wall.rotate([90, 0, 90]).translate([c0, 0, 0])


def _thickness(wall: m3.Manifold) -> float:
    return float(wall.bounding_box()[5])


def _need_area(mesh, s: FinSpec, fins: m3.Manifold | None, along: int):
    """(area needing support, area within bridging reach of a fin), sampled from ALL
    overhanging faces, including ones the bed cannot see."""
    tz = mesh.triangles[:, :, 2]
    ang = np.degrees(np.arcsin(np.clip(-mesh.face_normals[:, 2], 0, 1)))
    idx = np.flatnonzero((ang > s.limit_deg) & (tz.max(axis=1) > float(mesh.bounds[0][2]) + 0.6))
    if not len(idx):
        return 0.0, 0.0
    total = float(mesh.area_faces[idx].sum())
    if fins is None or fins.is_empty():
        return total, 0.0
    sub = mesh.submesh([idx], append=True, repair=False)
    pts, _ = trimesh.sample.sample_surface(sub, 1500, seed=0)
    fm = _to_mesh(fins)
    _, dist, _ = trimesh.proximity.closest_point(fm, pts)
    reach = s.spacing / 2 + s.clearance + 0.5
    return total, total * float(np.mean(dist <= reach))
