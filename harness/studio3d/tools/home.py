"""Home and storage."""
from __future__ import annotations

import math

import numpy as np

from . import shapes as S
from .core import Build, Part, color, num, numbers, pick, tool, whole, words, yes
from .names import FONT, backing, colors
from .shapes import C, M, ext, grow, join, rect

BODY = lambda d="#3d5a80": color("base_color", "Colour", d)
INK = color("ink_color", "Lettering colour", "#ffffff")


def cells(total: float, wall: float, count: int, ratios: list[float]) -> list[tuple[float, float]]:
    """(centre, width) of each compartment along one direction."""
    r = ratios or [1.0] * count
    room = total - wall * (len(r) + 1)
    if room / sum(r) * min(r) < 4:
        raise ValueError("those compartments are too narrow; use fewer, or make it bigger")
    out, x = [], -total / 2 + wall
    for q in r:
        w = room * q / sum(r)
        out.append((x + w / 2, w))
        x += w + wall
    return out


@tool("tray", "Compartment tray", "home", "A tray or drawer organizer with as many compartments as you need.",
      [num("width", "Width", 180, 20, 320), num("depth", "Depth", 120, 20, 320), num("height", "Height", 40, 6, 250), whole("columns", "Columns", 3, 1, 12), whole("rows", "Rows", 2, 1, 12),
       numbers("column_sizes", "Different column sizes", "", .1, 1000, help="Like 1, 2, 1 to make the middle one twice as wide.", advanced=True),
       numbers("row_sizes", "Different row sizes", "", .1, 1000, advanced=True), num("wall", "Wall", 1.6, .8, 6, step=.2), num("corner", "Corner rounding", 6, 0, 40, advanced=True),
       num("cup", "Round cup holder", 0, 0, 120, help="Width of a cup or dip bowl to hold in the middle. 0 for none.", advanced=True), yes("scoop", "Curved fronts, easy to grab from"),
       words("text", "Label", "", 30), FONT, BODY(), INK],
      "drawer organizer desk purse bathroom makeup snack pencil storage divider box bin", ("Storage Tray Generator", "Storage Drawer Organizer", "Drawer Organizer", "Purse Organizer", "Snack Tray Maker", "Bathroom Organizer"))
def tray(p):
    w, d, h, t = p.width, p.depth, p.height, p.wall
    floor = 1.2
    body = S.soft(rect(w, d, p.corner), h, min(.6, t * .3))
    for x, cw in cells(w, t, p.columns, p.column_sizes or []):
        for y, cd in cells(d, t, p.rows, p.row_sizes or []):
            hole = S.box(cw, cd, h + 1, max(.8, min(p.corner - t, cw / 2 - .1, cd / 2 - .1)), floor)
            if p.scoop:
                r = min(h - floor - 1, cd * .45)
                curve = ext(rect(r, r).translate((r / 2, r / 2)) - S.circle(2 * r).translate((r, r)), cw + 2)      # corner fillet along the front
                hole -= curve.rotate((90, 0, 90)).translate((x * 0 - cw / 2 - 1, -cd / 2, floor))
            body -= hole.translate((x, y, 0))
    if p.cup:
        if p.cup + 2 * t > min(w, d):
            raise ValueError("that cup does not fit in the tray")
        body = join(body, S.cyl(p.cup + 1 + 2 * t, h)) - S.cyl(p.cup + 1, h + 1, z=floor)
    parts = [Part("tray", body, p.base_color)]
    if p.text.strip():
        ink = S.stand_up(ext(S.text(p.text, min(h * .5, 18), p.font, max_w=w * .8, max_h=h - 5), .8)).translate((0, -d / 2 + .01, h / 2))
        parts.append(Part("label", ink, p.ink_color))
    return Build(parts)


@tool("stacking_bin", "Stacking bin", "home", "An open-front bin that stacks on others like it.",
      [num("width", "Width", 110, 40, 300), num("depth", "Depth", 140, 40, 300), num("height", "Height", 80, 30, 250), whole("sections", "Sections", 1, 1, 6), num("opening", "Front opening", 55, 0, 85, unit="%", step=5),
       num("wall", "Wall", 2, 1.2, 5, step=.2), words("text", "Label", "", 24), FONT, BODY("#e76f51"), INK],
      "parts screws garage lego workshop storage", ("Stacking Bin Builder",))
def stacking_bin(p):
    w, d, h, t = p.width, p.depth, p.height, p.wall
    lip, foot = 4, 4
    body = S.box(w, d, h, 4) - S.box(w - 2 * t, d - 2 * t, h, 2.5, t + foot - 2)
    for i in range(1, p.sections):
        body = join(body, S.box(t, d - t, h - lip - .5).translate((-w / 2 + i * w / p.sections, 0, 0)))
    front_h = h * (1 - p.opening / 100)
    cut = S.poly([(-d / 2 - 1, front_h), (-d / 2 + t + 1, front_h), (-d / 2 + min(h * p.opening / 100, d * .45) + t, h + 1), (-d / 2 - 1, h + 1)])
    body -= ext(cut, w + 2).rotate((90, 0, 90)).translate((-w / 2 - 1, 0, 0))
    # the foot is smaller than the rim, so the next bin drops inside it
    g = t + .35
    ring_ = S.box(w + 1, d + 1, foot) - S.slab(w - 2 * g - 2, d - 2 * g - 2, 2, 0, w - 2 * g, d - 2 * g, 2, foot - 1.5) - S.slab(w - 2 * g, d - 2 * g, 2, foot - 1.5, w + 1, d + 1, 4, foot + .4)
    body -= ring_
    parts = [Part("bin", body, p.base_color)]
    if p.text.strip() and front_h > 12:
        ink = S.stand_up(ext(S.text(p.text, front_h * .4, p.font, max_w=w * .8, max_h=front_h - foot - 5), .8)).translate((0, -d / 2 + .01, (front_h + foot) / 2))
        parts.append(Part("label", ink, p.ink_color))
    return Build(parts)


