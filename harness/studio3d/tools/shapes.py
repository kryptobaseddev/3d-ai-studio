"""Geometry helpers on the manifold3d kernel. Millimetres, Z up. Solids sit on z=0 unless said otherwise."""
from __future__ import annotations

import functools
import math
import os
import re
import unicodedata

import manifold3d as m3
import numpy as np
import trimesh

from .. import native

M, C = m3.Manifold, m3.CrossSection
SEG = 96


# ---------------------------------------------------------------- small utilities

def plain(v: float) -> str:
    return f"{v:g}" if abs(v) < 1e6 else f"{v:.0f}"


def numbers(v, label="Sizes", lo=None, hi=None, most=60) -> list[float]:
    text_ = ",".join(str(x) for x in v) if isinstance(v, (list, tuple)) else str(v or "")
    raw = [x for x in re.split(r"[,;\s]+", text_) if x]
    try:
        out = [float(x) for x in raw]
    except (TypeError, ValueError):
        raise ValueError(f"{label}: write numbers with commas between them, like 20, 30, 40") from None
    if len(out) > most:
        raise ValueError(f"{label}: use at most {most} numbers")
    if any(not math.isfinite(x) or (lo is not None and x < lo) or (hi is not None and x > hi) for x in out):
        raise ValueError(f"{label}: each number must be from {lo:g} to {plain(hi)}")
    return out


def fits(size, bed) -> bool:
    x, y, z = size
    return z <= bed[2] and ((x <= bed[0] and y <= bed[1]) or (y <= bed[0] and x <= bed[1]))


def to_trimesh(s: M) -> trimesh.Trimesh:
    k = s.to_mesh64()
    return trimesh.Trimesh(np.asarray(k.vert_properties)[:, :3], np.asarray(k.tri_verts), process=False)


def solid_from(verts, faces) -> M:
    """Watertight arrays -> solid, whichever way the triangles were wound."""
    v, f = np.asarray(verts, np.float64), np.asarray(faces, np.uint64)
    t = v[f.astype(np.int64)]
    if np.einsum("ij,ij->i", t[:, 0], np.cross(t[:, 1], t[:, 2])).sum() < 0:
        f = f[:, ::-1]
    try:
        s = M(m3.Mesh64(vert_properties=np.ascontiguousarray(v), tri_verts=np.ascontiguousarray(f)))
    except Exception as e:
        raise ValueError(f"the surface is not closed ({e})") from None
    if s.is_empty():
        raise ValueError("the surface is not closed")
    return s


def join(*items):
    flat = []
    for i in items:
        flat.extend(i) if isinstance(i, (list, tuple)) else flat.append(i)
    flat = [f for f in flat if f is not None and not f.is_empty()]
    if not flat:
        return M()
    return type(flat[0]).batch_boolean(flat, m3.OpType.Add)


def size(s) -> tuple:
    b = s.bounding_box() if isinstance(s, M) else s.bounds()
    n = len(b) // 2
    return tuple(b[n + i] - b[i] for i in range(n))


def center(s):
    """Center on X and Y, bottom on z=0 (solids) or center on the origin (2D)."""
    b = s.bounding_box() if isinstance(s, M) else s.bounds()
    if isinstance(s, M):
        return s.translate((-(b[0] + b[3]) / 2, -(b[1] + b[4]) / 2, -b[2]))
    return s.translate((-(b[0] + b[2]) / 2, -(b[1] + b[3]) / 2))


# ---------------------------------------------------------------- 2D

def circle(d, seg=SEG) -> C:
    return C.circle(d / 2, seg)


def rect(w, h, r=0.0) -> C:
    r = min(r, w / 2 - 0.01, h / 2 - 0.01)
    if r <= 0.01:
        return C.square((w, h), True)
    c = C.circle(r, 48)
    return C.batch_hull([c.translate((x * (w / 2 - r), y * (h / 2 - r))) for x in (-1, 1) for y in (-1, 1)])


def poly(pts) -> C:
    return C.even_odd([np.asarray(pts, float)])


def fit(c: C, w, h=None, stretch=False) -> C:
    """Scale to fill w x h, keeping proportions unless told to stretch."""
    c = center(c)
    x, y = size(c)
    if stretch and h:
        return c.scale((w / x, h / y))
    k = min(w / x, (h or 1e9) / y)
    return c.scale((k, k))


