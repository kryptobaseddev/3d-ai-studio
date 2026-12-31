"""Change a model you already have."""
from __future__ import annotations

import math
import re
import zipfile

import numpy as np
import trimesh

from . import pictures as P
from . import shapes as S
from .core import Build, Part, color, num, pick, tool, upload, whole, words, yes
from .names import FONT, colors
from .shapes import C, M, ext, grow, join, rect

MODEL = upload("model", "model", "Model")
BASE = color("base_color", "Color", "#8ecae6")
SIDES = [("front", "Front"), ("back", "Back"), ("left", "Left"), ("right", "Right"), ("top", "Top"), ("bottom", "Bottom")]


def opened(p) -> tuple[M, list[str]]:
    s, notes = S.load_model(p.model)
    return S.center(s), notes


def turn_to(side: str) -> np.ndarray:
    """Matrix that takes a picture drawn flat (x right, y up, z toward you) to a side of the model."""
    r, u, o = {"front": ((1, 0, 0), (0, 0, 1), (0, -1, 0)), "back": ((-1, 0, 0), (0, 0, 1), (0, 1, 0)), "left": ((0, -1, 0), (0, 0, 1), (-1, 0, 0)),
               "right": ((0, 1, 0), (0, 0, 1), (1, 0, 0)), "top": ((1, 0, 0), (0, 1, 0), (0, 0, 1)), "bottom": ((-1, 0, 0), (0, 1, 0), (0, 0, -1))}[side]
    return np.column_stack([r, u, o]).astype(float)


def lay_on(solid: M, flat: C, side: str, at, low: float, high: float) -> tuple[M, float]:
    """A flat drawing draped over one side of a model, from ``low`` to ``high`` mm off its surface."""
    R = turn_to(side)
    b = np.array(solid.bounding_box())
    mid = (b[:3] + b[3:]) / 2
    slab = ext(flat.translate(at), high - low, low).refine_to_length(max(.8, max(S.size(flat)) / 120))
    mesh = S.to_trimesh(solid)
    far = float(np.linalg.norm(b[3:] - b[:3])) + 10
    miss = [0.0]

    def drape(v):
        xy, idx = np.unique(np.round(v[:, :2], 5), axis=0, return_inverse=True)
        o = mid + xy @ R[:, :2].T + R[:, 2] * far
        hit, ray, _ = mesh.ray.intersects_location(o, np.tile(-R[:, 2], (len(o), 1)), multiple_hits=True)
        z = np.full(len(xy), -np.inf)
        if len(ray):
            np.maximum.at(z, ray, (hit - mid) @ R[:, 2])
        bad = ~np.isfinite(z)
        miss[0] = float(bad.mean())
        if bad.all():
            return v
        if bad.any():
            from scipy.spatial import cKDTree
            z[bad] = z[~bad][cKDTree(xy[~bad]).query(xy[bad])[1]]
        w = v[:, 2] + z[idx.ravel()]
        return mid + v[:, :2] @ R[:, :2].T + np.outer(w, R[:, 2])
    return slab.warp_batch(drape), miss[0]


@tool("add_text", "Add words or a logo", "change", "Puts raised or cut-in lettering, or an SVG logo, on any side of a model.",
      [MODEL, words("text", "Words", "Hello", 60, help="Use | to start a new line."), upload("logo", "svg", "Or an SVG logo", False), pick("side", "Side", "front", SIDES), pick("style", "Style", "raised", [("raised", "Raised"), ("cut", "Cut in"), ("flush", "Level, in a second color")]),
       num("size", "Width of the lettering", 40, 3, 300), num("depth", "Height or depth", 1, .2, 10, step=.1), num("across", "Move right", 0, -300, 300), num("up", "Move up", 0, -300, 300), num("turn", "Turn", 0, -180, 180, "°", step=5), FONT, *colors("#8ecae6", "#023047")],
      "customize personalize engrave emboss logo name number surface", ("STL Customizer", "Surface Art Studio"))
def add_text(p):
    s, notes = opened(p)
    if p.logo:
        art = join(*[c for _, c in P.svg_outline(p.logo)])
    else:
        art = S.text(p.text, 20, p.font)
    art = S.fit(art, p.size).rotate(p.turn)
    d = p.depth
    lo, hi = {"raised": (-.6, d), "cut": (-d, 2), "flush": (-d, .5)}[p.style]
    ink, miss = lay_on(s, art, p.side, (p.across, p.up), lo, hi)
    if miss > .98:
        raise ValueError("the lettering misses the model completely; move it back toward the middle")
    warn = [f"About {miss:.0%} of the lettering hangs past the edge of the model. Make it smaller or move it."] if miss > .03 else []
    if p.style == "cut":
        return Build([Part("model", s - ink, p.base_color)], notes, warn)
    if p.style == "flush":
        ink = ink ^ s
        return Build([Part("model", s - ink, p.base_color), Part("lettering", ink, p.ink_color)], notes, warn)
    return Build([Part("model", s, p.base_color), Part("lettering", ink - s, p.ink_color)], notes, warn)