# Gridfinity is an open standard by Zack Freedman (MIT): 42 mm squares, 7 mm height steps.
G = 42.0


def _foot(extra=0.0):
    e = extra
    return join(S.slab(35.6 + e, 35.6 + e, .8 + e / 2, 0, 37.2 + e, 37.2 + e, 1.6 + e / 2, .8), S.slab(37.2 + e, 37.2 + e, 1.6 + e / 2, .799, 37.2 + e, 37.2 + e, 1.6 + e / 2, 2.6),
                S.slab(37.2 + e, 37.2 + e, 1.6 + e / 2, 2.599, 41.5 + e, 41.5 + e, 3.75 + e / 2, 4.75))


@tool("grid_bin", "Grid bin or base", "home", "Bins and base plates that fit the popular 42 mm Gridfinity system.",
      [pick("what", "What to make", "bin", [("bin", "Bin"), ("base", "Base plate")]), whole("columns", "Squares wide", 2, 1, 7), whole("rows", "Squares deep", 1, 1, 7), whole("height", "Height in 7 mm steps", 6, 2, 30, show_if={"what": ["bin"]}),
       whole("dividers", "Compartments", 2, 1, 12, show_if={"what": ["bin"]}), yes("lip", "Stacking rim", True, show_if={"what": ["bin"]}), yes("magnets", "Magnet holes (6 x 2 mm)"), words("text", "Label", "", 24, show_if={"what": ["bin"]}), FONT, BODY("#457b9d"), INK],
      "gridfinity modular drawer workshop organizer system", ("Modular Storage Builder",))
def grid_bin(p):
    nx, ny = p.columns, p.rows
    spots = [((i - (nx - 1) / 2) * G, (j - (ny - 1) / 2) * G) for i in range(nx) for j in range(ny)]
    W, D = nx * G - .5, ny * G - .5
    mags = [(x + sx * 13, y + sy * 13) for x, y in spots for sx in (-1, 1) for sy in (-1, 1)]
    if p.what == "base":
        low = 2.8 if p.magnets else 0
        sock = join(*[_foot(.5).translate((x, y, low)) for x, y in spots])
        b = S.box(nx * G, ny * G, 4.65 + low, 4) - sock
        if p.magnets:
            b -= join(*[S.cyl(6.3, 9, z=.5).translate((x, y, 0)) for x, y in mags])
            b -= join(*[S.cyl(18, 9, z=-1).translate((x, y, 0)) for x, y in spots])
        else:
            b -= join(*[S.box(36.1, 36.1, 9, 1, -1).translate((x, y, 0)) for x, y in spots])
        return Build([Part("base", b, p.base_color)], ["Press 6 x 2 mm magnets into the holes with a drop of glue."] if p.magnets else [])
    h = p.height * 7
    body = join(*[_foot().translate((x, y, 0)) for x, y in spots], S.box(W, D, h - 4.75, 3.75, 4.74))
    if p.dividers * 8 > W:
        raise ValueError("that is too many compartments for this width")
    t = 1.2
    for x, cw in cells(W, t, p.dividers, []):
        body -= S.box(cw, D - 2 * t, h, 2.5, 7).translate((x, 0, 0))
    if p.lip:
        rim = S.box(W, D, 4.4, 3.75, h - .01)
        rim -= join(S.slab(W - 5.2, D - 5.2, 1.2, h - .1, W - 3.8, D - 3.8, 1.9, h + .7), S.slab(W - 3.8, D - 3.8, 1.9, h + .69, W - 3.8, D - 3.8, 1.9, h + 2.5), S.slab(W - 3.8, D - 3.8, 1.9, h + 2.49, W + .3, D + .3, 3.9, h + 4.5))
        ledge = S.box(W, D, 3, 3.75, h - 2.99) - S.slab(W - 2 * t, D - 2 * t, 2.5, h - 3.01, W - 5.2, D - 5.2, 1.2, h + .02)
        body = join(body, rim, ledge)
    if p.magnets:
        body -= join(*[S.cyl(6.3, 2.2, z=-.01).translate((x, y, 0)) for x, y in mags])
    parts = [Part("bin", body, p.base_color)]
    if p.text.strip():
        parts.append(Part("label", S.stand_up(ext(S.text(p.text, min(12, h * .4), p.font, max_w=W * .85, max_h=h - 12), .6)).translate((0, -D / 2 + .01, h / 2 + 2)), p.ink_color))
    return Build(parts, ["Lettering sticks out 0.6 mm, so leave a gap in front of it or turn the label to the side."] if p.text.strip() else [])


@tool("hinged_box", "Hinged box", "home", "A box with a lid that prints already joined, with a click-shut catch.",
      [num("width", "Inside width", 80, 25, 200), num("depth", "Inside depth", 55, 20, 140), num("height", "Inside height", 30, 10, 120), num("wall", "Wall", 2, 1.4, 5, step=.2), num("gap", "Hinge gap", .4, .2, .8, step=.05, advanced=True),
       words("text", "Words on the lid", "", 30), FONT, *colors("#264653", "#e9c46a")],
      "case container lid clasp print in place gift jewellery", ("Hinged Box Maker",))
