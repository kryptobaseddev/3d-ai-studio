"""Words, pictures and logos on a model that is already finished.

The model and what is added to it stay apart: ``items`` is a list that can be changed for ever, and only building the
design joins them. An item's place is a point on the surface and the direction the surface faces there, both measured on
the model standing in the middle of the plate. The drawing is bent round the surface, see rust/tools/src/lay.rs.
"""
from __future__ import annotations

import functools
import json
import math
import os

import numpy as np
import trimesh

from .. import native, rust
from . import pictures as P
from . import shapes as S
from .core import FILES, Build, Param, Part, color, tool, upload
from .shapes import C, M, ext

SIDES = ("front", "back", "left", "right", "top", "bottom")
STYLES = ("raised", "cut", "level")
LOOKS = ("dark", "shape", "relief")
MOST = 24
HOLD = .6                 # how far raised items reach into the model, so they are one piece with it
FACING, EDGE_COS, SOFT = .05, .766, 1.5          # as in lay.rs

ABOUT = ("A list. Each item has `text` (| starts a new line) or `picture` (a picture or SVG file). Place it with `side` (front, back, left, "
         "right, top, bottom) plus `across` and `up` in mm from the middle of that side, or with `at` [x, y, z], a point on the surface, and "
         "`out` [x, y, z], the way the surface faces there; the model stands on z=0 in the middle of the plate. `size` is the height of "
         "capitals, or the width of a picture, in mm. `style`: raised, cut (engraved) or level (same height, second color). `depth` in mm. "
         "`turn` in degrees. `font`, `color`. For a photo, `look`: dark (its dark parts, best for logos and drawings), shape (its "
         "outline) or relief (light parts higher), and `invert`.")


# ---------------------------------------------------------------- reading the list

def read(items, label: str = "Items") -> list[dict]:
    if not items:
        return []
    if not isinstance(items, list) or len(items) > MOST:
        raise ValueError(f"{label}: give a list of at most {MOST}")
    return [_item(x, f"Item {i}") for i, x in enumerate(items, 1)]


def _item(x, name: str) -> dict:
    if not isinstance(x, dict):
        raise ValueError(f"{name}: this is not an item")
    pic = x.get("picture")
    known = {"text", "font"} if not pic else {"picture", "look", "invert"}
    known |= {"side", "across", "up", "at", "out", "size", "depth", "turn", "style", "color"}
    if extra := sorted(k for k in set(x) - known if x[k] not in (None, "", False)):
        raise ValueError(f"{name} can't have {', '.join(extra)}. It takes {', '.join(sorted(known))}")

    def number(key, default, lo, hi):
        return Param(key, "number", f"{name}, {key}", default, lo, hi).read(x.get(key))

    def one_of(key, default, options):
        return Param(key, "choice", f"{name}, {key}", default, choices=[{"value": o} for o in options]).read(x.get(key))
    out = {"size": number("size", 30 if pic else 10, .5, 1000), "depth": number("depth", 1.0, .1, 50), "turn": number("turn", 0.0, -360, 360),
           "style": one_of("style", "raised", STYLES), "color": Param("color", "color", f"{name}, color", "#023047").read(x.get("color"))}
    if pic:
        kind = "svg" if str(pic).lower().endswith(".svg") else "image"
        out |= {"picture": Param("picture", kind, f"{name}, picture").read(pic), "look": one_of("look", "dark", LOOKS), "invert": bool(x.get("invert"))}
        if kind == "svg":
            out["look"] = "shape"
        if out["look"] == "relief" and out["style"] == "level":
            raise ValueError(f"{name}: a relief can be raised or cut in, not level")
    else:
        text = Param("text", "text", f"{name}, text", "", max=200).read(x.get("text") or "")
        if not text.replace("|", "").strip():
            raise ValueError(f"{name}: type some words first")
        out |= {"text": text, "font": one_of("font", "bold", [v for v, *_ in S.FONT_CHOICES])}
    if x.get("at") is not None:
        out |= {"at": _three(x["at"], f"{name}, at"), "out": _three(x.get("out"), f"{name}, out")}
        if np.linalg.norm(out["out"]) < 1e-6:
            raise ValueError(f"{name}, out: give a direction")
    else:
        out |= {"side": one_of("side", "front", SIDES), "across": number("across", 0.0, -2000, 2000), "up": number("up", 0.0, -2000, 2000)}
    return out