def grow(c: C, by: float) -> C:
    return c.offset(by, m3.JoinType.Round, 2.0, 48)


def fill(c: C) -> C:
    """Drop the holes."""
    return C.batch_boolean([p for p in (C.non_zero([q]) + C.non_zero([q[::-1]]) for q in c.to_polygons())
                            if not p.is_empty()], m3.OpType.Add)


def _star(n, inner):
    a = np.arange(2 * n) * math.pi / n + math.pi / 2
    r = np.where(np.arange(2 * n) % 2, inner, 1.0)
    return poly(np.column_stack([r * np.cos(a), r * np.sin(a)]))


def _heart():
    t = np.linspace(0, 2 * math.pi, 120, endpoint=False)
    return poly(np.column_stack([16 * np.sin(t) ** 3,
                                 13 * np.cos(t) - 5 * np.cos(2 * t) - 2 * np.cos(3 * t) - np.cos(4 * t)]))


def _ngon(n, turn=0.0):
    a = np.arange(n) * 2 * math.pi / n + turn
    return poly(np.column_stack([np.cos(a), np.sin(a)]))


def _flower(n, depth):
    t = np.linspace(0, 2 * math.pi, 40 * n, endpoint=False)
    r = 1 + depth * np.cos(n * t)
    return poly(np.column_stack([r * np.cos(t), r * np.sin(t)]))


def _tree():
    p = [(0.09, 0), (0.09, .14), (.5, .14), (.27, .42), (.4, .42), (.19, .7), (.28, .7), (0, 1)]
    return grow(poly(p + [(-x, y) for x, y in p[::-1][1:]]), 0.015)


def _stocking():
    return grow(join(rect(.42, .16, .05).translate((0, .92)), rect(.34, .8).translate((0, .5)),
                     C.batch_hull([circle(.34).translate((0, .17)), circle(.3).translate((-.36, .15))])), 0.005)


def _sweater():
    p = [(.30, 0), (.30, .55), (.55, .22), (.72, .34), (.42, .90), (.14, 1.0), (0, .93)]
    return grow(poly(p + [(-x, y) for x, y in p[::-1][1:]]), 0.03)


def _gingerbread():
    limbs = [C.batch_hull([circle(.24).translate(a), circle(.24).translate(b)]) for a, b in
             (((0, .52), (-.36, .60)), ((0, .52), (.36, .60)), ((0, .4), (-.2, .12)), ((0, .4), (.2, .12)))]
    return join(circle(.46).translate((0, .88)), circle(.36).translate((0, .45)), *limbs)


def _cloud():
    return join(*[circle(d).translate((x, y)) for d, x, y in
                  ((.5, -.42, 0), (.7, -.1, .12), (.56, .28, .06), (.4, .55, -.03))], rect(1.0, .3, .14).translate((.05, -.11)))


def _bone():
    return join(rect(1.0, .3), *[circle(.34).translate((x, y)) for x in (-.5, .5) for y in (-.14, .14)])


def _cat():
    ear = [(-.46, .15), (-.42, .62), (-.08, .42)]
    return join(circle(1).scale((1, .86)), poly(ear), poly([(-x, y) for x, y in ear]))


def _bear():
    return join(circle(1), circle(.42).translate((-.38, .40)), circle(.42).translate((.38, .40)))


def _shield():
    t = np.linspace(0, 1, 24)
    side = np.column_stack([.5 * np.cos(t * math.pi / 2) ** .8, -.62 * np.sin(t * math.pi / 2)])
    return poly(np.vstack([[(-.5, .5), (.5, .5)], side, (side * (-1, 1))[::-1]]))


def _drop():
    t = np.linspace(0, 2 * math.pi, 90, endpoint=False)
    return poly(np.column_stack([.5 * np.sin(t) * np.sin(t / 2) ** 1.4, .72 * np.cos(t)]))


def _leaf():
    t = np.linspace(-1, 1, 50)
    y = .42 * (1 - t ** 2) ** .8 * (1 - .25 * t)
    return poly(np.vstack([np.column_stack([y, t]), np.column_stack([-y, t])[::-1]]))