def hinged_box(p):
    t, g = p.wall, p.gap
    W, D = p.width + 2 * t, p.depth + 2 * t
    H = p.height / 2 + t                            # two equal halves, so both rims meet at the hinge's axis
    pin, away = 6.5, 6.5 / 2 + 1.2                  # hinge barrel, and how far each half stands off its axis
    tub = S.box(W, D, H, 4) - S.box(p.width, p.depth, 999, 2.5, t)
    half = {-1: tub.translate((0, -D / 2 - away, 0)), 1: tub.translate((0, D / 2 + away, 0))}
    n, seg = 5, W * .8 / 5
    cone = lambda extra: S.cyl(4 + 2 * extra, 2 + extra * .5, .6 + 2 * extra, seg=40).rotate((0, 90, 0))
    for i in range(n):
        side, x0, ln = (1 if i % 2 else -1), -W * .4 + i * seg + g / 2, seg - g
        roll = S.cyl(pin, ln, seg=48).rotate((0, 90, 0)).translate((x0, 0, H))
        # the arm slopes up from the wall, so it prints without support
        arm = M.batch_hull([roll, S.box(ln, .8, max(H - .5 - max(.2, H - pin * 1.6 - 1), .5), z=max(.2, H - pin * 1.6 - 1)).translate((x0 + ln / 2, side * (away + .8), 0))])
        # keep the arm under the rim, or it holds the other half open
        arm -= S.box(W * 2, 40, 40, z=H - .05).translate((0, side * (away - .4 + 20), 0))
        if i < n - 1:
            arm = join(arm, cone(0).translate((x0 + ln - .01, 0, H)))
        if i:
            arm -= cone(g * .75).translate((x0 - g * .9, 0, H))
        half[side] = join(half[side], arm)
    # catch: a springy tab on the lid with a bump, and a groove on the base
    tab = min(18, W * .35)
    prof = S.poly([(0, H - 6), (2, H - 4), (2, H + 7), (.4, H + 7), (-.75, H + 5.2), (.4, H + 3.6), (.4, H), (0, H)])
    half[1] = join(half[1], ext(prof, tab).rotate((90, 0, 90)).translate((-tab / 2, D + away - .01, 0)))
    groove = S.poly([(-.1, H - 7.3), (1, H - 5.4), (-.1, H - 3.3)])
    half[-1] -= ext(groove, tab + 2).rotate((90, 0, 90)).translate((-tab / 2 - 1, -D - away, 0))
    if not (half[1] ^ half[-1]).is_empty():
        raise ValueError("the hinge would fuse at that size; use a bigger hinge gap")
    parts = [Part("base", half[-1], p.base_color), Part("lid", half[1], p.base_color)]
    if p.text.strip():
        letters = ext(S.text(p.text, 14, p.font, max_w=W * .8, max_h=D * .7).mirror((1, 0)), .6).translate((0, D / 2 + away, 0))
        parts[1].solid -= letters
        parts.append(Part("lettering", letters, p.ink_color))
    return Build(parts, ["Print it open, as it lies. When it is cool, work the hinge back and forth to free it.", "If the hinge sticks, raise the hinge gap to 0.5 mm."])


@tool("lidded_box", "Gift box with lid", "home", "A box in any shape with a lid that presses on.",
      [pick("shape", "Shape", "rounded", ["rounded", "circle", "square", "heart", "star", "hexagon", "flower", "stocking", "tree", "house", "cat", "bear", "cloud", "paw", "bone", "shield"]),
       num("width", "Width", 90, 25, 280), num("depth", "Depth", 0, 0, 280, help="0 keeps the shape's normal proportions."), num("height", "Height", 40, 10, 200), num("wall", "Wall", 1.8, 1, 5, step=.2),
       num("fit", "Lid gap", .25, .05, .8, step=.05, advanced=True), words("text", "Words on the lid", "", 30), FONT, *colors("#9b2226", "#fefae0")],
      "present jewellery stocking heart container keepsake", ("Stocking Box Maker", "Stackable Canister Maker"))
def lidded_box(p):
    c = S.shape(p.shape, p.width, p.depth or None, True if p.depth else None)
    c = grow(grow(c, 1), -1)
    t = p.wall
    inner = grow(c, -t)
    if inner.is_empty() or len(inner.decompose()) > 1:
        raise ValueError("that shape gets too thin to be a box at this size; make it bigger or pick another shape")
    box = ext(c, p.height) - ext(inner, p.height, t)
    lip = 6
    lid = join(S.soft(c, t + 1, .8), ext(grow(inner, -p.fit) - grow(inner, -p.fit - 1.4), lip, 0).translate((0, 0, -lip)))
    lid = lid.rotate((180, 0, 0)).translate((0, 0, t + 1)) if not p.text.strip() else lid
    parts = [Part("box", box, p.base_color, "box")]
    if p.text.strip():      # lettering must face up, so the lip becomes its own piece
        from .names import plate_room
        w, h, at = plate_room(c, 3)
        parts += [Part("lid", S.soft(c, t + 1, .8), p.base_color, "lid"), Part("lettering", ext(S.text(p.text, 60, p.font, max_w=w, max_h=h).translate(at), .8 + .05, t + .95), p.ink_color, "lid"),
                  Part("lid rim", ext((grow(inner, -p.fit) - grow(inner, -p.fit - 1.4)).mirror((1, 0)), lip), p.base_color, "lid rim")]
        return Build(parts, ["Glue the thin rim under the lid. It lets the lettering print facing up."])
    return Build(parts + [Part("lid", lid, p.base_color, "lid")])


