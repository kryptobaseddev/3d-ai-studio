"""Reading sizes off a finished shape, so a plain 3D file can be built again as one with settings."""
from __future__ import annotations

import json

import numpy as np
import trimesh
from shapely.geometry import LineString

from .. import native, rust

MOST = 400_000
BEND = np.radians(31)                # sharper than this between two faces is an edge, not a curve
OFF = 0.137                          # moves the borders between groups off the round numbers people use, so noise can't tear a face in two
AXES = {"x": np.array([1.0, 0, 0]), "y": np.array([0, 1.0, 0]), "z": np.array([0, 0, 1.0])}


def _r(v, n=2):
    return [round(float(x), n) + 0.0 for x in np.atleast_1d(v)]


def _way(n) -> str | list:
    for k, a in AXES.items():
        d = float(n @ a)
        if abs(d) > 0.9995:
            return ("+" if d > 0 else "-") + k
    return _r(n, 3)


def sizes(mesh: trimesh.Trimesh, at: float | None = None) -> dict:
    """What a person with calipers would write down. Heights are above the bed. (Rust twin: rust/shape, as for all of this file.)"""
    if rust.on() and native.has("measure") and (r := native.ask("measure", native.points(mesh.vertices), native.faces(mesh.faces), at)):
        return json.loads(r)
    if len(mesh.faces) > MOST:
        raise ValueError("that model has too much detail to measure this way")
    lo, hi = mesh.bounds
    out = {"box_mm": {"x": _r([lo[0], hi[0]]), "y": _r([lo[1], hi[1]]), "z": _r([lo[2], hi[2]])}, "volume_mm3": round(float(abs(mesh.volume)), 1)}
    flat, flat_faces = _flats(mesh)
    round_ = _rounds(mesh, flat_faces)
    covered = float(mesh.area_faces[flat_faces].sum() + sum(r.pop("_area") for r in round_)) / float(mesh.area)
    out |= {"rebuild": suits(covered), "flat_faces": flat, "round": round_, "described": f"{covered:.0%} of the surface is flat or round"}
    z = float(lo[2] + (hi[2] - lo[2]) / 2 if at is None else at)
    out["outline"] = {"z": round(z, 2), "loops": _outline(mesh, z)}
    return out


def suits(covered: float) -> dict:
    """Whether a plain shape can become one with settings, said plainly. ``covered`` is the share that is flat or round."""
    fit = "good" if covered >= 0.85 else "fair" if covered >= 0.6 else "poor"
    return {"fit": fit, "percent": round(100 * covered), "says": {
        "good": "This should rebuild well: it is almost all flat faces and round holes or corners.",
        "fair": "This can be rebuilt, but the curved parts will be simplified.",
        "poor": "This won't rebuild well. It is mostly free curves, so a copy would lose its shape."}[fit]}


def _flats(mesh) -> tuple[list[dict], np.ndarray]:
    """Faces in one plane, joined up, biggest first."""
    n = mesh.face_normals
    d = np.einsum("ij,ij->i", mesh.triangles_center, n)
    key = np.round(np.column_stack([n * 500, d * 50]) + OFF).astype(np.int64)
    _, group = np.unique(key, axis=0, return_inverse=True)
    group = group.ravel()
    area = np.bincount(group, mesh.area_faces)
    # a strip of a round wall is flat too, but its neighbors round the bend are about as big; a real face stands out
    soft = (mesh.face_adjacency_angles > 1e-3) & (mesh.face_adjacency_angles < BEND)
    pair = group[mesh.face_adjacency[soft]]
    beside = np.zeros(len(area))
    np.maximum.at(beside, pair[:, 0], area[pair[:, 1]])
    np.maximum.at(beside, pair[:, 1], area[pair[:, 0]])
    good = (area >= max(1.0, 0.002 * float(mesh.area))) & (area > 3 * beside)
    rows = []
    for g in np.argsort(-np.round(area, 4), kind="stable"):
        if not good[g] or len(rows) == 24:
            continue
        f = np.flatnonzero(group == g)
        v = mesh.vertices[np.unique(mesh.faces[f])]
        rows.append({"faces": _way(n[f[0]]), "at_mm": round(float(np.median(d[f])), 2) + 0.0, "area_mm2": round(float(area[g]), 1),
                     "from": _r(v.min(0)), "to": _r(v.max(0))})
    return rows, np.flatnonzero(good[group])


