"""Mesh work every model goes through: load, make solid, check, draw."""
from __future__ import annotations

import os

import numpy as np
import trimesh

from .. import native, rust
from ..validate import heal, validate

EXTS = (".stl", ".3mf", ".obj", ".ply", ".glb")


def load(path: str) -> trimesh.Trimesh:
    if not path.lower().endswith(EXTS):
        raise ValueError(f"use one of {', '.join(EXTS)}")
    mesh = trimesh.load(path, force="mesh")
    if not isinstance(mesh, trimesh.Trimesh) or not len(mesh.faces):
        raise ValueError("no shape was found in that file")
    mesh = trimesh.Trimesh(mesh.vertices, mesh.faces)      # geometry only: drop textures
    if path.lower().endswith(".glb"):                      # glTF is Y-up, printing is Z-up
        mesh.apply_transform(trimesh.transformations.rotation_matrix(np.pi / 2, [1, 0, 0]))
    mesh.merge_vertices()
    return mesh


def _rust(name: str, *meshes, more=()):
    """What rust/shape makes of it, or None when this file has to do it."""
    if not (rust.on() and native.has(name)):
        return None
    return native.ask(name, *(x for m in meshes for x in _arrays(m)), *more)


def _arrays(mesh) -> tuple:
    return native.points(mesh.vertices), native.faces(mesh.faces)


def _mesh(made) -> trimesh.Trimesh:
    return trimesh.Trimesh(np.array(made[0], float), np.array(made[1], np.int64), process=False)