@tool("screw_jar", "Screw-top jar", "home", "Round jars with threads that stack into each other, and a matching lid.",
      [num("width", "Width", 70, 30, 200), num("height", "Height of each jar", 50, 20, 200), whole("jars", "Jars in the stack", 1, 1, 6), num("wall", "Wall", 2.4, 1.6, 6, step=.2), pick("texture", "Outside", "smooth", ["smooth", "ribs", "facets"]),
       num("fit", "Thread gap", .5, .2, 1.2, step=.05, advanced=True), words("text", "Label", "", 24), FONT, *colors("#6a994e")],
      "canister container threaded pill bead snack stackable", ("Stackable Canister Maker",))
def screw_jar(p):
    W, H, t = p.width, p.height, p.wall
    pitch, tl, dep = 4.0, 9.0, 1.5
    neck = W - 2 * t - 1
    inner = neck - 2 * dep - 2 * t
    if inner < 12:
        raise ValueError("that jar is too narrow for its threads; make it wider or the wall thinner")

    def outer(h):
        if p.texture == "facets":
            return S.prism(16, W, h)
        c = S.circle(W)
        if p.texture == "ribs":
            c -= join(*S.polar(S.circle(2.4, 16).translate((0, W / 2 + .5)), int(W * .5)))
        return ext(c, h)
    male = S.thread(neck, pitch, tl, dep)
    hole = lambda extra=0.0: S.thread(neck + p.fit, pitch, tl + 2 + extra, dep, lead_in=False)
    socket = join(hole(), S.slab(neck + p.fit + .4, neck + p.fit + .4, 999, -.01, neck - 2, neck - 2, 999, 1.6))
    parts = []
    for i in range(p.jars):
        stacked = i > 0
        floor = tl + 2 + t + 1 if stacked else t
        h = H + (tl + 2 if stacked else 0)
        body = join(outer(h), male.translate((0, 0, h - .01)))
        roof = (W - 2 * t - inner) / 2                # 45 degree shoulder up to the neck
        cav = join(S.cyl(W - 2 * t - 1, h - floor - roof, z=floor), S.cyl(W - 2 * t - 1, roof, inner, z=h - roof - .01), S.cyl(inner, tl + 5, z=h - .02))
        body -= cav
        if stacked:
            body -= socket
        name = f"jar {i + 1}" if p.jars > 1 else "jar"
        parts.append(Part(name, body, p.base_color, name))
        if p.text.strip() and i == 0:
            ink = S.wrap(ext(S.text(p.text, H * .3, p.font, max_w=W * 1.3, max_h=H * .6), 1.4), W / 2 - .6).translate((0, 0, H / 2))
            parts[-1].solid -= ink
            parts.append(Part("label", ink, p.ink_color, name))
    lid = outer(tl + 2 + t) - socket.rotate((180, 0, 0)).translate((0, 0, tl + 2 + t + .01))
    parts.append(Part("lid", lid, p.base_color, "lid"))
    return Build(parts, ["Print the threads without supports."] + (["Stacked jars have a screw socket in the bottom. Its flat roof prints as a bridge."] if p.jars > 1 else []))


@tool("drawers", "Drawer unit", "home", "A cabinet with sliding drawers, for the desktop or screwed under it.",
      [pick("mount", "Where it goes", "desk", [("desk", "On the desk"), ("under", "Screwed under a desk")]), num("width", "Drawer inside width", 100, 40, 290), num("depth", "Drawer inside depth", 110, 40, 290), num("height", "Drawer inside height", 35, 12, 120),
       whole("drawers", "Drawers", 2, 1, 6), num("wall", "Wall", 2, 1.2, 4, step=.2), num("gap", "Sliding gap", .5, .2, 1.2, step=.05, advanced=True), words("labels", "Labels", "", 120, help="One for each drawer, with | between them."), FONT, *colors("#8d99ae", "#f8f9fa"),
       color("drawer_color", "Drawer colour", "#fca311")],
      "under desk cabinet storage tower slide rail pull", ("Under-Desk Drawer Maker", "Storage Tower Builder"))
def drawers(p):
    t, g = p.wall, p.gap
    ow, od, oh = p.width + 2 * t, p.depth + 2 * t, p.height + t
    W, D = ow + 2 * g + 2 * t, od + g + t
    n = p.drawers
    H = n * (oh + 2 * g + t) + t
    cab = S.box(W, D, H, .8)
    for i in range(n):
        cab -= S.box(ow + 2 * g, D, oh + 2 * g).translate((0, -t, t + i * (oh + 2 * g + t)))
    if p.mount == "under":
        for s in (-1, 1):
            wing = S.box(18, D, 4, 1).translate((s * (W / 2 + 8), 0, H - 4))
            for y in (-D * .35, D * .35):
                wing -= join(S.cyl(4.4, 9), S.cyl(4.4, 2.3, 9, z=0).rotate((180, 0, 0)).translate((0, 0, 2.2))).translate((s * (W / 2 + 10), y, H - 5))
            cab = join(cab, wing, ext(S.poly([(0, 0), (9, 9), (0, 9)] if s > 0 else [(0, 0), (-9, 9), (0, 9)]), D).rotate((90, 0, 0)).translate((s * (W / 2 - .5), D / 2, H - 12)))
    cab = cab.rotate((90, 0, 0))                    # prints standing on its back, open side up
    parts = [Part("cabinet", cab.rotate((180, 0, 0)), p.base_color, "cabinet")]
    labels = [x.strip() for x in p.labels.split("|")] if p.labels.strip() else []
    for i in range(n):
        dr = S.box(ow, od, oh, 2) - S.box(p.width, p.depth, oh, 1.5, t)
        pull = ext(S.poly([(0, 0), (-9, 9), (-9, 12), (0, 12)]), min(40, ow * .4)).rotate((90, 0, 90)).translate((-min(40, ow * .4) / 2, -od / 2 + .05, oh * .5 - 8))
        dr = join(dr, pull.trim_by_plane((0, 0, 1), 0))
        nm = f"drawer {i + 1}"
        parts.append(Part(nm, dr, p.drawer_color, nm))
        if i < len(labels) and labels[i]:
            lt = S.text(labels[i], oh * .22, p.font, max_w=ow * .85, max_h=oh * .28)
            parts.append(Part(f"label {i + 1}", S.stand_up(ext(lt, .6)).translate((0, -od / 2 + .01, oh * .82)), p.ink_color, nm))
    return Build(parts, ["The cabinet prints on its back with the opening facing up."] + (["Screw it up through the two side wings. Check that the screws are shorter than the desk top."] if p.mount == "under" else []))