def _fish():
    return join(circle(1).scale((1, .6)), poly([(.38, 0), (.78, .3), (.7, 0), (.78, -.3)]))


def _wine():
    return join(_drop().scale((1, -.55)).translate((0, .55)) ^ rect(2, .75).translate((0, .5)), rect(.09, .8).translate((0, .02)),
                rect(.5, .08, .04).translate((0, -.4)))


def _martini():
    return join(poly([(-.5, .6), (.5, .6), (.045, .05), (.045, -.4), (-.045, -.4), (-.045, .05)]), rect(.5, .08, .04).translate((0, -.4)))


def _house():
    return poly([(-.5, -.5), (.5, -.5), (.5, .15), (0, .62), (-.5, .15)])


def _paw():
    return join(circle(.66).scale((1.05, .86)).translate((0, -.18)), *[circle(.27).scale((.85, 1.15)).translate(p) for p in
                ((-.42, .15), (-.16, .4), (.16, .4), (.42, .15))])


def _mitten():
    return join(rect(.5, .85, .24).translate((0, .1)), C.batch_hull([circle(.2).translate((.2, -.15)), circle(.2).translate((.42, .14))]),
                rect(.56, .2, .05).translate((0, -.4)))


SHAPES = {
    "circle": lambda: circle(1), "square": lambda: rect(1, 1), "rounded": lambda: rect(1, 1, .14), "heart": _heart,
    "star": lambda: grow(_star(5, .48), .04), "hexagon": lambda: _ngon(6), "octagon": lambda: _ngon(8, math.pi / 8),
    "flower": lambda: _flower(8, .1), "scallop": lambda: _flower(18, .035), "shield": _shield, "cloud": _cloud,
    "tree": _tree, "stocking": _stocking, "sweater": _sweater, "mitten": _mitten, "gingerbread": _gingerbread,
    "bone": _bone, "paw": _paw, "cat": _cat, "bear": _bear, "drop": _drop, "leaf": _leaf, "fish": _fish,
    "house": _house, "wine_glass": _wine, "martini_glass": _martini,
}


def shape(kind: str, w: float, h: float | None = None, stretch=None) -> C:
    if stretch is None:
        stretch = kind in ("circle", "square", "rounded", "scallop") and h is not None
    if kind == "rounded" and h:
        return rect(w, h, min(w, h) * .14)
    return fit(SHAPES[kind](), w, h or w, stretch)


# ---------------------------------------------------------------- text

# Each is data/fonts/<id>.ttf, shipped so that a design looks the same on every computer. Licenses are beside them.
FONT_CHOICES = [
    ("bold", "Bold"), ("rounded", "Rounded"), ("script", "Handwritten"), ("serif", "Classic"), ("chunky", "Chunky"), ("plain", "Plain"),
    ("typewriter", "Typewriter"), ("bubble", "Bubble"), ("chewy", "Chewy"), ("comic", "Comic"), ("retro", "Retro"), ("groovy", "Groovy"),
    ("poster", "Poster"), ("elegant", "Elegant"), ("fancy", "Fancy"), ("roman", "Roman"), ("brush", "Brush"), ("marker", "Marker"),
    ("space", "Space"), ("pixel", "Pixel"), ("army", "Army"), ("stencil", "Stencil"), ("western", "Western"), ("spooky", "Spooky"),
    ("gothic", "Gothic")]
FONTS = {k for k, _ in FONT_CHOICES}
DATA = os.path.join(os.path.dirname(__file__), "data")


def font_file(kind: str) -> str:
    if kind not in FONTS:
        raise ValueError(f"unknown lettering {kind!r}")
    return os.path.join(DATA, "fonts", f"{kind}.ttf")


@functools.lru_cache(maxsize=32)
def _font(kind: str):
    from matplotlib import font_manager as fm
    return fm.FontProperties(fname=font_file(kind))


@functools.lru_cache(maxsize=32)
def _letters(kind: str) -> frozenset:
    from matplotlib import font_manager as fm
    return frozenset(fm.get_font(font_file(kind)).get_charmap())