@tool("add_texture", "Add a texture", "change", "Covers a model in knit, scales, hexagons, waves and more, and keeps the bottom flat.",
      [MODEL, pick("texture", "Texture", "hexagons", ["hexagons", "diamonds", "waves", "knit", "bumps", "bricks", "wood", "stone", "ribs"]), num("scale", "Pattern size", 6, 1.5, 60), num("depth", "Depth", .8, .1, 5, step=.1), pick("way", "Pattern goes", "out", [("out", "Outwards"), ("in", "Inwards")]),
       num("keep_bottom", "Keep smooth from the bottom", 1, 0, 300), num("keep_top", "Keep smooth from the top", 0, 0, 300), yes("sides_only", "Leave flat tops smooth", True), BASE],
      "pattern grip knurl surface skin fuzzy knit", ("Texture Studio",))
def add_texture(p):
    s, notes = opened(p)
    dims = S.size(s)
    area = s.surface_area()
    fine = max(p.scale / 9, .35, math.sqrt(area / 260_000))
    if fine > p.scale / 3:
        raise ValueError("that pattern is too fine for a model this big; use a bigger pattern size")
    m = S.to_trimesh(s.refine_to_length(fine))
    v, n = m.vertices, m.vertex_normals
    # map each point along its main direction, blending at corners
    k = p.scale
    w = np.abs(n) ** 4
    w /= w.sum(1)[:, None]
    f = lambda a, b: _pattern(p.texture, a / k, b / k)
    h = w[:, 0] * f(v[:, 1], v[:, 2]) + w[:, 1] * f(v[:, 0], v[:, 2]) + w[:, 2] * f(v[:, 0], v[:, 1])
    ramp = np.clip((v[:, 2] - p.keep_bottom) / max(fine, .3), 0, 1) * np.clip((dims[2] - p.keep_top - v[:, 2]) / max(fine, .3) + (1 if not p.keep_top else 0), 0, 1)
    if p.sides_only:
        ramp *= np.clip((.95 - np.abs(n[:, 2])) / .15, 0, 1)
    ramp *= np.where((n[:, 2] < -.95) & (v[:, 2] < .05), 0, 1)
    out = v + n * (h * ramp * p.depth * (1 if p.way == "out" else -1))[:, None]
    out[:, 2] = np.maximum(out[:, 2], 0)
    return Build([Part("model", S.solid_from(out, m.faces), p.base_color)], notes + ["Slice with 0.12 to 0.16 mm layers to see the pattern well."],
                 ["The pattern is slightly coarse because the model is big."] if fine > p.scale / 6 else [])


def _pattern(kind, a, b):
    tau = 2 * math.pi
    tri = lambda x: 1 - np.abs((x % 1) * 2 - 1)
    if kind == "hexagons":
        x, y = a, b / .866
        r = np.floor(y)
        best = np.full(np.shape(a), 9.0)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                cy = (r + dy + .5)
                cx = np.floor(x) + dx + .5 + .5 * (cy.astype(int) % 2)
                qx, qy = np.abs(x - cx), np.abs(y - cy) * .866
                best = np.minimum(best, np.maximum(qx, qx * .5 + qy * .866))
        return np.clip((.5 - best) / .12, 0, 1)
    if kind == "diamonds":
        return np.minimum(tri(a + b * .5), tri(a - b * .5))
    if kind == "waves":
        return .5 + .5 * np.sin(tau * (b + .25 * np.sin(tau * a / 2)))
    if kind == "knit":
        return np.clip(np.sin(tau * (b * 1.3 + np.abs((a % 1) - .5) * 1.2)) * .5 + .5, 0, 1) * np.clip(tri(a * 2) * 3, 0, 1)
    if kind == "bumps":
        q = (np.floor(b) % 2) * .5
        return np.sqrt(np.clip(1 - (((a + q) % 1 - .5) ** 2 + (b % 1 - .5) ** 2) / .16, 0, 1))
    if kind == "bricks":
        r = np.floor(b * 1.6)
        x, y = (a + .5 * (r % 2)) % 1, (b * 1.6) % 1
        return np.clip(np.minimum(np.minimum(x, 1 - x) / .06, np.minimum(y, 1 - y) / .1), 0, 1)
    if kind == "wood":
        return .5 + .5 * np.sin(tau * (a * 1.5 + .35 * np.sin(b * .9) + .15 * np.sin(b * 2.3 + a)))
    if kind == "stone":
        g = 0
        for i, amp in enumerate((.5, .3, .2)):
            q = 1.7 ** i
            g = g + amp * np.sin(tau * q * (a * .8 + .3 * b) + 1.3 * i + 1.7 * np.sin(b * q * 2.1)) * np.sin(tau * q * (b * .7 - .2 * a) + 2 * i)
        return .5 + .5 * g
    return np.abs(np.sin(math.pi * a))