def _three(v, label: str) -> list[float]:
    try:
        out = [float(q) for q in v]
    except (TypeError, ValueError):
        out = []
    if len(out) != 3 or not all(math.isfinite(q) and abs(q) < 1e4 for q in out):
        raise ValueError(f"{label}: give three numbers")
    return out


def files_of(items, turn_into) -> list:
    """The list with each picture's name swapped for its path."""
    return [{**x, "picture": turn_into(str(x["picture"]))} if isinstance(x, dict) and x.get("picture") else x for x in items or []]


# ---------------------------------------------------------------- the model

class Model:
    """A model opened for adding to, with what placing needs worked out once."""

    def __init__(self, path: str):
        solid, self.notes = S.load_model(path)
        self.solid = S.center(solid)
        self.mesh = S.to_trimesh(self.solid)
        self.v, self.f = native.points(self.mesh.vertices), native.faces(self.mesh.faces)
        self.tri = self.v[self.f]
        n = np.cross(self.tri[:, 1] - self.tri[:, 0], self.tri[:, 2] - self.tri[:, 0])
        self.area = np.linalg.norm(n, axis=1)
        self.n = n / np.maximum(self.area, 1e-300)[:, None]
        self.mid = self.tri.mean(1)
        self.reach = np.linalg.norm(self.tri - self.mid[:, None], axis=2).max(1)      # of each triangle from its middle
        self.size = np.array(S.size(self.solid))

    def along(self, o, d) -> tuple[np.ndarray, np.ndarray]:
        """Where one line crosses the surface: distance from ``o`` along ``d``, and the face."""
        # only triangles whose shadow along the line covers the point; the exact sum is for those
        a = np.eye(3)[np.abs(d).argmin()]
        b = np.cross(d, a)
        c = np.cross(d, b)
        flat = np.abs((self.mid - o) @ np.column_stack([b, c]) / np.linalg.norm(b)).max(1) <= self.reach + 1e-6
        near = np.flatnonzero(flat)
        tri = self.tri[near]
        e1, e2 = tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0]
        p = np.cross(d, e2)
        det = np.einsum("ij,ij->i", e1, p)
        k = 1 / np.where(np.abs(det) < 1e-14, np.inf, det)
        s = o - tri[:, 0]
        u = np.einsum("ij,ij->i", s, p) * k
        q = np.cross(s, e1)
        w = q @ d * k
        i = np.flatnonzero((np.abs(det) >= 1e-14) & (u >= -1e-9) & (w >= -1e-9) & (u + w <= 1 + 1e-9))
        return (np.einsum("ij,ij->i", e2, q) * k)[i], near[i]

    def facing(self, at, out, radius: float) -> np.ndarray:
        """The way the surface faces round a point, evened out over a patch, so a small bump doesn't tilt a whole word."""
        h, i = self.along(at, out)
        ok = self.n[i] @ out > FACING
        near = (np.linalg.norm(self.mid - at, axis=1) < radius) & (self.n @ out > .5)
        total = (self.n[near] * self.area[near, None]).sum(0)
        if ok.any():
            j = i[ok][np.abs(h[ok]).argmin()]
            total = total + self.n[j] * min(self.area[j], radius ** 2 * 4)
        return _unit(total) if np.linalg.norm(total) > 1e-9 else out

    def on_side(self, side: str, across: float, up: float) -> tuple[np.ndarray, np.ndarray]:
        from .change import turn_to
        R = turn_to(side)
        o = np.array([0, 0, self.size[2] / 2]) + across * R[:, 0] + up * R[:, 1]
        h, i = self.along(o, R[:, 2])
        out = self.n[i] @ R[:, 2] > FACING
        if not out.any():
            raise ValueError(f"there is no model at that place on the {side}; move it back towards the middle")
        j = h[out].argmax()
        n = self.n[i[out][j]]
        return o + h[out][j] * R[:, 2], n if n @ R[:, 2] > .5 else R[:, 2]


@functools.lru_cache(maxsize=3)
def _opened(path: str, stamp: float) -> Model:
    return Model(path)


def opened(path: str) -> Model:
    return _opened(path, os.stat(path).st_mtime)


def _unit(v) -> np.ndarray:
    return np.asarray(v, float) / np.linalg.norm(v)


def frame(out, turn: float) -> np.ndarray:
    """Columns: right, up and out for a drawing on a surface that faces ``out``. Up is up on walls, and away from you on flat tops."""
    n = _unit(out)
    u = np.array([0, 1.0, 0]) if abs(n[2]) > .95 else np.array([0, 0, 1.0])
    u = _unit(u - (u @ n) * n)
    r = np.cross(u, n)
    c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
    return np.column_stack([c * r + s * u, c * u - s * r, n])