@tool("swing_tower", "Swing-out tower", "home", "A stack of trays that swing out round one post.",
      [num("size", "Tray size", 90, 40, 200), num("height", "Tray height", 22, 10, 80), whole("trays", "Trays", 4, 1, 10), num("wall", "Wall", 1.8, 1.2, 4, step=.2), num("fit", "Post gap", .4, .15, 1, step=.05, advanced=True), words("labels", "Labels", "", 120, help="One for each tray, with | between them."), FONT,
       *colors("#5f0f40", "#ffffff"), color("tray_color", "Tray colour", "#fb8b24")],
      "storage rotating drawers beads jewellery screws", ("Storage Tower Builder",))
def swing_tower(p):
    s, h, t = p.size, p.height, p.wall
    post, eye = 9, 17
    c = s / 2 - eye * .15
    at = (c, c)
    total = p.trays * (h + .6) + 3
    base = join(S.box(s, s, 5, 8), S.cyl(eye + 4, 5).translate((*at, 0))) - S.prism(6, post + .15, 9).translate((*at, 1.2))
    rod = S.cyl(post, total + 8)
    hexend = S.prism(6, post, 4)
    rod = join(rod.trim_by_plane((0, 0, 1), 3.9), hexend, S.cyl(post, .5, z=3.8))
    top = S.soft(S.circle(eye), 12, 2) - S.prism(6, post + .3, 1) - S.cyl(post + .25, 8, z=-1)
    labels = [x.strip() for x in p.labels.split("|")] if p.labels.strip() else []
    parts = [Part("base", base, p.base_color, "base"), Part("post", rod, p.base_color, "post"), Part("cap", top.rotate((180, 0, 0)).translate((0, 0, 12)), p.base_color, "cap")]
    for i in range(p.trays):
        tr = join(S.box(s, s, h, 8) - S.box(s - 2 * t, s - 2 * t, h, 6.5, t), S.cyl(eye, h).translate((*at, 0))) - S.cyl(post + 2 * p.fit, h * 3, z=-1).translate((*at, 0))
        nm = f"tray {i + 1}"
        parts.append(Part(nm, tr, p.tray_color, nm))
        if i < len(labels) and labels[i]:
            parts.append(Part(f"label {i + 1}", S.stand_up(ext(S.text(labels[i], h * .42, p.font, max_w=s * .7, max_h=h - 5), .6)).translate((-eye * .2, -s / 2 + .01, h / 2)), p.ink_color, nm))
    warn = ["The post is tall and thin. Print it lying down, or add a wide brim."] if total > 90 else []
    return Build(parts, ["Glue the post into the base, drop the trays on, then push the cap on top."], warn)


@tool("dispenser", "Gravity dispenser", "home", "Fill it from the top and take items from the bottom.",
      [num("item_width", "Item width", 35, 5, 180), num("item_height", "Item height or thickness", 20, 3, 100), num("item_depth", "Item depth", 35, 5, 150), num("height", "Total height", 160, 50, 300), num("wall", "Wall", 2, 1.2, 5, step=.2), yes("window", "See-through slot in the front", True), yes("holes", "Screw holes in the back", True), BODY("#118ab2")],
      "battery tea bag pod candy feeder wall", ("Gravity Dispenser",))
def dispenser(p):
    t = p.wall
    iw, idp, ih = p.item_width + 2, p.item_depth + 3, p.item_height * 1.5 + 3
    slope = idp * .35
    if p.height < ih + slope + 20:
        raise ValueError(f"make it at least {ih + slope + 20:.0f} mm tall for items that size")
    W, D = iw + 2 * t, idp + 2 * t
    body = S.box(W, D, p.height, 2)
    y0, y1 = -idp / 2, idp / 2
    cav = S.poly([(y0, t), (y1, t + slope), (y1, p.height + 1), (y0, p.height + 1)])
    body -= ext(cav, iw).rotate((90, 0, 90)).translate((-iw / 2, 0, 0))
    lip = 14
    tray_ = S.box(W, lip + t, t + min(12, ih * .5), 2).translate((0, -D / 2 - lip / 2 + t / 2, 0)) - S.box(iw, lip + 2, 99, 1, t).translate((0, -D / 2 - lip / 2 + t + 1, 0))
    body = join(body, tray_)
    body -= S.box(iw, t + 12, ih).translate((0, -D / 2 + t / 2 - 5, t))
    if p.window:
        body -= S.box(max(4, iw * .3), t * 3, p.height - ih - t - 24, 0, ih + t + 12).translate((0, -D / 2, 0))
    if p.holes:
        for z in (p.height - 12, ih + slope + 8):
            body -= S.bore(4.4, 4 * t, "y").translate((0, D / 2, z))
            body -= S.bore(9, D + 20, "y").translate((0, -t - 12, z)) if not p.window else M()
    return Build([Part("dispenser", body, p.base_color)])