def on_bed(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    lo, hi = mesh.bounds
    mesh.apply_translation([-(lo[0] + hi[0]) / 2, -(lo[1] + hi[1]) / 2, -lo[2]])
    return mesh


def resize(mesh: trimesh.Trimesh, longest_mm: float) -> trimesh.Trimesh:
    if not 1 <= longest_mm <= 2000:
        raise ValueError("the longest side must be between 1 and 2000 mm")
    mesh.apply_scale(longest_mm / float(max(mesh.extents)))
    return mesh


def rebuild(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    """Finest grid that keeps the whole shape: a gap wider than a few cells lets the inside leak out."""
    if made := _rust("rebuild", mesh):
        return _mesh(made)
    for cells in (160, 96, 56, 32):
        out = _rebuild(mesh, cells)
        cell = max(mesh.extents) / cells
        # with less in it than a wall a quarter of a cell thick, the inside did leak out and only crumbs of the skin are left
        if out is not None and np.allclose(out.extents, mesh.extents, rtol=0.08, atol=3 * cell) and out.volume > 0.25 * mesh.area * cell:
            return out
    raise ValueError("that shape has gaps too big to close; it can't be made solid")


def _rebuild(mesh: trimesh.Trimesh, cells: int) -> trimesh.Trimesh | None:
    """Remake a broken surface as one closed solid (detail finer than a cell is lost).

    Marks the cells the surface touches, fills what they enclose, then draws a smooth skin
    round the result. AI-made meshes often have holes and overlapping shells no repair can fix.
    """
    import manifold3d as m3
    from scipy import ndimage
    pitch = float(max(mesh.extents)) / cells
    pad = 4
    lo = mesh.bounds[0] - pad * pitch
    shape = np.ceil(mesh.extents / pitch).astype(int) + 2 * pad + 1
    n = int(min(6_000_000, max(400_000, 12 * mesh.area / pitch ** 2)))
    pts, _ = trimesh.sample.sample_surface(mesh, n, seed=1)
    ijk = np.round((np.vstack([pts, mesh.vertices]) - lo) / pitch).astype(int)
    skin = np.zeros(shape, bool)
    skin[tuple(ijk.T)] = True
    skin = ndimage.binary_closing(skin, iterations=2)
    solid = ndimage.binary_fill_holes(skin)
    inner = ndimage.binary_erosion(solid)                  # the skin cells sit half outside the surface
    labels, k = ndimage.label(solid)
    if k > 1:                                              # drop floating crumbs
        sizes = np.bincount(labels.ravel())
        sizes[0] = 0
        keep = sizes >= 0.02 * sizes.max()
        solid, inner = keep[labels] & solid, keep[labels] & inner
    field = ndimage.gaussian_filter((solid.astype(np.float32) + inner) / 2, 0.8) - 0.5
    # sample at grid corners with trilinear weights; plain Python lists are quickest per point
    f, (nx, ny, nz) = field.ravel().tolist(), field.shape
    sy, sx = nz, ny * nz

    def sdf(x, y, z):
        i, j, l = int(x), int(y), int(z)
        if not (0 <= i < nx - 1 and 0 <= j < ny - 1 and 0 <= l < nz - 1):
            return -0.5
        u, v, w = x - i, y - j, z - l
        o = i * sx + j * sy + l
        a = f[o] * (1 - w) + f[o + 1] * w
        b = f[o + sy] * (1 - w) + f[o + sy + 1] * w
        c = f[o + sx] * (1 - w) + f[o + sx + 1] * w
        d = f[o + sx + sy] * (1 - w) + f[o + sx + sy + 1] * w
        return (a * (1 - v) + b * v) * (1 - u) + (c * (1 - v) + d * v) * u
    m = m3.Manifold.level_set(sdf, (0, 0, 0, nx - 1, ny - 1, nz - 1), 1.3).to_mesh()
    out = trimesh.Trimesh(np.asarray(m.vert_properties)[:, :3], np.asarray(m.tri_verts))
    if not len(out.faces):
        return None
    out.apply_scale(pitch)
    out.apply_translation(lo)
    return out


def _sound(mesh) -> bool:
    return bool(mesh.is_watertight and mesh.is_winding_consistent and mesh.volume > 0)


def _cap_holes(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    """Close every simple gap with a fan of triangles, leaving the rest of the surface untouched."""
    import networkx as nx
    edges = mesh.edges_sorted
    _, first, count = np.unique(edges, axis=0, return_index=True, return_counts=True)
    g = nx.Graph(edges[first[count == 1]].tolist())
    verts, faces = [mesh.vertices], [mesh.faces]
    n = len(mesh.vertices)
    for loop in nx.connected_components(g):
        sub = g.subgraph(loop)
        rings = nx.cycle_basis(sub)
        if sum(map(len, rings)) != sub.number_of_edges():        # tangled: leave it to the rebuild
            continue
        for ring in rings:                                       # gaps that touch at a corner are capped one by one
            verts.append(mesh.vertices[ring].mean(axis=0)[None])
            faces.append([[a, b, n] for a, b in zip(ring, ring[1:] + ring[:1])])
            n += 1
    out = trimesh.Trimesh(np.vstack(verts), np.vstack(faces), process=False)
    trimesh.repair.fix_normals(out, multibody=True)
    return out


def make_solid(mesh: trimesh.Trimesh) -> tuple[trimesh.Trimesh, str | None]:
    """Repair gently first; rebuild only when that isn't enough."""
    if made := _rust("make_solid", mesh):
        return (_mesh(made[0]) if made[0] else mesh), made[1]
    if _sound(mesh):
        return mesh, None
    fixed = _cap_holes(mesh)
    if not _sound(fixed):
        fixed = mesh.copy()
        try:
            heal(fixed)
        except Exception:
            fixed = mesh
    # a "repair" that threw most of the shape away is not a repair
    if _sound(fixed) and np.allclose(fixed.extents, mesh.extents, rtol=0.05) and len(fixed.faces) > len(mesh.faces) / 2:
        return fixed, "The surface had gaps, which were repaired."
    return rebuild(mesh), "The surface was too broken to repair, so it was rebuilt as one solid. Tiny details are softer."


def one_piece(mesh: trimesh.Trimesh) -> tuple[trimesh.Trimesh, str | None]:
    """AI-made models come as overlapping shells: fuse them, and drop loose crumbs."""
    if made := _rust("one_piece", mesh):
        return (_mesh(made[0]) if made[0] else mesh), made[1]
    parts = mesh.split(only_watertight=False)
    if len(parts) <= 1:
        return mesh, None
    parts = [p for p in parts if _sound(p)]
    if parts:
        try:
            parts = list(trimesh.boolean.union(parts).split(only_watertight=False))
        except Exception:
            parts = []
    if not parts:
        return rebuild(mesh), "The shape was in loose pieces, so it was rebuilt as one solid."
    parts.sort(key=lambda p: -abs(p.volume))
    big = [p for p in parts if abs(p.volume) > 0.01 * abs(parts[0].volume)]
    out = big[0] if len(big) == 1 else trimesh.util.concatenate(big)
    return out, f"{len(parts) - len(big)} loose crumbs were removed." if len(parts) > len(big) else None


def join(parts: list, pieces: int = 1) -> tuple[trimesh.Trimesh, str | None]:
    """What a modeling program left on its table, as one solid, or as separate ones when that is wanted."""
    if made := _rust("join_up", more=([_arrays(p) for p in parts],)):
        return _mesh(made[0]), made[1]
    solid = [make_solid(p) for p in parts]
    note = next((n for _, n in solid if n), None)
    parts = []
    for m, _ in solid:
        shells = m.split(only_watertight=False) if m.body_count > 1 else [m]
        parts += [m] if any(x.volume <= 0 for x in shells) else list(shells)             # an inside-out shell is a hollow: keep it
    if len(parts) > 1:
        try:
            joined = trimesh.boolean.union(parts)
        except Exception:
            joined = rebuild(trimesh.util.concatenate(parts))
        return joined, note
    return parts[0], note


def check(mesh: trimesh.Trimesh, bed, material: str = "PLA", pieces: int = 1) -> dict:
    r = validate(mesh.copy(), material=material.upper(), bed_mm=tuple(bed), do_repair=False, expected_components=pieces)
    k = r.metrics["kernel_metrics"]
    return {"ready": bool(r.print_ready), "problems": r.issues, "warnings": r.warnings, "tips": r.suggestions,
            "pieces": k["n_components"], "thinnest_wall_mm": k["wall_p05_mm"],
            "steepest_overhang_deg": k["steepest_overhang_deg"],
            "size_mm": [round(float(x), 1) for x in mesh.extents],
            "solid_weight_g": r.metrics["est_mass_g_solid"]}


VIEWS = {"front": (-90, 8), "right": (0, 8), "top": (-90, 89.9), "corner": (-55, 28)}


def _first_faces(mesh, toward, right, up, mid, k, px):
    """The face each pixel looks at, or -1; None without the fast ray library. ``k`` is for half this many pixels."""
    if type(mesh.ray).__module__ != "trimesh.ray.ray_pyembree":
        return None
    at = (np.arange(px) + 0.5 - px / 2) / (2 * k)
    x, y = np.meshgrid(at + mid[0], at[::-1] + mid[1])
    far = (mesh.vertices @ toward).max() + 1
    rays = x.reshape(-1, 1) * right + y.reshape(-1, 1) * up + far * toward
    return mesh.ray.intersects_first(rays, np.broadcast_to(-toward, rays.shape))


def draw(mesh: trimesh.Trimesh, view: str = "corner", px: int = 720):
    """Shaded picture with true hidden surfaces and no graphics card. Returns a PIL image."""
    from PIL import Image, ImageFilter
    if (rgb := _rust("picture", mesh, more=(*VIEWS[view], px))) is not None:
        return Image.fromarray(rgb.reshape(px, px, 3))
    a, e = np.radians(VIEWS[view])
    toward = np.array([np.cos(e) * np.cos(a), np.cos(e) * np.sin(a), np.sin(e)])
    right = np.array([-np.sin(a), np.cos(a), 0.0])
    up = np.cross(toward, right)
    basis = np.column_stack([right, up])
    v = mesh.vertices @ basis
    mid, span = (v.min(0) + v.max(0)) / 2, max(np.ptp(v, axis=0).max(), 1e-6)
    k = 0.86 * px / span
    light = right * -0.35 + up * 0.55 + toward * 0.76
    light /= np.linalg.norm(light)
    if (seen := _first_faces(mesh, toward, right, up, mid, k, 2 * px)) is not None:
        img = np.full((4 * px * px, 3), 255, np.uint8)
        hit = seen >= 0
        shade = 0.3 + 0.7 * np.clip(mesh.face_normals[seen[hit]] @ light, 0, 1)
        img[hit] = (np.array([120, 170, 235]) * shade[:, None]).astype(np.uint8)
        return Image.fromarray(img.reshape(2 * px, 2 * px, 3)).reduce(2)
    # spread the points by how big each face LOOKS from here, so every pixel gets its share
    facing = mesh.area_faces * np.clip(mesh.face_normals @ toward, 0, None)
    pts, face = trimesh.sample.sample_surface(mesh, 5 * px * px, face_weight=facing, seed=1)
    n = mesh.face_normals[face]
    xy = np.clip(((pts @ basis - mid) * k + px / 2).astype(int), 0, px - 1)
    order = np.argsort(pts @ toward)
    shade = 0.3 + 0.7 * np.clip(n @ light, 0, 1)
    img = np.full((px, px, 3), 255, np.uint8)
    img[px - 1 - xy[order, 1], xy[order, 0]] = (np.array([120, 170, 235]) * shade[order, None]).astype(np.uint8)
    return Image.fromarray(img).filter(ImageFilter.MedianFilter(5))


def sheet(mesh: trimesh.Trimesh, px: int = 480):
    """Four labeled views in one picture, for Claude to look at."""
    from PIL import Image, ImageDraw
    out = Image.new("RGB", (px * 2, px * 2), "white")
    x, y, z = mesh.extents
    size = {"front": f"front  {x:.0f} wide x {z:.0f} tall mm", "right": f"right side  {y:.0f} deep mm",
            "top": f"top  {x:.0f} x {y:.0f} mm", "corner": "corner"}
    d = ImageDraw.Draw(out)
    for i, view in enumerate(VIEWS):
        at = (px * (i % 2), px * (i // 2))
        out.paste(draw(mesh, view, px), at)
        d.text((at[0] + 8, at[1] + 6), size[view], fill="black")
    d.line([(px, 0), (px, 2 * px)], fill="#ccc")
    d.line([(0, px), (2 * px, px)], fill="#ccc")
    return out


def save(mesh: trimesh.Trimesh, folder: str) -> None:
    os.makedirs(folder, exist_ok=True)
    mesh.export(os.path.join(folder, "model.stl"))
    glb = mesh.copy()                                      # hand viewers a normal Y-up GLB
    glb.apply_transform(trimesh.transformations.rotation_matrix(-np.pi / 2, [1, 0, 0]))
    glb.export(os.path.join(folder, "model.glb"))
    draw(mesh).save(os.path.join(folder, "preview.png"))
    sheet(mesh).save(os.path.join(folder, "views.png"))