# ---------------------------------------------------------------- the drawings

@functools.lru_cache(maxsize=64)
def _words(text: str, font: str) -> C:
    return S.text(text, 10, font)


@functools.lru_cache(maxsize=24)
def _traced(path: str, stamp: float, look: str, invert: bool) -> C:
    """100 mm wide."""
    if path.lower().endswith(".svg"):
        c = S.join(*[c for _, c in P.svg_outline(path)])
    else:
        im = P.open_image(path)
        if look == "shape":
            mask = P.subject(im)
        else:
            z, _ = P.gray(path, 700)
            mask = z < .5
        k = 100 / im.width
        if invert:
            mask = ~mask
        c = P.drop_specks(P.trace(mask, k), .15)
    if c.is_empty():
        raise ValueError("nothing in that picture stands out; try another look")
    return S.fit(c, 100)


@functools.lru_cache(maxsize=12)
def _heights(path: str, stamp: float, invert: bool, most: int) -> tuple[np.ndarray, float]:
    z, aspect = P.gray(path, most)
    a = np.asarray(P.open_image(path, most))[..., 3] / 255
    from scipy import ndimage
    return ndimage.gaussian_filter((1 - z if invert else z) * a, .7), aspect


def _drawing(x: dict) -> C:
    if "text" in x:
        k = x["size"] / 10
        return _words(x["text"], x["font"]).scale((k, k))
    k = x["size"] / 100
    return _traced(x["picture"], os.stat(x["picture"]).st_mtime, x["look"], x["invert"]).scale((k, k)).simplify(.02)


def _thin(c: C) -> bool:
    """Mostly strokes that a 0.4 mm nozzle can't draw."""
    inner = S.grow(c, -.2)
    return c.area() > 0 and (0 if inner.is_empty() else S.grow(inner, .2).area()) < .6 * c.area()


# ---------------------------------------------------------------- putting one on the other