@tool("pegboard", "Pegboard holder", "home", "Hooks, bins and racks that plug into a pegboard.",
      [pick("what", "What to make", "bin", [("bin", "Bin"), ("hook", "Hook"), ("cup", "Round holder"), ("rack", "Rack with holes")]), num("width", "Width", 76, 20, 260), num("depth", "How far it sticks out", 50, 15, 150), num("height", "Height", 45, 15, 150),
       num("spacing", "Hole spacing", 25.4, 10, 60, step=.1), num("hole", "Hole width", 6.3, 3, 12, step=.1), num("board", "Board thickness", 4.5, 1, 20, step=.5), num("holes", "Rack hole width", 14, 3, 60, show_if={"what": ["rack"]}), BODY("#2a9d8f")],
      "tool wall garage workshop hook", ("Pegboard Organizer",))
def pegboard(p):
    w, d, h = p.width, p.depth, max(p.height, p.spacing + 12)
    t = 3
    peg_d = p.hole - .5
    if p.what == "hook":
        w = max(14, min(w, 30))
    back = S.box(w, t, h, .8)
    fy = -t / 2
    if p.what == "bin":
        s = S.box(w, d, h * .85, 3) - S.box(w - 4, d - 4, 999, 2, 2)
        s = s.translate((0, fy - d / 2 + 1.5, 0))
    elif p.what == "cup":
        s = (S.cyl(w, h * .7) - S.cyl(w - 5, 999, z=2.4)).translate((0, fy - w / 2 + 2, 0))
    elif p.what == "rack":
        s = S.box(w, d, 6, 2).translate((0, fy - d / 2 + 1, 0))
        n = max(1, int((w - 4) / (p.holes + 5)))
        for i in range(n):
            s -= S.cyl(p.holes, 99, z=-1).translate(((i - (n - 1) / 2) * (w / n), fy - d / 2, 0))
        for x in (-w / 2 + 1.5, w / 2 - 1.5):
            s = join(s, ext(S.poly([(0, 0), (0, min(h, d)), (-d + 2, 6), (-d + 2, 0)]), 3).rotate((90, 0, 90)).translate((x - 1.5, fy, 0)))
    else:
        prof = S.poly([(0, 0), (-d, 0), (-d - 5, 14), (-d + 1, 14), (-d + 3, 9), (-9, 9), (0, 22)])
        s = ext(grow(grow(prof, -1), 1), 9).rotate((90, 0, 90)).translate((-4.5, fy + .5, 0))
    body = join(back, s)
    n = max(1, int((w - peg_d) / p.spacing) + 1)
    r = peg_d / 2
    pt = join(S.circle(peg_d, 32), S.poly([(-r * .7071, -r * .7071), (r * .7071, -r * .7071), (0, -r * 1.2)]))    # pointed underside prints without support
    z1 = h - 7
    for i in range(n):
        x = (i - (n - 1) / 2) * p.spacing
        for z, top in ((z1, True), (z1 - p.spacing, False)):
            if z < 4:
                continue
            peg = ext(pt, p.board + (peg_d * .7 if top else 1.5)).rotate((90, 0, 0)).rotate((0, 0, 180)).translate((x, t / 2 - .1, z))
            if top:
                peg = join(peg, M.batch_hull([S.ball(peg_d * .9, 24).translate((x, t / 2 + p.board + peg_d * .5, z)), S.ball(peg_d * .7, 24).translate((x, t / 2 + p.board + peg_d * .85, z + peg_d * .8))]))
            body = join(body, peg)
    return Build([Part("holder", body, p.base_color)], ["Tilt the top pegs in first, then swing the bottom ones in.", "Check the hole width against your board. Metric boards differ from the usual 25.4 mm ones."])


@tool("bracket", "Bracket", "parts", "A strong corner bracket sized to your project.",
      [num("arm_a", "First arm", 60, 15, 280), num("arm_b", "Second arm", 60, 15, 280), num("width", "Width", 25, 8, 150), num("thickness", "Thickness", 5, 2, 20), num("angle", "Angle", 90, 45, 150, unit="°", step=1), yes("brace", "Corner brace", True),
       whole("holes", "Holes in each arm", 2, 0, 6), num("screw", "Screw width", 4.4, 2, 12, step=.1), yes("countersink", "Sink the screw heads", True), BODY("#495057")],
      "shelf corner l mount angle support", ("Bracket Maker",))