def _line(s: str, font: str) -> C:
    from matplotlib.textpath import TextPath
    # matplotlib would draw a box from another font instead
    if any(ord(c) not in _letters(font) for c in unicodedata.normalize("NFC", s)):
        raise ValueError(f"the {font} lettering has no shape for some characters in {s!r}; leave out emoji or try another style")
    # "$" would switch matplotlib to maths layout
    path = TextPath((0, 0), s.replace("$", r"\$"), size=100, prop=_font(font))
    path.should_simplify = False
    polys = [q[:-1] for q in path.to_polygons() if len(q) > 3]
    return C.non_zero(polys) if polys else C()


@functools.lru_cache(maxsize=32)
def _cap(font: str) -> float:
    b = _line("H", font).bounds()
    return b[3] - b[1]


def text(s: str, height: float, font: str = "bold", spacing: float = 1.45, max_w: float | None = None,
         max_h: float | None = None, align: str = "center") -> C:
    """Lettering with capitals ``height`` tall, shrunk to fit max_w x max_h. Several lines allowed. Centered."""
    lines = [x.strip() for x in s.replace("\\n", "\n").replace("|", "\n").split("\n")]
    out = []
    for i, ln in enumerate(lines):
        if not ln:
            continue
        c = _line(ln, font)
        if c.is_empty():
            continue
        b = c.bounds()
        dx = -(b[0] + b[2]) / 2 if align == "center" else -b[0]
        out.append(c.translate((dx, -i * spacing * _cap(font))))
    if not out:
        raise ValueError("type some letters or numbers first")
    k = height / _cap(font)
    c = center(join(out).scale((k, k)))
    w, h = size(c)
    f = min(1.0, (max_w or 1e9) / w, (max_h or 1e9) / h)
    return c.scale((f, f)).simplify(0.01) if f < 1 else c.simplify(0.01)


# ---------------------------------------------------------------- 3D

def ext(c: C, h: float, z: float = 0.0) -> M:
    if c.is_empty() or h <= 0:
        return M()
    s = M.extrude(c, h)
    return s.translate((0, 0, z)) if z else s


def box(w, d, h, r=0.0, z=0.0) -> M:
    return ext(rect(w, d, r), h, z)


def cyl(d, h, d2=None, z=0.0, seg=SEG) -> M:
    s = M.cylinder(h, d / 2, (d if d2 is None else d2) / 2, seg)
    return s.translate((0, 0, z)) if z else s


def ball(d, seg=64) -> M:
    return M.sphere(d / 2, seg)


def soft(c: C, h: float, edge: float, bottom: bool = False, layer: float = 0.2) -> M:
    """Extrusion with a rounded top edge (and bottom edge if asked), stepped finer than a print layer."""
    edge = min(edge, h * (0.5 if bottom else 0.95))
    n = max(3, int(edge / layer * 1.5))
    zs = np.linspace(0, edge, n + 1)
    slabs = [ext(c, h - edge * (2 if bottom else 1) + 0.001, edge if bottom else 0)]
    for z0, z1 in zip(zs[:-1], zs[1:]):
        inset = edge - math.sqrt(max(edge ** 2 - ((z0 + z1) / 2) ** 2, 0))
        k = grow(c, -inset)
        if k.is_empty():
            break
        slabs.append(ext(k, z1 - z0 + 0.001, h - edge + z0))
        if bottom:
            slabs.append(ext(k, z1 - z0 + 0.001, edge - z1))
    return join(slabs)


def ring(outer: float, inner: float, h: float) -> M:
    return ext(circle(outer) - circle(inner), h)


def bore(d: float, length: float, axis: str = "x") -> M:
    """Sideways hole with a pointed roof, so it prints without support. Centered on the origin."""
    r = d / 2
    c = join(circle(d, 48), poly([(-r * .7071, r * .7071), (r * .7071, r * .7071), (0, r * 1.4142)]))
    s = ext(c, length).translate((0, 0, -length / 2)).rotate((90, 0, 0))
    return s.rotate((0, 0, 90)) if axis == "x" else s