def lay(m: Model, at, out, up, points) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Bend a flat drawing onto the model: its points in place, which of them met the surface, and how thick the model is there."""
    three = lambda v: [float(q) for q in v]
    got = native.call("lay_on", m.v, m.f, three(at), three(out), three(up), native.points(points))
    return got if got is not None else _lay(m, np.asarray(at, float), np.asarray(out, float), np.asarray(up, float), np.asarray(points, float))


def _drop(m: Model, o, n, reach: float) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """For many lines at once: height of the nearest surface that faces ``n`` (NaN for none), thickness under it, and its face."""
    far = reach + 1.0
    where, ray, face = m.mesh.ray.intersects_location(o + n * far, -n, multiple_hits=True)
    h = np.full(len(o), np.nan)
    thick, on = np.full(len(o), np.inf), np.full(len(o), -1)
    if not len(ray):
        return h, thick, on
    z = np.einsum("ij,ij->i", where - o[ray], n[ray])
    turn = np.einsum("ij,ij->i", m.n[face], n[ray])
    ok = np.abs(z) <= reach
    ray, z, turn, face = ray[ok], z[ok], turn[ok], face[ok]
    front = np.flatnonzero(turn > FACING)
    front = front[np.argsort(-np.abs(z[front]), kind="stable")]         # the nearest one is written last
    h[ray[front]], on[ray[front]] = z[front], face[front]
    back = (turn < 0) & (z < h[ray] - 1e-6)
    np.minimum.at(thick, ray[back], h[ray[back]] - z[back])
    return h, thick, on


def _lay(m: Model, at, out, up, points) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """The Python version of lay.rs."""
    far, high = np.abs(points[:, 0]).max(), np.abs(points[:, 1]).max()
    reach = .75 * max(far, high) + 3
    step = min(max(far / 30, .25), 1.0)

    def one(o, n):
        h, _, j = _drop(m, o[None], n[None], reach)
        return h[0], j[0]
    h, _ = one(at, out)
    start = at if math.isnan(h) else at + out * h

    def walk(sign):
        p, n, s, loose, spots = start, out, 0.0, False, []
        while s < far:
            q = p + np.cross(up, n) * sign * step
            if not loose:
                h, j = one(q, n)
                loose = math.isnan(h) or abs(h) > 2.5 * step
                if not loose:
                    flat = _unit(m.n[j] - (m.n[j] @ up) * up)
                    loose = flat @ n < EDGE_COS
                if not loose:
                    q = q + n * h
                    a = min(step / SOFT, 1.0)
                    n = _unit(n * (1 - a) + flat * a)
            s += float(np.linalg.norm(q - p))
            p = q
            spots.append((sign * s, p, n))
        return spots
    strip = [*walk(-1)[::-1], (0.0, start, out), *walk(1)]
    s = np.array([q[0] for q in strip])
    at_ = lambda k: np.column_stack([np.interp(points[:, 0], s, np.array([q[k][i] for q in strip])) for i in range(3)])
    n = at_(2)
    n /= np.linalg.norm(n, axis=1)[:, None]
    o = at_(1) + np.outer(points[:, 1], up)
    h, thick, _ = _drop(m, o, n, reach)
    hit = ~np.isnan(h)
    if hit.any() and not hit.all():
        some = np.flatnonzero(hit)
        some = some[::len(some) // 1500 + 1]
        for i in np.flatnonzero(~hit):
            h[i] = h[some[((points[some, :2] - points[i, :2]) ** 2).sum(1).argmin()]]
    h = np.nan_to_num(h)
    return o + n * (h + points[:, 2])[:, None], hit, thick


class Laid:
    """One item in its place."""

    def __init__(self, m: Model, x: dict, quick: bool = False):
        if "at" in x:
            at, out = np.array(x["at"]), _unit(x["out"])
        else:
            at, out = m.on_side(x["side"], x["across"], x["up"])
        self.item, self.at, self.warnings = x, at, []
        relief = x.get("look") == "relief"
        if relief:
            z, aspect = _heights(x["picture"], os.stat(x["picture"]).st_mtime, x["invert"], 90 if quick else 260)
            self.w, self.h = x["size"], x["size"] * aspect
        else:
            c = _drawing(x)
            self.w, self.h = S.size(c)
            if _thin(c):
                self.warnings.append("Some strokes are too thin to print. Make it bigger or pick a bolder font.")
        self.R = frame(m.facing(at, out, max(1.0, min(self.w, self.h) / 3)), x["turn"])
        r, up, n = self.R.T
        d, style = x["depth"], x["style"]

        # its frame on the surface, and how much model there is below
        a, b = np.linspace(-1, 1, 25), np.linspace(-1, 1, 9)
        edge = np.vstack([np.column_stack([a, a * 0 - 1]), np.column_stack([b * 0 + 1, b])[1:], np.column_stack([-a, a * 0 + 1])[1:], np.column_stack([b * 0 - 1, -b])[1:]])
        inside = np.array([(p, q) for p in np.linspace(-.9, .9, 13) for q in np.linspace(-.9, .9, 7)])
        flat = np.vstack([edge, inside]) * (self.w / 2, self.h / 2)
        place, hit, thick = lay(m, at, n, up, np.column_stack([flat, np.full(len(flat), .15)]))
        self.outline = place[:len(edge)]
        if not hit[len(edge):].any():
            raise ValueError("this is not on the model; move it back")
        depth = thick[len(edge):][hit[len(edge):]]
        room = float(np.sort(depth)[len(depth) // 20])          # a few places at an edge don't count
        if style != "raised" and d > room - .4:
            self.warnings.append("This goes all the way through the model." if d >= room else "Very little is left behind this. Make it less deep.")
        hold = min(HOLD, room / 2)
        lo, hi = {"raised": (-hold, d), "cut": (-d, .5), "level": (-d, .5)}[style]

        if relief:
            y_, x_ = np.meshgrid(np.linspace(self.h / 2, -self.h / 2, z.shape[0]), np.linspace(-self.w / 2, self.w / 2, z.shape[1]), indexing="ij")
            # black disappears just under the surface
            top, low = (np.maximum(-hold * .4 + (d + hold * .4) * z, -hold * .4), np.full_like(z, lo)) if style == "raised" else \
                (np.full_like(z, hi), .2 - (d + .2) * (1 - z))
            solid = S.grid_solid(np.dstack([x_, y_, top]), np.dstack([x_, y_, low]))
        else:
            solid = ext(c, hi - lo, lo)
            if not self._flat(place, hit, n):
                solid = solid.refine_to_length(max(.8 if quick else .5, max(self.w, self.h) / (60 if quick else 160)))
        missed = [0.0]

        def bend(v):
            p, hit, _ = lay(m, at, n, up, v)
            missed[0] = 1 - float(hit.mean())
            return p
        self.solid = solid.warp_batch(bend)
        if missed[0] > .03:
            self.warnings.append("Part of this hangs past the edge of the model.")

    def _flat(self, place, hit, n) -> bool:
        z = (place - self.at) @ n
        return bool(hit.all() and np.ptp(z) < .02)


def _joined(m: Model, laid: list) -> tuple[M, M, list[tuple[M, str]]]:
    """(the model less what is cut out, the same without room for level items, coloured pieces)."""
    left = m.solid
    cuts = [q.solid for q in laid if q.item["style"] == "cut"]
    if cuts:
        left = left - S.join(cuts)
    pieces, taken = [], None
    for q in reversed(laid):                                 # where two overlap, the later one is on top
        if q.item["style"] == "cut":
            continue
        s = q.solid ^ left if q.item["style"] == "level" else q.solid - m.solid
        if taken is not None:
            s = s - taken
        taken = q.solid if taken is None else taken + q.solid
        if not s.is_empty():
            pieces.append((s, q))
    level = [q.solid for q in laid if q.item["style"] == "level"]
    return left - S.join(level) if level else left, pieces[::-1]


def look(path: str, items: list, moving: bool = False) -> dict:
    """What the editor draws: every item where it lies, and the cut model unless something is being ``moving``.
    A mistake in one item doesn't hide the others."""
    if native.has("look_onto") and rust.on():
        def read_one(x):
            try:
                return _item(x, "This")
            except ValueError as e:
                return str(e)
        got = native.ask("look_onto", S.for_rust(path), json.dumps([read_one(x) for x in items or []]), S.DATA, moving)
        if got is not None:
            return {"items": json.loads(got[0]), "shapes": {k: trimesh.Trimesh(v, f, process=False) for k, v, f in got[1]}}
    m = opened(path)
    told, laid = [], []
    for i, raw in enumerate(items or []):
        try:
            q = Laid(m, _item(raw, "This"), quick=True)
        except ValueError as e:
            told.append({"error": str(e)})
            continue
        q.index = i
        laid.append(q)
        told.append({"at": q.at.round(3).tolist(), "frame": q.R.T.round(5).tolist(), "outline": q.outline.round(2).tolist(), "size_mm": [round(float(q.w), 1), round(float(q.h), 1)],
                     "warnings": q.warnings})
    shapes = {f"item-{q.index}": S.to_trimesh(q.solid) for q in laid if moving or q.item["style"] == "raised"}
    if not moving:                                           # what a cut takes away, so its walls and floor can be shown darker
        shapes |= {f"item-{q.index}": S.to_trimesh(q.solid ^ m.solid) for q in laid if q.item["style"] == "cut"}
    if not moving and any(q.item["style"] != "raised" for q in laid):
        left, pieces = _joined(m, laid)
        shapes["model"] = S.to_trimesh(left)
        shapes |= {f"item-{q.index}": S.to_trimesh(s) for s, q in pieces if q.item["style"] == "level"}
    return {"items": told, "shapes": {k: v for k, v in shapes.items() if len(v.faces)}}