@tool("split_model", "Split a model", "change", "Cuts a big model into pieces that fit your printer, with pegs to line them up.",
      [MODEL, num("tall", "Resize to this height first", 0, 0, 3000, help="Use it to make something life size. 0 keeps the size."), pick("how", "How to cut", "fit", [("fit", "Fit my printer"), ("count", "I'll choose how many")]), pick("printer", "Printer", "a1", [("a1", "Bambu A1"), ("h3c", "Bambu H3C")], show_if={"how": ["fit"]}),
       whole("across", "Pieces across", 2, 1, 8, show_if={"how": ["count"]}), whole("deep", "Pieces deep", 1, 1, 8, show_if={"how": ["count"]}), whole("high", "Pieces high", 1, 1, 12, show_if={"how": ["count"]}), num("peg", "Peg width", 6, 0, 20, help="0 for no pegs."), num("fit", "Peg gap", .3, .1, 1, step=.05, advanced=True), BASE],
      "cut slice puzzle life size large cosplay parts dowel", ("Model Splitter", "Make It Life Size", "Make It A Puzzle"))
def split_model(p):
    from ..easy.settings import PRINTERS
    s, notes = opened(p)
    if p.tall:
        k = p.tall / S.size(s)[2]
        s = s.scale((k, k, k))
        notes.append(f"Resized to {k * 100:.0f}% of the original.")
    dims = S.size(s)
    if p.how == "fit":
        bed = [b - 12 for b in PRINTERS[p.printer]["bed"]]
        counts = [math.ceil(d / b) for d, b in zip(dims, bed)]
        if counts == [1, 1, 1]:
            return Build([Part("model", s, p.base_color)], notes + ["It already fits, so it was not cut."])
    else:
        counts = [p.across, p.deep, p.high]
    if np.prod(counts) > 80:
        raise ValueError(f"that would make {int(np.prod(counts))} pieces; make the model smaller or use fewer cuts")
    pieces = {(0, 0, 0): s}
    holes = []
    b = np.array(s.bounding_box())
    pegs = 0
    for ax in range(3):
        for i in range(1, counts[ax]):
            x = b[ax] + dims[ax] * i / counts[ax]
            if not p.peg:
                continue
            face = _slice_at(s, ax, x)
            other = [j for j in range(3) if j != ax]
            for u in range(counts[other[0]]):
                for w in range(counts[other[1]]):
                    lo = [b[other[0]] + dims[other[0]] * u / counts[other[0]], b[other[1]] + dims[other[1]] * w / counts[other[1]]]
                    hi = [lo[0] + dims[other[0]] / counts[other[0]], lo[1] + dims[other[1]] / counts[other[1]]]
                    cell = face ^ rect(hi[0] - lo[0], hi[1] - lo[1]).translate(((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2))
                    for q in _peg_spots(cell, p.peg):
                        c = np.zeros(3)
                        c[ax], c[other[0]], c[other[1]] = x, q[0], q[1]
                        h = M.cylinder(p.peg * 2.4 + 1, (p.peg + p.fit) / 2, (p.peg + p.fit) / 2, 40, True)
                        holes.append(h.rotate([(0, 90, 0), (90, 0, 0), (0, 0, 0)][ax]).translate(c))
                        pegs += 1
    if holes:
        hs = join(holes)
        pieces = {(0, 0, 0): s - hs}
    for ax in range(3):
        nxt = {}
        for key, q in pieces.items():
            for i in range(counts[ax]):
                r = q
                nv = [0, 0, 0]
                nv[ax] = 1
                if i:
                    r = r.trim_by_plane(nv, b[ax] + dims[ax] * i / counts[ax])
                if i < counts[ax] - 1:
                    nv[ax] = -1
                    r = r.trim_by_plane(nv, -(b[ax] + dims[ax] * (i + 1) / counts[ax]))
                if not r.is_empty():
                    kk = list(key)
                    kk[ax] = i
                    nxt[tuple(kk)] = r
        pieces = nxt
    names = lambda k: " ".join(x for x in (f"x{k[0] + 1}" if counts[0] > 1 else "", f"y{k[1] + 1}" if counts[1] > 1 else "", f"z{k[2] + 1}" if counts[2] > 1 else "") if x) or "model"
    parts = []
    for k, q in sorted(pieces.items(), key=lambda t: t[0][::-1]):
        parts.append(Part(f"piece {names(k)}", q, p.base_color, f"piece {names(k)}"))
    if pegs:
        one = S.soft(S.circle(p.peg), p.peg * 2.4, .6, True)
        parts += [Part("peg", one, p.base_color, f"peg {i + 1}") for i in range(pegs)]
        notes.append(f"Glue the {pegs} pegs into the holes to line the pieces up.")
    elif p.peg:
        notes.append("The cut faces are too thin for pegs, so there are none.")
    notes.append("x counts from left to right, y from front to back and z from the bottom up.")
    return Build(parts, notes)


def _slice_at(s: M, ax: int, x: float) -> C:
    """Cross-section in the plane across an axis, in the coordinates of the other two axes."""
    if ax == 2:
        return s.slice(x)
    m = np.zeros((3, 4))
    o = [j for j in range(3) if j != ax]
    m[0, o[0]] = m[1, o[1]] = m[2, ax] = 1
    if np.linalg.det(m[:, :3]) < 0:
        m[2, ax], x = -1, -x
    return s.transform(m).slice(x)


def _peg_spots(c: C, d: float) -> list:
    room = grow(c, -(d / 2 + 1.6)) if not c.is_empty() else c
    out = []
    for q in sorted((room.decompose() if not room.is_empty() else []), key=lambda q: -q.area())[:4]:
        x0, y0, x1, y1 = q.bounds()
        long_x = x1 - x0 >= y1 - y0
        tries = [.25, .75] if max(x1 - x0, y1 - y0) > d * 3 else [.5]
        for f in tries:
            strip = q ^ (rect(.2, 9999).translate((x0 + (x1 - x0) * f, 0)) if long_x else rect(9999, .2).translate((0, y0 + (y1 - y0) * f)))
            if strip.is_empty():
                continue
            b = max(strip.decompose(), key=lambda r: r.area()).bounds()
            out.append(((b[0] + b[2]) / 2, (b[1] + b[3]) / 2))
    return out


@tool("hollow_model", "Hollow a model", "change", "Empties the inside to save filament, with an open bottom or drain holes.",
      [MODEL, num("wall", "Wall", 2.4, .8, 20, step=.2), pick("opening", "Opening", "bottom", [("bottom", "Open bottom"), ("holes", "Two small drain holes"), ("none", "Sealed inside")]), num("hole", "Hole width", 5, 2, 40, show_if={"opening": ["holes"]}), BASE],
      "shell light cast resin cavity", ("Make It Wearable", "Make It a Potion"))
def hollow_model(p):
    s, notes = opened(p)
    room = S.shrink(s, p.wall)
    if room.is_empty():
        raise ValueError("there is no space inside at that wall thickness; use a thinner wall")
    before = s.volume()
    out = s - room
    b = room.bounding_box()
    if p.opening == "bottom":
        base = room.slice(b[2] + max(1.0, (b[5] - b[2]) * .03))
        out -= ext(base, b[2] + max(1.0, (b[5] - b[2]) * .03) + 1.01, -1)
    elif p.opening == "holes":
        base = room.slice(b[2] + 1)
        spots = _peg_spots(base, p.hole)[:2] or [((b[0] + b[3]) / 2, (b[1] + b[4]) / 2)]
        out -= join(*[S.cyl(p.hole, b[2] + 4, z=-1).translate((*q, 0)) for q in spots])
    saved = 1 - out.volume() / before
    return Build([Part("model", out, p.base_color)], notes + [f"It uses {saved:.0%} less plastic than a solid one.", "Roofs inside may need tree supports. Turn the model so the opening faces down or sideways."])


@tool("make_wearable", "Make it wearable", "change", "Turns a head or mask model into something you can wear, with a neck hole and eye holes.",
      [MODEL, num("wide", "Resize so it is this wide", 230, 60, 500, help="A helmet that fits most adults is about 220 to 250 mm wide outside."), num("wall", "Wall", 3, 1.6, 10, step=.2), num("neck_w", "Neck hole width", 180, 0, 400), num("neck_d", "Neck hole depth", 210, 0, 400),
       num("eye", "Eye hole size", 40, 0, 120, help="0 for none."), num("eye_up", "Eyes, height from the bottom", 55, 5, 95, "%", step=1), num("eye_apart", "Distance between eyes", 66, 30, 160), pick("split", "Pieces", "2", [("1", "One piece"), ("2", "Front and back")]), BASE],
      "cosplay helmet mask costume head", ("Make It Wearable",))
def make_wearable(p):
    s, notes = opened(p)
    k = p.wide / S.size(s)[0]
    s = s.scale((k, k, k))
    dims = S.size(s)
    room = S.shrink(s, p.wall, max(1.0, max(dims) / 200))
    if room.is_empty():
        raise ValueError("there is no space inside for a head; make it wider or the wall thinner")
    out = s - room
    if p.neck_w and p.neck_d:
        out -= ext(S.circle(1).scale((p.neck_w, p.neck_d)), room.bounding_box()[2] + dims[2] * .12 + 1, -1)
    if p.eye:
        for x in (-1, 1):
            out -= S.stand_up(ext(S.circle(1).scale((p.eye, p.eye * .72)), dims[1])).translate((x * p.eye_apart / 2, 0, dims[2] * p.eye_up / 100))
    parts = [Part("model", out, p.base_color)]
    if p.split == "2":
        parts = [Part("front", out.trim_by_plane((0, -1, 0), 0), p.base_color, "front"), Part("back", out.trim_by_plane((0, 1, 0), 0), p.base_color, "back")]
    b = room.bounding_box()
    girth = math.pi * (3 * ((b[3] - b[0]) + (b[4] - b[1])) - math.sqrt((3 * (b[3] - b[0]) + (b[4] - b[1])) * ((b[3] - b[0]) + 3 * (b[4] - b[1])))) / 2
    return Build(parts, notes + [f"The space inside is about {girth / 10:.0f} cm around at its widest. Leave 3 to 5 cm more than your head for padding.", "The front of the model must face the front of the plate."], ["You cannot see well to the sides. Do not wear it on stairs or near traffic."])


HOLDS = {"can": (66.8, 100), "slim_can": (58.8, 110), "tealight": (39.5, 16), "pencils": (55, 80), "nfc": (25.6, 1.2), "straw": (8.2, 40), "plant": (70, 60), "custom": None, "measure": None}


@tool("make_holder", "Make it hold something", "change", "Cuts a fitted hole into any model for a can, candle, pens, a plant or an exact measure.",
      [MODEL, pick("what", "What it holds", "pencils", [("can", "Drink can"), ("slim_can", "Slim can"), ("tealight", "Battery tea light"), ("pencils", "Pens and pencils"), ("plant", "Small plant"), ("straw", "Straw"), ("nfc", "NFC sticker, from below"), ("measure", "An exact amount (ml)"), ("custom", "My own size")]),
       num("wide", "Hole width", 40, 2, 300, show_if={"what": ["custom", "measure"]}, step=.1), num("deep", "Hole depth", 40, .4, 400, show_if={"what": ["custom"]}, step=.1), num("amount", "Amount", 60, 1, 2000, "ml", show_if={"what": ["measure"]}, step=1, help="A US cup is 237 ml and a tablespoon is 15 ml."),
       num("tall", "Resize to this height first", 0, 0, 500, help="0 keeps the size."), num("across", "Move right", 0, -200, 200), num("back", "Move back", 0, -200, 200), BASE],
      "koozie measuring cup scoop candle vase planter pen potion cavity", ("Koozie Maker", "Measuring Cup Maker", "Make It a Potion", "Bath & Body Works Candle Holder", "NFC Tag Maker"))
def make_holder(p):
    s, notes = opened(p)
    if p.tall:
        k = p.tall / S.size(s)[2]
        s = s.scale((k, k, k))
    W, D, H = S.size(s)
    d, deep = HOLDS[p.what] or (p.wide, p.deep)
    if p.what == "measure":
        deep = p.amount * 1000 / (math.pi * d * d / 4)
    if p.what == "nfc":
        cut = S.cyl(d, deep, z=-.01).translate((p.across, p.back, 0))
        notes.append("Stick the tag into the round recess underneath.")
    else:
        # measure depth from the lowest point of the rim, so a full hole holds the full amount
        ring_ = s ^ (S.cyl(d + 3, H + 2, z=-1) - S.cyl(d, H + 4, z=-2)).translate((p.across, p.back, 0))
        if ring_.is_empty():
            raise ValueError("the hole is outside the model")
        m = S.to_trimesh(s)
        a = np.linspace(0, 2 * math.pi, 48, endpoint=False)
        o = np.column_stack([p.across + (d / 2 + 1) * np.cos(a), p.back + (d / 2 + 1) * np.sin(a), np.full(48, H + 5)])
        hit, ray, _ = m.ray.intersects_location(o, np.tile([0, 0, -1.0], (48, 1)))
        z = np.zeros(48)
        np.maximum.at(z, ray, hit[:, 2])
        rim = float(z.min())
        if rim - deep < 1.2:
            need = (deep + 1.2) / max(rim, .1)
            need = max(need, (d + 4) / min(W, D))
            if need > 6:                         # the rim runs over an edge, so its height says nothing
                raise ValueError("the top of the model is too narrow for that hole. Make the model bigger, move the hole, or pick something smaller to hold")
            raise ValueError(f"the model is not big enough for that hole. Resize it to about {H * need:.0f} mm tall and try again")
        cut = S.cyl(d, H + 10, z=rim - deep).translate((p.across, p.back, 0))
        notes.append(f"The hole is {d:g} mm wide and {deep:.1f} mm deep.")
    out = s - cut
    warn = []
    if p.what == "measure":
        warn.append("It is for dry goods and crafts. Printed plastic is hard to clean, so do not use it for wet food.")
    if len([b for b in out.decompose() if b.volume() > 5]) > 1:
        warn.append("The hole cuts the model apart. Move the hole or make the model bigger.")
    return Build([Part("model", out, p.base_color)], notes, warn)


def _highest(v):
    """The highest corner; of equals, the one furthest left and then to the front."""
    q = np.round(v, 3)
    return v[np.lexsort((q[:, 1], q[:, 0], -q[:, 2]))[0]]


@tool("mold", "Mold maker", "change", "A two-part mold around your model for casting soap, wax, plaster or silicone.",
      [MODEL, pick("style", "Type", "two", [("two", "Two halves with a pour hole"), ("open", "Open tray for flat-backed models")]), num("tall", "Resize to this height first", 0, 0, 300, help="0 keeps the size."), num("wall", "Mold wall", 8, 3, 30), num("pour", "Pour hole width", 10, 3, 60, show_if={"style": ["two"]}), num("fit", "Key gap", .3, .1, 1, step=.05, advanced=True), BASE],
      "cast silicone soap candle wax plaster resin concrete", ("Mold Maker",))
def mold(p):
    s, notes = opened(p)
    if p.tall:
        k = p.tall / S.size(s)[2]
        s = s.scale((k, k, k))
    W, D, H = S.size(s)
    w = p.wall
    if p.style == "open":
        tray = S.box(W + 2 * w, D + 2 * w, H + w, 3) - s.rotate((180, 0, 0)).translate((0, 0, H + w))
        tray -= ext(s.slice(.05).mirror((0, 1)), 1, H + w - .06)
        return Build([Part("mold", tray, p.base_color)], notes + ["The flat back of the model is the open side.", "Use a release spray. A stiff mold only lets go of soft castings, or shapes that get wider toward the opening."])
    block = S.box(W + 2 * w, D + 2 * w, H + 2 * w, 3).translate((0, 0, -w))
    block -= s
    top = H + w
    # start the pour hole at the highest point of the model
    v = S.to_trimesh(s).vertices
    tip = _highest(v)
    block -= join(S.cyl(p.pour, w + 3, z=H - 2), S.cyl(p.pour, w * .7, p.pour * 2, z=top - w * .7 + .01)).translate((tip[0], 0, 0))
    away = v[(v[:, 2] > H * .6) & (np.abs(v[:, 0] - tip[0]) > p.pour * 1.5)]
    if len(away):
        vent = _highest(away)
        block -= S.cyl(2, H + 2 * w, z=float(vent[2]) - .5).translate((vent[0], 0, 0))
    front, back = block.trim_by_plane((0, -1, 0), 0), block.trim_by_plane((0, 1, 0), 0)
    r = min(w * .45, 5)
    for x in (-1, 1):
        for z in (-w / 2, H + w / 2):
            at = (x * (W / 2 + w / 2), 0, z)
            front = join(front, S.ball(2 * r, 32).translate(at) ^ S.box(9999, 9999, 9999, z=-4000).translate((0, 4999.5 - .5, 0)))
            back -= S.ball(2 * r + 2 * p.fit, 32).translate(at)
    notes += ["Clamp the halves with rubber bands, seal the seam with tape or clay, then pour.", "Use a release spray, and a flexible casting material if the shape has undercuts."]
    return Build([Part("front half", front.rotate((90, 0, 0)), p.base_color, "front half"), Part("back half", back.rotate((-90, 0, 0)), p.base_color, "back half")], notes, ["Do not use printed molds for food or for hot metal."])


@tool("any_model", "Any model", "change", "Prints a model you already have, at the size and number you pick.",
      [MODEL, num("tall", "Height", 0, 0, 500, help="0 keeps the size."), whole("copies", "How many", 1, 1, 30), BASE],
      "copy copies several scale resize stl 3mf import", ())
def any_model(p):
    s, notes = opened(p)
    if p.tall:
        k = p.tall / S.size(s)[2]
        s = s.scale((k, k, k))
    return Build([Part("model" if p.copies == 1 else f"model {i + 1}", s, p.base_color, f"model {i + 1}") for i in range(p.copies)], notes)


@tool("flat_base", "Flat bottom", "change", "Slices the bottom flat so a model stands up, and can add dangling legs to sit on a shelf.",
      [MODEL, num("cut", "Cut this much off the bottom", 1, 0, 300, step=.1), num("tall", "Resize to this height first", 0, 0, 500, help="0 keeps the size."), yes("plinth", "Add a round base under it"), yes("legs", "Add dangling legs"), num("leg", "Leg length", 35, 10, 120, show_if={"legs": [True]}), num("apart", "Distance between legs", 22, 8, 150, show_if={"legs": [True]}), color("base_color", "Color", "#8ecae6"), color("ink_color", "Leg color", "#fb8500")],
      "stand shelf sitter level cut stable legs", ("Shelf Sitter Maker",))
def flat_base(p):
    s, notes = opened(p)
    if p.tall:
        k = p.tall / S.size(s)[2]
        s = s.scale((k, k, k))
    if p.cut >= S.size(s)[2] * .9:
        raise ValueError("that would cut almost all of it away")
    s = S.center(s.trim_by_plane((0, 0, 1), p.cut)) if p.cut else s
    W, D, H = S.size(s)
    foot = s.slice(.05)
    parts = [Part("model", s, p.base_color, "model")]
    if p.plinth:
        r = max(math.hypot(*np.abs(q).max(0)) for q in foot.to_polygons())
        parts[0].solid = join(s.translate((0, 0, 2.9)), S.soft(S.circle(2 * r + 6), 3, .6))
    if p.legs:
        L = p.leg
        d = max(6, min(L * .3, p.apart * .8))
        hole = 4.0
        for i, x in enumerate((-p.apart / 2, p.apart / 2)):
            strip = foot ^ rect(1, 9999).translate((x, 0))
            if strip.is_empty():
                raise ValueError("the legs are too far apart for this model")
            y = strip.bounds()[1]
            parts[0].solid -= S.bore(hole + .3, 16, "y").translate((x, y + 7, 6 + (3 if p.plinth else 0)))
            shin = S.C.batch_hull([S.circle(d), S.circle(d * .8).translate((0, -L))])
            shoe = S.C.batch_hull([S.circle(d * .95).translate((0, -L)), S.circle(d * .95).translate((d * .7 * (1 if i else -1), -L))])
            leg = S.soft(join(shin, shoe), d * .6, d * .2, True) - S.cyl(hole + .8, 99, z=-1)
            pin = join(S.cyl(hole * 1.8, 1.6), S.cyl(hole, d * .6 + 8 + 1.6, hole * .94))
            parts += [Part(f"leg {i + 1}", leg, p.ink_color, f"leg {i + 1}"), Part(f"pin {i + 1}", pin, p.ink_color, f"pin {i + 1}")]
        notes.append("Push each pin through a leg and glue only its tip into the model, so that the leg can swing.")
    return Build(parts, notes)


TOO_THIN = "the model is too thin for a joint there; make it bigger or change the number of joints"


@tool("make_flexi", "Make it flexible", "change", "Cuts joints into a long, flat-bottomed model so it wiggles.",
      [MODEL, whole("joints", "Joints", 4, 1, 24), num("gap", "Joint gap", .45, .25, .9, step=.05), pick("along", "Joints go along the", "long", [("long", "Longest way"), ("x", "Left to right"), ("y", "Front to back")]), num("size", "Resize to this length", 0, 0, 320, help="0 keeps the size."), BASE],
      "articulated wiggle print in place dragon snake cut", ("Flexi Cutter",))
def make_flexi(p):
    from .play import _segmented
    s, notes = opened(p)
    dims = S.size(s)
    turn = p.along == "y" or (p.along == "long" and dims[1] > dims[0])
    if turn:
        s = S.center(s.rotate((0, 0, -90)))
    if p.size:
        k = p.size / S.size(s)[0]
        s = s.scale((k, k, k))
    s = s.trim_by_plane((0, 0, 1), .3)
    if s.is_empty():
        raise ValueError(TOO_THIN)
    s = S.center(s)
    b = s.bounding_box()
    # joints need height to work in, so size them from the lowest place they land
    xs = np.linspace(b[0], b[3], p.joints + 2)[1:-1]
    low = min((q.bounding_box()[5] if not (q := s ^ S.box(3, 9999, 9999).translate((x, 0, 0))).is_empty() else 0) for x in xs)
    if low < 6:
        raise ValueError(TOO_THIN)
    parts, n2, warn = _segmented(s, p, b[0], b[3], keep=s, height=low)
    return Build(parts, notes + n2, warn)


@tool("split_colors", "Split colors", "change", "Turns a painted 3MF into one solid part for each color.",
      [upload("model", "model", "Painted 3MF"), num("depth", "How deep the color goes", 1.2, .3, 10, step=.1)], "paint multicolor ams separate parts 3mf", ("Color Splitter",))
def split_colors(p):
    if not p.model.lower().endswith(".3mf"):
        raise ValueError("this needs a 3MF file, because STL files do not store colors")
    parts, warn = [], []
    for i, (v, f, cols) in enumerate(read_painted(p.model)):
        used, count = np.unique(cols, return_counts=True)
        base = used[np.argmax(count)]
        m = trimesh.Trimesh(v, f, process=False)
        body = S.solid_from(v, f)
        piece = f"object {i + 1}"
        for c in used:
            if c == base:
                continue
            skins = []
            idx = np.flatnonzero(cols == c)
            sub = m.face_adjacency[np.isin(m.face_adjacency, idx).all(1)]
            for comp in trimesh.graph.connected_components(sub, nodes=idx, min_len=1):
                try:
                    skins.append(_thick_patch(v, f[comp], m.vertex_normals, p.depth))
                except ValueError:
                    warn.append(f"One small {c} area had a tangled edge and was left in the main color.")
            patch = join(skins) ^ body
            if not patch.is_empty():
                parts.append(Part(f"color {c}", patch, c, piece))
                body -= patch
        parts.append(Part("main color", body, base, piece))
    if len({q.color for q in parts}) == 1:
        warn.append("Only one color was found in that file.")
    return Build(parts, ["Where the paint splits a triangle, the color that covers most of it was used."], sorted(set(warn)))


def _thick_patch(v, faces, normals, depth) -> M:
    used, f = np.unique(faces, return_inverse=True)
    f = f.reshape(-1, 3)
    n = len(used)
    top, bot = v[used] + normals[used] * .02, v[used] - normals[used] * depth
    e = np.vstack([f[:, [0, 1]], f[:, [1, 2]], f[:, [2, 0]]])
    key = {tuple(q) for q in e}
    rim = np.array([q for q in e if (q[1], q[0]) not in key])
    if len(rim) and (np.bincount(rim[:, 0]).max() > 1):
        raise ValueError("pinched edge")
    walls = np.vstack([np.column_stack([rim[:, 1], rim[:, 0], rim[:, 0] + n]), np.column_stack([rim[:, 1], rim[:, 0] + n, rim[:, 1] + n])]) if len(rim) else np.zeros((0, 3), int)
    return S.solid_from(np.vstack([top, bot]), np.vstack([f, f[:, ::-1] + n, walls]))


def _states(code: str) -> dict:
    """Bambu/Orca/Prusa triangle paint: nibbles from the right, four bits each. Returns area share per filament."""
    bits = [int(c, 16) for c in reversed(code)]
    at = 0

    def node(share):
        nonlocal at
        if at >= len(bits):
            return {0: share}
        q = bits[at]
        at += 1
        kids = q & 3
        if not kids:
            st = q >> 2
            if st == 3:
                st = 3 + (bits[at] if at < len(bits) else 0)
                at += 1
            return {st: share}
        out: dict = {}
        for _ in range(kids + 1):
            for k, a in node(share / (kids + 1)).items():
                out[k] = out.get(k, 0) + a
        return out
    return node(1.0)


def read_painted(path: str) -> list:
    """[(vertices, faces, color of each face)] for every mesh in a 3MF."""
    import json
    from lxml import etree
    palette = ["#cccccc", "#e63946", "#457b9d", "#f4a261", "#2a9d8f", "#6a4c93", "#ffd166", "#111111"] + ["#888888"] * 24
    out = []
    try:
        with zipfile.ZipFile(path) as z:
            if sum(i.file_size for i in z.infolist()) > 800_000_000:
                raise ValueError("that 3MF is too large")
            names = z.namelist()
            if "Metadata/project_settings.config" in names:
                try:
                    cols = json.loads(z.read("Metadata/project_settings.config")).get("filament_colour") or []
                    for i, c in enumerate(cols[:16]):
                        if re.match(r"#[0-9a-fA-F]{6}", c):
                            palette[i] = c[:7].lower()
                except (ValueError, AttributeError):
                    pass
            extruder = {}
            if "Metadata/model_settings.config" in names:
                cfg = etree.fromstring(z.read("Metadata/model_settings.config"), etree.XMLParser(resolve_entities=False, no_network=True))
                for el in cfg.iter("object", "part"):
                    for md in el.findall("metadata"):
                        if md.get("key") == "extruder":
                            extruder[el.get("id")] = int(md.get("value") or 1)
            for nm in names:
                if not nm.lower().endswith(".model"):
                    continue
                root = etree.fromstring(z.read(nm), etree.XMLParser(resolve_entities=False, no_network=True, huge_tree=True))
                q = lambda t: "{*}" + t
                groups = {}
                for g in list(root.iter(q("colorgroup"))) + list(root.iter(q("basematerials"))):
                    groups[g.get("id")] = [(c.get("color") or c.get("displaycolor") or "#cccccc")[:7].lower() for c in g]
                for ob in root.iter(q("object")):
                    mesh = ob.find(q("mesh"))
                    if mesh is None:
                        continue
                    v = np.array([[float(e.get(a)) for a in "xyz"] for e in mesh.find(q("vertices"))])
                    base = palette[max(0, extruder.get(ob.get("id"), 1) - 1)]
                    if ob.get("pid") in groups:
                        base = groups[ob.get("pid")][int(ob.get("pindex") or 0)]
                    f, c = [], []
                    for t in mesh.find(q("triangles")):
                        f.append([int(t.get(a)) for a in ("v1", "v2", "v3")])
                        paint = t.get("paint_color") or t.get("mmu_segmentation") or next((x for k, x in t.items() if k.endswith("mmu_segmentation")), None)
                        col = base
                        if paint:
                            st = _states(paint)
                            top = max(st, key=st.get)
                            col = palette[top - 1] if top else base
                        elif t.get("pid", ob.get("pid")) in groups and t.get("p1") is not None:
                            col = groups[t.get("pid", ob.get("pid"))][int(t.get("p1"))]
                        c.append(col)
                    if f:
                        out.append((v, np.array(f), np.array(c)))
    except (zipfile.BadZipFile, etree.XMLSyntaxError, KeyError, IndexError, TypeError) as e:
        raise ValueError("that 3MF could not be read") from None
    if not out:
        raise ValueError("there are no models in that 3MF")
    return out