def bracket(p):
    t, W = p.thickness, p.width
    a = math.radians(p.angle)
    u = np.array([math.cos(a), math.sin(a)])
    n = np.array([u[1], -u[0]])                      # towards the inside of the corner
    armb = S.poly([(0, 0), tuple(u * p.arm_b), tuple(u * p.arm_b + n * t), tuple(n * t)])
    prof = join(rect(p.arm_a, t).translate((p.arm_a / 2, t / 2)), armb)
    prof = S.fill(grow(grow(prof, 1), -1))
    b = ext(prof, W)
    if p.brace:
        k = min(p.arm_a, p.arm_b) * .62
        tri = S.C.hull_points([(0, 0), (k, t), (k, 0), tuple(u * k), tuple(u * k + n * t)])
        rib = max(3, W * .16)
        b = join(b, *([ext(tri, rib, (W - rib) / 2)] if W < 30 and p.holes == 0 else [ext(tri, rib), ext(tri, rib, W - rib)]))
    if p.holes:
        if p.screw * 2 > W - (2 * max(3, W * .16) if p.brace else 0):
            raise ValueError("the screw heads do not fit between the braces; make the bracket wider or turn the brace off")
        tool_ = join(S.cyl(p.screw, 4 * t, z=-2 * t), S.cyl(p.screw, p.screw * .5, p.screw * 2, z=t - p.screw * .5 + .01) if p.countersink else M(), S.cyl(p.screw * 2.05, 60, z=t))
        for L, dir_, nn in ((p.arm_a, np.array([1., 0]), np.array([0, 1.])), (p.arm_b, u, n)):
            s0 = t + p.screw * 1.6
            for i in range(p.holes):
                s = s0 + (L - s0 - p.screw * 1.3) * ((i + 1) / p.holes if p.holes > 1 or p.brace else .6)
                q = dir_ * s
                m = np.array([[dir_[0], 0, nn[0], q[0]], [dir_[1], 0, nn[1], q[1]], [0, 1, 0, W / 2]])
                if np.linalg.det(m[:, :3]) < 0:
                    m[:, 1] *= -1
                b -= tool_.transform(m)
    return Build([Part("bracket", b, p.base_color)], ["It prints on its side, so the layers run along the bend. That is the strong way."])


@tool("shelf", "Wall shelf", "home", "A small wall shelf with braces and screw holes.",
      [num("width", "Width", 160, 40, 320), num("depth", "Depth", 90, 30, 250), num("height", "Back height", 60, 25, 200), num("thickness", "Thickness", 4, 2.4, 12), num("rim", "Front rim", 6, 0, 40), whole("braces", "Braces", 2, 1, 6), num("screw", "Screw width", 4.4, 2, 10, step=.1), BODY("#8d6e63")],
      "floating wall rack display ledge", ("Custom Shelf Builder",))
def shelf(p):
    t, W, D, H = p.thickness, p.width, p.depth, p.height
    # printed upside down: shelf top on the plate, back plate rising from it
    b = join(S.box(W, D, t, 2), S.box(W, t, H, .8).translate((0, D / 2 - t / 2, 0)))
    rib = max(4, t)
    xs = [0] if p.braces == 1 else np.linspace(-W / 2 + rib / 2, W / 2 - rib / 2, p.braces)
    for x in xs:
        b = join(b, ext(S.poly([(D / 2, 0), (-D / 2 + 3, 0), (-D / 2 + 3, t + 1), (D / 2, H)]), rib).rotate((90, 0, 90)).translate((x - rib / 2, 0, 0)))
    for i in range(len(xs) - 1):
        x = (xs[i] + xs[i + 1]) / 2
        b -= S.bore(p.screw, 4 * t, "y").rotate((0, 180, 0)).translate((x, D / 2, H - 10))
    if len(xs) == 1:
        for x in (-W * .3, W * .3):
            b -= S.bore(p.screw, 4 * t, "y").rotate((0, 180, 0)).translate((x, D / 2, H - 10))
    parts = [Part("shelf", b, p.base_color, "shelf")]
    if p.rim:
        parts.append(Part("front rim", S.box(W, 3, p.rim + t, 1).rotate((90, 0, 0)), p.base_color, "front rim"))
    return Build(parts, ["It prints upside down. The top of the shelf gets the smooth plate finish."] + (["Glue the rim along the front edge."] if p.rim else []),
                 ["This is for light things. Screw it into wall plugs or a stud, and do not hang it over a bed."])


@tool("plant_pot", "Plant pot", "home", "A planter with a pattern, drain holes and a saucer.",
      [num("width", "Top width", 110, 40, 300), num("height", "Height", 100, 30, 300), num("taper", "Narrower at the bottom", 25, 0, 60, unit="%", step=5), pick("pattern", "Pattern", "twist", ["smooth", "ribs", "twist", "facets", "waves"]), whole("ribs", "Pattern repeats", 16, 4, 60), num("relief", "Pattern depth", 3, 0, 12),
       num("wall", "Wall", 2.4, 1.2, 8, step=.2), yes("drain", "Drain holes", True), yes("saucer", "Saucer", True), BODY("#bc6c25")],
      "planter vase flower succulent garden", ("Plant Pot Maker",))
def plant_pot(p):
    H, R1 = p.height, p.width / 2
    R0 = R1 * (1 - p.taper / 100)
    zs = np.linspace(0, H, max(40, int(H / 1.5)))
    a = np.arange(288) * 2 * math.pi / 288
    A, Z = np.meshgrid(a, zs)
    u = Z / H
    k = {"smooth": lambda: np.ones_like(A), "ribs": lambda: np.abs(np.cos(p.ribs / 2 * A)), "twist": lambda: np.abs(np.cos(p.ribs / 2 * (A + 1.1 * u))),
         "facets": lambda: 1 - .5 * (np.abs(((p.ribs * A / 2 / math.pi + 4 * u) % 1) * 2 - 1) + np.abs(((p.ribs * A / 2 / math.pi - 4 * u) % 1) * 2 - 1)), "waves": lambda: .5 + .5 * np.sin(p.ribs * A) * np.cos(u * 8 * math.pi)}[p.pattern]()
    rad = R0 + (R1 - R0) * u - p.relief * (1 - k)
    t = p.wall + p.relief
    if R0 - t < 8:
        raise ValueError("the bottom gets too narrow; use less taper or a thinner wall")
    pot = S.turned(rad, zs) - S.cyl(2 * (R0 - t), H, 2 * (R1 - t), z=p.wall + .6)
    if p.drain:
        pot -= S.cyl(8, 20, z=-1) + join(*S.polar(S.cyl(6, 20, z=-1).translate(((R0 - t) * .6, 0, 0)), 5))
    parts = [Part("pot", pot, p.base_color, "pot")]
    if p.saucer:
        d = 2 * R0 + 16
        sau = S.cyl(d, 14, d + 8) - S.cyl(d - 2 * p.wall, 14, d + 8 - 2 * p.wall, z=p.wall)
        sau = join(sau, *[r.translate((0, 0, p.wall - .1)) for r in S.polar(S.box(R0 * .9, 3, 2.6).translate((R0 * .5, 0, 0)), 5)])
        parts.append(Part("saucer", sau, p.base_color, "saucer"))
    return Build(parts, ["Use PETG outdoors. PLA goes soft in hot sun."])