@tool("add_to_model", "Add words and pictures", "change", "Puts words, pictures and logos anywhere on a model, raised, cut in or level, bent round its surface.",
      [upload("model", "model", "Model"), Param("items", "items", "Words and pictures", [], help=ABOUT), color("base_color", "Color", "#8ecae6")],
      "text image photo engrave emboss logo name label surface curved customize personalize sticker", ())
def add_to_model(p):
    m = opened(p.model)
    laid = []
    for i, x in enumerate(p["items"], 1):
        try:
            laid.append(Laid(m, x))
        except ValueError as e:
            raise ValueError(f"Item {i}: {e}") from None
    left, pieces = _joined(m, laid)
    same = [s for s, q in pieces if q.item["color"] == p.base_color]
    if same:
        left = S.join(left, *same)
    parts = [Part("model", left, p.base_color)]
    used = {}
    for s, q in pieces:
        if q.item["color"] != p.base_color:
            name = (q.item.get("text") or "picture").replace("|", " ")[:24]
            used[name] = used.get(name, 0) + 1
            parts.append(Part(name if used[name] == 1 else f"{name} {used[name]}", s, q.item["color"]))
    warn = [f"{(q.item.get('text') or 'Picture').replace('|', ' ')[:24]}: {w}" for q in laid for w in q.warnings]
    return Build(parts, list(m.notes), warn)