def grid_solid(top, bottom, wrap: bool = False) -> M:
    """Close two (n, m, 3) point grids into a solid. ``wrap`` joins the last row to the first."""
    top, bottom = np.asarray(top, float), np.asarray(bottom, float)
    n, m, _ = top.shape
    i, j = np.meshgrid(np.arange(n if wrap else n - 1), np.arange(m - 1), indexing="ij")
    at = lambda a, b: ((a % n) * m + b).ravel()
    a, b, c, d = at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)
    up = np.vstack([np.column_stack([a, b, c]), np.column_stack([a, c, d])])
    k = n * m
    faces = [up, up[:, ::-1] + k]

    def skirt(loop, closed):
        loop = np.asarray(loop)
        x, y = (loop, np.roll(loop, -1)) if closed else (loop[:-1], loop[1:])
        faces.append(np.vstack([np.column_stack([y, x, x + k]), np.column_stack([y, x + k, y + k])]))
    if wrap:
        skirt(np.arange(n) * m, True)
        skirt(np.arange(n)[::-1] * m + m - 1, True)
    else:
        rim = [(x, 0) for x in range(n)] + [(n - 1, y) for y in range(1, m)] + \
              [(x, m - 1) for x in range(n - 2, -1, -1)] + [(0, y) for y in range(m - 2, 0, -1)]
        skirt([x * m + y for x, y in rim], True)
    return solid_from(np.vstack([top.reshape(-1, 3), bottom.reshape(-1, 3)]), np.vstack(faces))


def relief(z: np.ndarray, w: float, h: float) -> M:
    """Height picture (row 0 is the top edge) -> solid w x h with its bottom on z=0."""
    rows, cols = z.shape
    y, x = np.meshgrid(np.linspace(h / 2, -h / 2, rows), np.linspace(-w / 2, w / 2, cols), indexing="ij")
    return grid_solid(np.dstack([x, y, z]), np.dstack([x, y, np.zeros_like(z)]))


def turned(radius: np.ndarray, zs) -> M:
    """Solid whose radius is given for every height (rows) and angle (columns)."""
    radius = np.asarray(radius, float)
    n, m = radius.shape
    a = np.arange(m) * 2 * math.pi / m
    v = np.column_stack([(radius * np.cos(a)).ravel(), (radius * np.sin(a)).ravel(), np.repeat(zs, m)])
    i, j = np.meshgrid(np.arange(n - 1), np.arange(m), indexing="ij")
    p = lambda r, c: (r * m + c % m).ravel()
    f = [np.column_stack([p(i, j), p(i, j + 1), p(i + 1, j + 1)]), np.column_stack([p(i, j), p(i + 1, j + 1), p(i + 1, j)])]
    r = np.arange(m)
    lo, hi = n * m, n * m + 1
    f += [np.column_stack([np.full(m, lo), (r + 1) % m, r]),
          np.column_stack([np.full(m, hi), (n - 1) * m + r, (n - 1) * m + (r + 1) % m])]
    return solid_from(np.vstack([v, [[0, 0, zs[0]], [0, 0, zs[-1]]]]), np.vstack(f))


def thread(d: float, pitch: float, length: float, depth: float | None = None, lead_in: bool = True, seg: int = 96) -> M:
    """Right-hand screw with outside diameter d. For the hole, make one with d + clearance and cut it out."""
    depth = depth or 0.6134 * pitch
    zs = np.linspace(0, length, max(8, int(length / pitch * 14)) + 1)
    turn = np.arange(seg) / seg
    phase = (zs[:, None] / pitch - turn[None, :]) % 1.0
    tri = 1 - np.abs(phase - 0.5) * 2                       # 0 in the root, 1 on the crest
    f = np.clip((tri - 0.125) / 0.6, 0, 1)
    if lead_in:
        f = f * np.clip(np.minimum(zs, length - zs) / (pitch * 0.8), 0, 1)[:, None]
    return turned(d / 2 - depth + depth * f, zs)


def prism(sides: int, across: float, h: float) -> M:
    """Regular prism measured across its flats."""
    return ext(_ngon(sides, math.pi / sides).scale((across / 2 / math.cos(math.pi / sides),) * 2), h)


def wrap(s: M, radius, fine: float = 1.5) -> M:
    """Bend a flat solid round a cylinder: x goes round, y goes up, z goes outward.
    ``radius`` may be a function of height, for a cone."""
    s = s.refine_to_length(fine)

    def bend(v):
        base = radius(v[:, 1]) if callable(radius) else radius
        a = v[:, 0] / base
        r = base + v[:, 2]
        return np.column_stack([r * np.sin(a), -r * np.cos(a), v[:, 1]])
    return s.warp_batch(bend)