CUPS = {"coffee": (87, 74, 60), "can": (66.4, 66.4, 95), "slim_can": (58.2, 58.2, 110), "bottle": (61.5, 61.5, 110), "ice_cream_pint": (98, 84, 80), "custom": None}


@tool("cup_sleeve", "Cup or can sleeve", "home", "A sleeve or holder for a coffee cup, can, bottle or ice cream tub.",
      [pick("what", "For", "coffee", [("coffee", "Takeaway coffee cup"), ("can", "Drink can"), ("slim_can", "Slim can"), ("bottle", "Beer bottle"), ("ice_cream_pint", "Ice cream pint"), ("custom", "My own size")]),
       num("top", "Width at the top", 80, 25, 200, show_if={"what": ["custom"]}, step=.1), num("bottom", "Width at the bottom", 70, 25, 200, show_if={"what": ["custom"]}, step=.1), num("height", "Height", 80, 20, 250, show_if={"what": ["custom"]}),
       num("wall", "Wall", 2.4, 1.2, 8, step=.2), words("text", "Words", "But first, coffee", 60), FONT, *colors("#6f4e37", "#fff3e0")],
      "koozie coozie beer soda holder insulated starbucks", ("Coffee Sleeve Maker", "Koozie Maker", "Ice Cream Pint Maker"))
def cup_sleeve(p):
    top, bot, h = CUPS[p.what] or (p.top, p.bottom, p.height)
    if top < bot:
        raise ValueError("the top must be at least as wide as the bottom")
    t = p.wall
    g = .8
    floor = 0 if p.what == "coffee" else 2.4
    body = S.cyl(bot + g + 2 * t, h + floor, top + g + 2 * t) - S.cyl(bot + g, h + .02, top + g, z=floor if floor else -.01)
    if floor:
        body -= S.cyl(16, 9, z=-1)                  # lets air in so the can comes out again
    parts = [Part("sleeve", body, p.base_color)]
    if p.text.strip():
        r = lambda y: (bot + g + 2 * t) / 2 + (top - bot) / 2 * (y + (h + floor) / 2) / (h + floor) - .3
        ink = S.wrap(ext(S.text(p.text, h * .28, p.font, max_w=bot * 1.5, max_h=h * .7), 1.1), r).translate((0, 0, (h + floor) / 2))
        parts[0].solid -= ink
        parts.append(Part("lettering", ink, p.ink_color))
    return Build(parts, ["Cup sizes differ between shops. Measure yours and use My own size if it matters."] if p.what != "custom" else [])


@tool("soap_dish", "Soap dish", "home", "A dish with raised slats so soap can drain and dry.",
      [num("width", "Width", 120, 60, 250), num("depth", "Depth", 85, 40, 200), num("height", "Height", 22, 12, 60), whole("slats", "Slats", 7, 3, 20), yes("spout", "Drain spout to the sink", True), BODY("#83c5be")], "bathroom kitchen sponge drain", ("Bath & Body Works Soap Holder", "Bathroom Organizer"))
def soap_dish(p):
    t, W, D, H = 2, p.width, p.depth, p.height
    b = S.box(W, D, H, 12) - S.box(W - 2 * t, D - 2 * t, H, 10, 2.4)
    for i in range(p.slats):
        x = (i - (p.slats - 1) / 2) * (W - 14) / p.slats
        b = join(b, S.box(2.4, D - 2, H * .55).translate((x, 0, 0)))
        b -= S.box(4, 14, 3.5, 0, 2.4).translate((x, 0, 0))
    if p.spout:
        b -= S.box(12, 30, 99, 0, 2.4).translate((0, -D / 2, 0)) ^ S.box(12, 30, H, 0, 2.4).translate((0, -D / 2 - 15 + t + .5, 0))
        b = join(b, S.box(16, 16, 2.4, 1).translate((0, -D / 2 - 6, 0)))
    return Build([Part("dish", b, p.base_color)])


@tool("name_organizer", "Name desk organizer", "home", "Letters that are hollow, so pens stand in your name.",
      [words("text", "Name", "EMMA", 14, required=True), num("letter_height", "Letter size", 52, 40, 150), num("height", "How tall", 80, 20, 150), num("wall", "Wall", 1.8, 1.2, 4, step=.2), pick("font", "Lettering", "chunky", S.FONT_CHOICES), *colors("#ef476f", "#ffd166")],
      "pencil pen holder desk teacher", ("Name Organizer",))
def name_organizer(p):
    t = S.text(p.text, p.letter_height, p.font)
    fat = grow(t, 5)
    plate = backing(fat, 1)
    walls = fat - grow(fat, -p.wall)
    if grow(fat, -p.wall - 3.5).is_empty():
        raise ValueError("the letters are too thin to hold pens; make them bigger or use Chunky lettering")
    return Build([Part("floor", ext(plate, 2), p.ink_color), Part("letters", ext(walls, p.height, 2), p.base_color)])