def _rounds(mesh, flat_faces) -> list[dict]:
    """Holes, posts and rounded corners."""
    skip = np.zeros(len(mesh.faces), bool)
    skip[flat_faces] = True
    adj, ang = mesh.face_adjacency, mesh.face_adjacency_angles
    keep = (ang < BEND) & ~skip[adj].any(1)
    nodes = np.flatnonzero(~skip)
    if not len(nodes) or not keep.any():
        return []
    out = []
    for f in sorted((np.sort(f) for f in trimesh.graph.connected_components(adj[keep], nodes=nodes, min_len=4)), key=lambda f: f[0]):
        n, w = mesh.face_normals[f], mesh.area_faces[f]
        val, vec = np.linalg.eigh((n * w[:, None]).T @ n / w.sum())
        axis = vec[:, 0]
        if val[0] > 1e-3 or val[1] < 1e-3:                    # not one round wall
            continue
        axis = axis * np.sign(axis[np.argmax(np.round(abs(axis), 6))])
        e1 = np.cross(axis, AXES["x"] if abs(axis[0]) < 0.9 else AXES["y"])
        e1 /= np.linalg.norm(e1)
        e2 = np.cross(axis, e1)
        v = mesh.vertices[np.unique(mesh.faces[f])]
        xy = np.column_stack([v @ e1, v @ e2])
        (a, b, c), *_ = np.linalg.lstsq(np.column_stack([2 * xy, np.ones(len(xy))]), (xy ** 2).sum(1), rcond=None)
        r = float(np.sqrt(max(c + a * a + b * b, 0)))
        off = np.abs(np.linalg.norm(xy - [a, b], axis=1) - r)
        if r < 0.2 or r > 5 * max(mesh.extents) or off.max() > max(0.05, 0.03 * r):
            continue
        ctr = mesh.triangles_center[f]
        inward = float((((ctr @ e1 - a) * (n @ e1) + (ctr @ e2 - b) * (n @ e2)) * w).sum()) < 0
        t = np.sort(np.arctan2(ctr @ e2 - b, ctr @ e1 - a))
        gap = max(float(np.diff(t).max(initial=0)), float(t[0] + 2 * np.pi - t[-1]))
        turn = 360 if gap < np.radians(50) else round(360 - np.degrees(gap))
        along = v @ axis
        mid = a * e1 + b * e2
        out.append({"kind": ("hole" if inward else "post") if turn == 360 else ("inside corner" if inward else "rounded corner"),
                    "diameter_mm": round(2 * r, 2), "axis": _way(axis) if isinstance(_way(axis), list) else _way(axis)[1:],
                    "center": _r(mid + axis * along.mean()), "from_mm": round(float(along.min()), 2) + 0.0, "to_mm": round(float(along.max()), 2) + 0.0,
                    **({"degrees": turn} if turn != 360 else {}), "_area": float(w.sum())})
    out.sort(key=lambda r: (r["kind"] not in ("hole", "post"), -r["diameter_mm"]))
    return out[:40]


def _outline(mesh, z: float) -> list[dict]:
    cut = mesh.section(plane_origin=[0, 0, z], plane_normal=[0, 0, 1])
    if cut is None:
        return []
    rows = []
    for p in sorted(cut.discrete, key=lambda p: -len(p))[:12]:
        xy = p[:, :2]
        line = LineString(xy).simplify(max(mesh.extents) / 400)
        pts = np.asarray(line.coords)
        if len(pts) > 40:
            pts = np.asarray(LineString(xy).simplify(max(mesh.extents) / 80).coords)[:60]
        rows.append({"points": [_r(q) for q in pts]})
    return rows


def compare(was: trimesh.Trimesh, now: trimesh.Trimesh) -> dict:
    """Both stand on the bed, centered, as every version does."""
    if rust.on() and native.has("compare") and (r := native.ask("compare", *(f(x) for m in (was, now) for f, x in ((native.points, m.vertices), (native.faces, m.faces))))):
        return json.loads(r)
    from ..tools import shapes as S
    a, b = S.solid_from(was.vertices, was.faces), S.solid_from(now.vertices, now.faces)
    both = (a ^ b).volume()
    missing, extra = a - b, b - a
    share = both / max(a.volume() + b.volume() - both, 1e-9)
    out = {"match_percent": round(100 * share, 1), "size_before_mm": _r(was.extents), "size_now_mm": _r(now.extents)}
    for word, s in (("missing", missing), ("extra", extra)):
        spots = sorted((p for p in s.decompose()), key=lambda p: (-round(p.volume(), 1), _r(p.bounding_box()[:2])))
        out[word] = [{"volume_mm3": round(p.volume(), 1), "from": _r(p.bounding_box()[:3]), "to": _r(p.bounding_box()[3:])}
                     for p in spots[:5] if p.volume() > 0.0005 * a.volume()]
    return out