def stand_up(s: M) -> M:
    """Lift a flat plate so that its picture faces the front."""
    return s.rotate((90, 0, 0))


def polar(s, n: int, start: float = 0.0) -> list:
    return [s.rotate((0, 0, start + 360 * i / n) if isinstance(s, M) else start + 360 * i / n) for i in range(n)]


def slab(w0, d0, r0, z0, w1, d1, r1, z1) -> M:
    """Straight-sided block between two rounded rectangles at different heights."""
    e = 1e-3
    return M.batch_hull([ext(rect(w0, d0, r0), e, z0), ext(rect(w1, d1, r1), e, z1 - e)])


# ---------------------------------------------------------------- existing models

def load_model(path: str, most: int = 600_000) -> tuple[M, list[str]]:
    from ..easy.pipeline import load
    mesh, notes = load(path)
    if len(mesh.faces) > most:
        raise ValueError(f"that model has {len(mesh.faces):,} triangles; simplify it below {most:,} first")
    try:
        return solid_from(mesh.vertices, mesh.faces), notes
    except ValueError:
        pass
    bodies = []
    for b in mesh.split(only_watertight=True):
        try:
            bodies.append(solid_from(b.vertices, b.faces))
        except ValueError:
            continue
    whole = join(bodies)
    if not whole.is_empty() and np.allclose(size(whole), mesh.extents, rtol=0.02):
        return whole, notes
    return remesh(mesh), notes + ["The model's surface was broken, so it was rebuilt. Very fine details may look softer."]


@functools.lru_cache(maxsize=3)
def _for_rust(path: str, stamp: float):
    s, notes = load_model(path)
    m = to_trimesh(s)
    return native.module().Model(native.points(m.vertices), native.faces(m.faces), notes)


def for_rust(path: str):
    """A model opened for the tools in rust/tools that change one. Kept a while, because the editors ask again and again."""
    if native.has("open_for_tools"):
        return native.module().open_for_tools(path)
    return _for_rust(path, os.stat(path).st_mtime)


def remesh(mesh: trimesh.Trimesh, cells: int = 170) -> M:
    pitch = float(max(mesh.extents)) / cells
    grid = mesh.voxelized(pitch).fill()
    return from_field(grid.matrix.astype(np.float32), grid.transform[:3, 3], pitch, 0.5)


def from_field(field: np.ndarray, origin, pitch: float, level: float) -> M:
    """Surface where ``field`` crosses ``level``; larger values are inside."""
    from skimage.measure import marching_cubes
    v, f, _, _ = marching_cubes(np.pad(field, 1, constant_values=float(field.min()) if field.min() < level else level - 1), level)
    return solid_from((v - 1) * pitch + np.asarray(origin), f)


def depth_field(s: M, pitch: float) -> tuple[np.ndarray, np.ndarray]:
    """Signed depth in mm on a grid (positive inside) and the grid's origin."""
    from scipy import ndimage
    b = np.array(s.bounding_box())
    lo = b[:3] - 2 * pitch
    n = np.ceil((b[3:] - lo) / pitch).astype(int) + 3
    if n.prod() > 40_000_000:
        raise ValueError("that is too big at this detail; use a larger wall or a smaller size")
    inside = np.zeros(n, bool)
    from skimage.draw import polygon2mask
    for k in range(n[2]):
        for ring_ in s.slice(float(lo[2] + k * pitch)).to_polygons():
            inside[:, :, k] ^= polygon2mask((n[0], n[1]), (ring_ - lo[:2]) / pitch)
    return ((ndimage.distance_transform_edt(inside) - ndimage.distance_transform_edt(~inside)
             + np.where(inside, -0.5, 0.5)) * pitch).astype(np.float32), lo


def shrink(s: M, wall: float, pitch: float | None = None) -> M:
    """The space left inside a skin ``wall`` thick. Empty if there is no room."""
    # finer than the wall, or it comes out with holes
    pitch = pitch or max(min(max(size(s)) / 150, wall / 1.5), 0.35, (math.prod(size(s)) / 12e6) ** (1 / 3))
    f, lo = depth_field(s, pitch)
    if f.max() <= wall + pitch / 2:
        return M()
    return from_field(f, lo, pitch, wall + pitch * 1e-3)         # never exactly through a point of the grid
