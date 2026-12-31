"""Pick the print direction.

A printed part is weakest where layers are pulled apart, so a pull should run ALONG
the layers: |pull . up| near 0. This is a ranking heuristic, not a stress simulation.
"""
from __future__ import annotations

import math

import numpy as np
import trimesh

from .. import native, rust
from ..validate import _overhang_analysis


def _candidates(mesh: trimesh.Trimesh, limit: int = 18, most: int = 60) -> list[np.ndarray]:
    """'Down' directions worth trying: the six axes plus the largest hull flats."""
    dirs = [np.array(v, float) for v in
            ((0, 0, -1), (0, 0, 1), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0))]
    hull = mesh.convex_hull
    groups: dict[tuple, np.ndarray] = {}
    for n, a in zip(hull.face_normals, hull.area_faces):
        key = tuple(np.round(n, 2))
        groups[key] = groups.get(key, 0.0) + np.array([*(n * a), a])
    flats = sorted(groups.values(), key=lambda g: -g[3])
    # those as large as the last one get their turn too, or chance would decide
    least = flats[limit - 1][3] * (1 - 1e-6) if len(flats) >= limit else 0.0
    for *v, _ in [g for g in flats if g[3] >= least][:most]:
        # the flat's own direction: a rounded one would leave a long part a hair off the plate
        v = np.array(v)
        v /= np.linalg.norm(v) or 1.0
        if all(float(v @ d) < 0.995 for d in dirs):
            dirs.append(v)
    return dirs


def guess_pull(mesh: trimesh.Trimesh) -> np.ndarray | None:
    """Long thin parts nearly always fail by snapping across their length."""
    ext, frame = mesh.bounding_box_oriented.primitive.extents, mesh.bounding_box_oriented.primitive.transform
    order = np.argsort(ext)
    if ext[order[2]] < 1.6 * ext[order[1]]:
        return None
    return np.asarray(frame)[:3, order[2]]


def _measure(mesh: trimesh.Trimesh, turns: list[np.ndarray], limit_deg: float):
    """For each turn: (move onto the middle of the plate, size, overhang area, area on the plate)."""
    fast = native.call("score_turns", native.points(mesh.vertices), native.faces(mesh.faces), native.points(mesh.face_normals),
                       native.points(mesh.area_faces), [T[:3, :3].tolist() for T in turns], float(limit_deg))
    if fast is not None:
        for lo, hi, over, contact in fast:
            shift = np.eye(4)
            shift[:3, 3] = [-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2]]
            yield shift, np.subtract(hi, lo), round(over, 1), contact
        return
    for T in turns:
        m = mesh.copy()
        m.apply_transform(T)
        shift = np.eye(4)
        lo, hi = m.bounds
        shift[:3, 3] = [-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2]]
        m.apply_transform(shift)
        flat = (m.triangles[:, :, 2].max(axis=1) < 0.05)
        yield shift, m.extents, _overhang_analysis(m, limit_deg)["overhang_area_mm2"], float(m.area_faces[flat].sum())


def choose(mesh: trimesh.Trimesh, bed=(256, 256, 256), pull=None, goal: str = "everyday",
           limit_deg: float = 50.0) -> dict:
    """Return {transform, pull, pull_source, score terms, candidates}. Never mutates the mesh."""
    if rust.on() and native.has("choose"):
        if pull is not None and np.shape(pull) != (3,):
            raise ValueError("pull must be a non-zero [x, y, z] direction")
        got = native.ask("choose", native.points(mesh.vertices), native.faces(mesh.faces), [float(x) for x in bed],
                         None if pull is None else [float(x) for x in pull], goal, float(limit_deg))
        if got:
            best, before, tried, way, source = got
            for r in (best, before):
                r["transform"] = np.array(r["transform"])
            return {**best, "pull": None if way is None else [round(x, 3) for x in way], "pull_source": source, "before": before, "tried": tried}
    source = "you said" if pull is not None else "guessed from the shape"
    if pull is None:
        pull = guess_pull(mesh)
        if pull is None:
            source = "none"
    else:
        pull = np.asarray(pull, float)
        norm = float(np.linalg.norm(pull))
        if pull.shape != (3,) or not math.isfinite(norm) or norm < 1e-9:
            raise ValueError("pull must be a non-zero [x, y, z] direction")
        pull = pull / norm
    w_strength = {"strong": 6.0, "everyday": 2.0}.get(goal, 1.0) if pull is not None else 0.0
    if source == "you said":
        w_strength = max(w_strength, 4.0)
    area = float(mesh.area) or 1.0
    diag = float(np.linalg.norm(mesh.extents)) or 1.0
    rows = []
    turns = [trimesh.geometry.align_vectors(down, [0, 0, -1]) if i else np.eye(4)
             for i, down in enumerate(_candidates(mesh))]
    for i, (T, (shift, e, over, contact)) in enumerate(zip(turns, _measure(mesh, turns, limit_deg))):
        fits = bool(e[2] <= bed[2] and ((e[0] <= bed[0] and e[1] <= bed[1]) or (e[1] <= bed[0] and e[0] <= bed[1])))
        across = abs(float((T[:3, :3] @ pull)[2])) if pull is not None else 0.0
        # tall on a small footprint wobbles and gets knocked over
        tippy = min(1.0, float(e[2]) / (4.0 * math.sqrt(contact) + 1e-6)) if contact > 1 else 1.0
        score = 8.0 * over / area + w_strength * across ** 2 + 0.8 * tippy + 0.5 * float(e[2]) / diag
        rows.append({"score": round(score, 4), "transform": shift @ T, "fits": fits,
                     "overhang_mm2": round(float(over), 1), "contact_mm2": round(contact, 1),
                     "height_mm": round(float(e[2]), 1), "across_layers": round(across, 3), "as_is": i == 0})
    feasible = [r for r in rows if r["fits"]]
    if not feasible:
        raise ValueError("the part is too big for this printer in every direction tried")
    best = min(feasible, key=lambda r: (r["score"], not r["as_is"]))
    return {**best, "pull": None if pull is None else [round(float(x), 3) for x in pull],
            "pull_source": source, "before": rows[0], "tried": len(rows)}
