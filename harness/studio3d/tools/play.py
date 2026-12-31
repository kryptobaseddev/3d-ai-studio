"""Games and toys."""
from __future__ import annotations

import math

import numpy as np

from . import pictures as P
from . import shapes as S
from .core import Build, Part, color, num, pick, tool, upload, whole, words, yes
from .names import FONT, INK, backing, colors, lettered, loop_at, plate_room
from .picture_tools import ART, ART_COLORS, art
from .shapes import C, M, ext, grow, join, rect


def _solid(kind: int) -> np.ndarray:
    """Corner points of a die, about one unit in radius."""
    f = (1 + 5 ** .5) / 2
    if kind == 4:
        return np.array([(1, 1, 1), (1, -1, -1), (-1, 1, -1), (-1, -1, 1)], float)
    if kind == 6:
        return np.array([(x, y, z) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)], float)
    if kind == 8:
        return np.vstack([np.eye(3), -np.eye(3)])
    if kind == 12:
        return np.array([(x, y, z) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)] +
                        [q for a in (-1, 1) for b in (-1, 1) for q in ((0, a / f, b * f), (a / f, b * f, 0), (b * f, 0, a / f))], float)
    if kind == 20:
        return np.array([q for a in (-1, 1) for b in (-1, 1) for q in ((0, a, b * f), (a, b * f, 0), (b * f, 0, a))], float)
    # ten sides: kite faces need this exact ratio between the zigzag and the tips
    c = math.cos(math.pi / 5)
    z = (1 - c) / (1 + c)
    ring_ = [(math.cos(i * math.pi / 5), math.sin(i * math.pi / 5), z * (1 if i % 2 else -1) * 1.05) for i in range(10)]
    return np.array(ring_ + [(0, 0, 1.05), (0, 0, -1.05)], float)


@tool("dice", "Dice", "play", "Number dice from 4 to 20 sides, or a six-sided die with your own words.",
      [pick("sides", "Sides", "6", ["4", "6", "8", "10", "12", "20", ("set", "Full set of six")]), num("size", "Size", 20, 10, 80), words("faces", "Your own faces", "", 120, help="For a six-sided die. Six words with commas between them, like Pizza, Tacos, Sushi."), FONT, *colors("#7209b7")],
      "d20 dnd rpg board game d6 decision", ("Dice Generator",))
def dice(p):
    parts = []
    kinds = [4, 6, 8, 10, 12, 20] if p.sides == "set" else [int(p.sides)]
    own = [x.strip() for x in p.faces.split(",")] if p.faces.strip() else None
    if own and (kinds != [6] or len(own) != 6):
        raise ValueError("your own faces need a six-sided die and exactly six words with commas between them")
    for n in kinds:
        v = _solid(n)
        blank = M.hull_points(v)
        mesh = S.to_trimesh(blank)
        dirs = []
        for nr in mesh.face_normals:
            if not any(np.dot(nr, d) > .995 for d in dirs):
                dirs.append(nr)
        off = [float((v @ d).max()) for d in dirs]
        k = p.size / (min(off) * 2 if n != 4 else min(off) * 3.2)
        blank = blank.scale((k, k, k)).simplify(1e-4)
        order = _numbering(dirs, n)
        inks = []
        for d, o, num_ in zip(dirs, off, order):
            on = np.isclose(v @ d, o, atol=1e-3)
            corners = v[on] * k
            cen = corners.mean(0)
            up = corners[_largest(np.linalg.norm(corners - cen, axis=1))] - cen
            up /= np.linalg.norm(up)
            if n == 6:
                up = np.eye(3)[(np.argmax(np.abs(d)) + 1) % 3]
            side = np.cross(up, d)
            m = np.column_stack([side, up, d, cen])
            edge = min(np.linalg.norm(np.cross(b - a, cen - a)) / np.linalg.norm(b - a) for a, b in _edges(corners, cen, d))
            s = str(num_) if not own else own[num_ - 1]
            if n == 4:      # read the number at the top corner: each face shows the three corners it touches
                for q in corners:
                    u = (q - cen) / np.linalg.norm(q - cen)
                    mm = np.column_stack([np.cross(u, d), u, d, cen + u * edge * .85])
                    lab = str(int(np.argmin(np.linalg.norm(v * k - q, axis=1))) + 1)
                    inks.append(ext(S.text(lab, edge * .55, p.font), 1.2, -.6).transform(mm))
                continue
            if n > 8 and s in ("6", "9"):
                s = s + "."
            t = S.text(s, edge * (.95 if n in (6, 8, 12) else .8), p.font, max_w=edge * 1.45, max_h=edge * 1.3)
            inks.append(ext(t, 1.2, -.6).transform(m))
        ink = join(inks) ^ blank
        down = -np.array(dirs[_largest([-d[2] for d in dirs])])
        # sit the die on a face
        rot = _turn(-down, np.array([0, 0, -1.0]))
        nm = f"{n}-sided die"
        parts += [Part(nm, (blank - ink).transform(rot), p.base_color, nm), Part(f"numbers {n}", ink.transform(rot), p.ink_color, nm)]
    return Build(parts, ["The face on the plate needs a clean first layer to show its number.", "Use 100% infill for fairer rolls. Printed dice are fun but not casino fair."])


def _largest(v) -> int:
    """The first of the largest. Many are as good as equal, and a rounding must not decide."""
    v = np.asarray(v)
    return int(np.argmax(v > v.max() - 1e-6))


def _edges(c, cen, d):
    a = np.cross(d, [1, 0, 0] if abs(d[0]) < .8 else [0, 1, 0])
    a /= np.linalg.norm(a)
    b = np.cross(d, a)
    o = np.argsort(np.arctan2((c - cen) @ b, (c - cen) @ a))
    return [(c[o[i]], c[o[(i + 1) % len(o)]]) for i in range(len(o))]


def _numbering(dirs, n):
    """Opposite faces add up to n + 1 (ten-siders run 0 to 9), as on shop-bought dice."""
    if n == 4:
        return [1, 2, 3, 4]
    out, lo = [0] * n, 1
    for i in range(n):
        if out[i]:
            continue
        j = next(j for j in range(n) if np.dot(dirs[i], dirs[j]) < -.99)
        a, b = (lo, n + 1 - lo) if lo % 2 else (n + 1 - lo, lo)
        out[i], out[j] = a, b
        lo += 1
    return [x % 10 for x in out] if n == 10 else out


def _turn(a, b):
    a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
    v, c = np.cross(a, b), float(a @ b)
    if c < -.999999:
        return np.array([[1, 0, 0, 0], [0, -1, 0, 0], [0, 0, -1, 0]], float)
    K = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    return np.hstack([np.eye(3) + K + K @ K / (1 + c), np.zeros((3, 1))])


@tool("tic_tac_toe", "Tic-tac-toe", "play", "A board with pieces, in classic X and O or two shapes you choose.",
      [num("size", "Board size", 120, 60, 250), pick("piece_a", "First pieces", "x", ["x"] + list(S.SHAPES)), pick("piece_b", "Second pieces", "o", ["o"] + list(S.SHAPES)), color("base_color", "Board color", "#264653"), color("a_color", "First color", "#e76f51"), color("b_color", "Second color", "#e9c46a")],
      "noughts crosses board game travel kids", ("Tic Tac Toe Builder",))
def tic_tac_toe(p):
    s = p.size
    cell = (s - 8) / 3
    board = S.soft(rect(s, s, 6), 7, 1)
    for i in range(3):
        for j in range(3):
            board -= S.box(cell - 4, cell - 4, 9, 4, 3).translate(((i - 1) * cell, (j - 1) * cell, 0))
    w = cell - 9

    def pc(k):
        if k == "x":
            return join(rect(w * 1.1, w * .28, w * .1).rotate(45), rect(w * 1.1, w * .28, w * .1).rotate(-45))
        return S.circle(w * .95) - S.circle(w * .45) if k == "o" else S.fit(S.SHAPES[k](), w, w)
    parts = [Part("board", board, p.base_color, "board")]
    for k, col, tag in ((p.piece_a, p.a_color, "first"), (p.piece_b, p.b_color, "second")):
        parts += [Part(f"{tag} piece", S.soft(pc(k), 7, 1.2), col, f"{tag} piece {i + 1}") for i in range(5)]
    return Build(parts)


@tool("jigsaw", "Jigsaw puzzle", "play", "A picture or name cut into jigsaw pieces with a tray.",
      [*ART[:2], num("width", "Width", 140, 50, 280), whole("columns", "Pieces across", 4, 2, 12), whole("rows", "Pieces down", 3, 2, 12), num("thickness", "Thickness", 3.2, 2, 10, step=.2), num("gap", "Gap between pieces", .25, .1, .8, step=.05, advanced=True), whole("colors", "Picture colors", 4, 2, 8), yes("tray", "Tray", True),
       whole("seed", "Cut pattern", 1, 0, 9999, advanced=True), *colors("#ffffff", "#1d3557"), FONT],
      "photo kids name puzzle gift", ("Make It A Puzzle",))
def jigsaw(p):
    w = p.width
    if p.image:
        im = P.open_image(p.image, 600)
        h = w * im.height / im.width
        areas = P.color_areas(im, np.ones((im.height, im.width), bool), p.colors, w / im.width)
    elif p.text.strip():
        h = w * p.rows / p.columns
        areas = [(p.ink_color, S.text(p.text, h, p.font, max_w=w * .85, max_h=h * .75))]
    else:
        raise ValueError("add a picture, or type some words to use instead")
    rng = np.random.default_rng(p.seed)
    nx, ny = p.columns, p.rows
    cw, ch = w / nx, h / ny
    if min(cw, ch) < 14:
        raise ValueError("those pieces are too small; use fewer pieces or a bigger puzzle")
    r = min(cw, ch)
    knob = join(S.circle(r * .26, 32).translate((0, r * .15)), S.poly([(-r * .1, -.5), (r * .1, -.5), (r * .075, r * .1), (-r * .075, r * .1)]))
    cell = {(i, j): rect(cw, ch).translate((-w / 2 + cw * (i + .5), -h / 2 + ch * (j + .5))) for i in range(nx) for j in range(ny)}
    for i in range(nx):
        for j in range(ny):
            for di, dj, ang in ((1, 0, -90), (0, 1, 0)):
                k = (i + di, j + dj)
                if k not in cell:
                    continue
                a, b = ((i, j), k) if rng.random() < .5 else (k, (i, j))
                at = (-w / 2 + cw * (i + .5 + di / 2), -h / 2 + ch * (j + .5 + dj / 2))
                along = rng.uniform(-.1, .1)
                at = (at[0] + (along * cw if dj else 0), at[1] + (along * ch if di else 0))
                q = knob.rotate(ang + (0 if a == (i, j) else 180)).translate(at)
                cell[a] = join(cell[a], q)
                cell[b] = cell[b] - q
    parts = []
    for (i, j), c in cell.items():
        c = grow(c, -p.gap / 2)
        nm = f"piece {j + 1}-{i + 1}"
        parts.append(Part(nm, ext(c, p.thickness), p.base_color, "puzzle"))
        parts += [Part(f"{nm} color {n + 1}", ext(c ^ a, .8, p.thickness), col, "puzzle") for n, (col, a) in enumerate(areas)]
    if p.tray:
        tr = S.box(w + 12, h + 12, p.thickness + 3, 4) - S.box(w + 1, h + 1, 99, .3, 1.6)
        parts.append(Part("tray", tr, p.ink_color, "tray"))
    return Build(parts, ["The pieces print in place with small gaps. Flex the sheet to free them."])


@tool("maze_box", "Maze gift box", "play", "A tube that only opens if you find the way through a hidden maze.",
      [num("inside", "Inside width", 34, 20, 90), num("height", "Inside height", 70, 40, 180), whole("level", "Difficulty", 3, 1, 6), whole("seed", "Maze number", 1, 0, 99999), num("fit", "Sliding gap", .5, .25, 1, step=.05, advanced=True), *colors("#1d3557", "#e63946"), yes("hint", "Print a hint card", True), FONT],
      "puzzle gift money reveal secret lock evil prank", ("Maze Box Maker", "Evil Box"))
def maze_box(p):
    rng = np.random.default_rng(p.seed)
    dep, t = 2.0, 1.6
    core = p.inside + 2 * t + 2 * dep                # outer width of the tube that carries the maze
    cols = max(8, int(math.pi * core / 9.5) // 2 * 2)
    rows = max(4, min(int((p.height - 8) / 9), 2 + 2 * p.level))
    pitch = min(9.5, (p.height - 8) / rows)
    # carve a maze on a cylinder by a random walk that never makes loops
    seen, stack = {(0, 0)}, [(0, 0)]
    links, parent = set(), {(0, 0): None}
    while stack:
        c, r = stack[-1]
        nb = [((c + 1) % cols, r), ((c - 1) % cols, r)] + [(c, r + d) for d in (-1, 1) if 0 <= r + d < rows]
        nb = [q for q in nb if q not in seen]
        if not nb:
            stack.pop()
            continue
        q = nb[rng.integers(len(nb))]
        seen.add(q)
        parent[q] = (c, r)
        links.add(((c, r), q))
        stack.append(q)
    def steps(q):
        n = 0
        while parent[q]:
            q, n = parent[q], n + 1
        return n
    exit_ = max(((c, rows - 1) for c in range(cols)), key=steps)
    H = p.height + t
    z0 = 6 + 3.5
    zc = lambda r: z0 + pitch * r
    # sloped groove walls print without support and guide the pin
    w0, w1 = 1.8, 3.4
    R = core / 2
    cutter = lambda: S.M.batch_hull([S.box(w0, .02, w0).translate((0, -R + dep, -w0 / 2)), S.box(w1 + .8, .02, w1 + 1.6).translate((0, -R - .3, -(w1 + 1.6) / 2))])
    cut_at = lambda ang, z: cutter().rotate((0, 0, ang)).translate((0, 0, z))
    step = 360 / cols
    grooves = []
    for (a, ra), (b, rb) in links:
        if ra == rb:
            d = 1 if (b - a) % cols == 1 else -1
            pts = [cut_at(step * (a + d * s), zc(ra)) for s in np.linspace(0, 1, 5)]
        else:
            pts = [cut_at(step * a, zc(ra)), cut_at(step * a, zc(rb))]
        grooves += [M.batch_hull([x, y]) for x, y in zip(pts[:-1], pts[1:])]
    grooves.append(M.batch_hull([cut_at(step * exit_[0], zc(rows - 1)), cut_at(step * exit_[0], H + 5)]))
    base_d = core + 2 * p.fit + 2 * 2.4
    grip = S.prism(8, base_d + 1, 6)
    tube = join(grip, S.cyl(core, H)) - S.cyl(p.inside, H, z=t)
    tube -= join(grooves)
    sleeve = S.prism(8, base_d + 1, H - 6 + 2.4)
    sleeve -= S.cyl(core + 2 * p.fit, 999, z=2)
    # the pin sits near the sleeve's mouth and ends up in the maze's first square when closed
    pz = H - 6 + 2.4 - (zc(0) - 6) - .2
    pin_ = S.M.batch_hull([S.box(1.2, .02, 1.2).translate((0, -R + 1.5, -.6)), S.box(3.4, .02, 4.2).translate((0, -R - p.fit - .4, -2.1))])
    # matching angle: the sleeve prints upside down, so its angles run the other way
    sleeve = join(sleeve, pin_.translate((0, 0, pz)))
    parts = [Part("maze", tube, p.base_color, "maze"), Part("sleeve", sleeve, p.ink_color, "sleeve")]
    if p.hint:
        path, q = [exit_], exit_
        while parent[q]:
            q = parent[q]
            path.append(q)
        path = path[::-1]
        s = 5
        ink = [S.circle(3).translate((0, 0))]
        x = 0
        pts = [(0.0, 0.0)]
        for a, b in zip(path[:-1], path[1:]):
            d = ((b[0] - a[0] + cols // 2) % cols) - cols // 2
            x += d * s
            pts.append((x, b[1] * s))
        ink += [C.batch_hull([S.circle(1, 8).translate(a), S.circle(1, 8).translate(b)]) for a, b in zip(pts[:-1], pts[1:])]
        ink.append(S.circle(2.4, 3).rotate(90).translate((pts[-1][0], pts[-1][1] + 2.5)))
        ink = S.center(join(ink))
        cw, chh = S.size(ink)
        parts += [Part("hint card", S.box(cw + 10, chh + 10, 1.6, 2), p.base_color, "hint card"), Part("hint", ext(ink, .6, 1.6), p.ink_color, "hint card")]
    return Build(parts, [f"The way out takes {steps(exit_)} moves.", "Put the gift in the tube, line the pin up with the open groove at the top, and work it down to close it.", "The hint card shows the way from the dot (closed) to the triangle (open)."])


@tool("marble_run", "Marble run", "play", "Track pieces and posts that plug together into a marble run.",
      [num("marble", "Marble width", 16, 8, 30, step=.1), num("length", "Straight length", 120, 50, 240), whole("straights", "Straight pieces", 2, 0, 8), whole("curves", "Curves", 2, 0, 8), whole("funnels", "Funnels", 1, 0, 4), whole("posts", "Posts", 4, 0, 16), num("post_height", "Post height", 60, 20, 200), color("base_color", "Track color", "#4cc9f0"), color("ink_color", "Post color", "#f72585")],
      "track machine tower ball kids", ("Marble Machine",))
def marble_run(p):
    m = p.marble
    w, t = m + 3, 2.4
    prof = rect(w + 2 * t, m * .72 + t, 1.5).translate((0, (m * .72 + t) / 2)) - S.circle(w).translate((0, t + w / 2)) - rect(w, 99).translate((0, t + w / 2 + 49.5))
    sock = 12.0                                      # every post top and track end shares this round plug size
    hole = lambda: S.cyl(sock + .5, 5, z=-.01)
    parts = []

    for i in range(p.straights):
        s = ext(prof, p.length).rotate((90, 0, 90)).translate((-p.length / 2, 0, 0)).translate((0, 0, 5.2))
        under = S.box(p.length, sock + 2 * t, 5.4)
        body = join(s, under)
        for x in (-p.length / 2 + 10, p.length / 2 - 10):
            body -= hole().translate((x, 0, 0))
        parts.append(Part("straight", body, p.base_color, f"straight {i + 1}"))
    R = w * 1.6
    for i in range(p.curves):
        c = M.revolve(prof.translate((R, 0)), 96, 90).translate((0, 0, 5.2))
        flat = M.revolve(rect(sock + 2 * t, 5.4).translate((R, 2.7)), 96, 90)
        body = join(c, flat)
        for a in (18, 72):
            body -= hole().translate((R * math.cos(math.radians(a)), R * math.sin(math.radians(a)), 0))
        parts.append(Part("curve", body, p.base_color, f"curve {i + 1}"))
    for i in range(p.funnels):
        D = m * 5
        cone = S.cyl(m + 4 + 2 * t, m * 1.7, D + 2 * t) - S.cyl(m + 4, m * 1.7 + .02, D, z=-.01)
        leg = join(*S.polar(S.box(t + 1, sock, m * 1.7 + 20).translate((D * .36, 0, -20)), 3)) - S.cyl(m + 4, m * 1.7 + .02, D, z=0) - S.cyl(m + 4, 60, z=-40)
        parts.append(Part("funnel", join(cone, leg), p.base_color, f"funnel {i + 1}"))
    for i in range(p.posts):
        post = join(S.cyl(34, 3), S.cyl(sock + 4, p.post_height), S.cyl(sock, 5, sock - .6, z=p.post_height - .01)) - S.cyl(sock + .5, 5.4, z=-.01)
        parts.append(Part("post", post, p.ink_color, f"post {i + 1}"))
    if not parts:
        raise ValueError("choose at least one piece")
    return Build(parts, ["Posts stack on each other. Make each track end a little lower than the start, about 5 mm for every 100 mm."], ["Marbles are a choking hazard for children under three."])


@tool("clicker", "Clicker", "play", "A fidget clicker with your picture or letter on top of a keyboard switch.",
      [*ART, num("size", "Size", 34, 22, 80), pick("holder", "Holder", "keychain", [("keychain", "Keychain"), ("desk", "Desk block")]), num("stem", "Stem fit", .1, -.1, .4, step=.05, advanced=True, help="Raise it if the cap is too tight on the switch."), *ART_COLORS],
      "fidget keyboard switch keycap letter toy mx", ("Clicker Factory", "Image to Clicker", "Letter & Character Clickers"))
def clicker(p):
    plate, put = art(p, p.size)
    t = max(2.4, p.thickness)
    x0, y0, x1, y1 = plate.bounds()
    c = ((x0 + x1) / 2, (y0 + y1) / 2)
    cap = [Part("cap", ext(plate, t), p.base_color, "cap")] + [Part(q.name, q.solid, q.color, "cap") for q in put(t)]
    # stem socket for a standard cross-shaped (MX style) switch, glued to the cap so the picture prints facing up
    cross = join(rect(4.1 + p.stem, 1.25 + p.stem), rect(1.25 + p.stem, 4.1 + p.stem))
    stem = join(S.box(13, 13, 1.6, 2), S.cyl(6.4, 5.4)) - ext(cross, 4, 1.6)
    outer = S.C.batch_hull([rect(19, 19, 3), plate.translate((-c[0], -c[1])).scale((.72, .72))]) if p.holder == "desk" else rect(19.5, 19.5, 3)
    H = 12
    shell = S.soft(outer, H, 1)
    body = shell - S.box(14.0, 14.0, 99, .3, H - 5 - .01 + 0) - S.box(15.2, 15.2, H - 1.5 - 2, 1, 2)
    if p.holder == "keychain":
        add, cut = loop_at(outer, 5)
        body = join(body, ext(add - outer, 4)) - ext(cut, 99, -1)
    return Build(cap + [Part("stem", stem, p.base_color, "stem"), Part("holder", body, p.ink_color, "holder")],
                 ["You need one MX style keyboard switch. Press it into the holder until it snaps.", "Glue the stem to the middle of the picture's back, then push it onto the switch."])


@tool("fidget_slider", "Fidget slider", "play", "Two halves that slide and snap between magnets.",
      [num("length", "Length", 50, 35, 90), num("width", "Width", 26, 18, 50), num("magnet", "Magnet width", 6, 3, 12, step=.1), num("magnet_depth", "Magnet thickness", 2, 1, 4, step=.1), num("fit", "Sliding gap", .3, .15, .8, step=.05, advanced=True), words("text", "Words", "", 16), FONT, *colors("#3a0ca3", "#4cc9f0")],
      "magnetic haptic toy", ("Sliding Fidget Maker",))
def fidget_slider(p):
    L, W, md = p.length, p.width, p.magnet_depth
    if p.magnet * 3 + 8 > L or p.magnet + 8 > W:
        raise ValueError("those magnets are too big for this slider")
    base_h = md + 2.0
    rail_h = 3.2
    dove = S.poly([(-W * .28, 0), (W * .28, 0), (W * .28 + rail_h * .5, rail_h), (-W * .28 - rail_h * .5, rail_h)])
    r = min(6, W * .25)
    low = join(S.soft(rect(L, W, r), base_h, .8, True), ext(dove, L).rotate((90, 0, 90)).translate((-L / 2, 0, base_h - .8)) ^ S.box(L, W, 99, r))
    top_h = rail_h + md + 1.6
    slot = grow(dove, p.fit)
    top = S.soft(rect(L, W, r), top_h, .8, True) - ext(slot, L + 2).rotate((90, 0, 90)).rotate((180, 0, 0)).translate((-L / 2 - 1, 0, 0)).translate((0, 0, top_h + .8 - p.fit)) - S.box(L + 2, W * .56, 9, 0, top_h - .9)
    spots = [-L * .3, 0, L * .3]
    pocket = lambda z: join(*[S.cyl(p.magnet + .15, md + .15, z=z).translate((x, 0, 0)) for x in spots])
    low -= pocket(base_h - .8 + rail_h - md - .1)
    top -= pocket(top_h + .8 - 2 * p.fit - rail_h - md - .1)
    parts = [Part("bottom half", low, p.base_color, "bottom half"), Part("top half", top, p.ink_color, "top half")]
    if p.text.strip():
        t = ext(S.text(p.text, W * .4, p.font, max_w=L * .8, max_h=W * .6).mirror((1, 0)), .4)
        parts[1].solid -= t
        parts.append(Part("lettering", t, p.base_color, "top half"))
    return Build(parts, ["You need six round magnets. Glue three in each half and check they attract before the glue sets.", "Slide the halves together from the end."], ["Keep small magnets away from children. Swallowed magnets are very dangerous."])


@tool("flexi", "Flexi animal or name", "play", "A wiggly print-in-place toy made from a shape, a word or a picture.",
      [upload("image", "image", "Picture", False), words("text", "Or words", "", 20), pick("shape", "Or a shape", "fish", ["snake", "fish", "bone", "leaf", "cat", "bear", "gingerbread", "cloud"]), num("length", "Length", 130, 50, 280), whole("joints", "Joints", 5, 1, 24), num("thickness", "Thickness", 9, 6, 20), num("gap", "Joint gap", .45, .25, .9, step=.05, advanced=True), yes("face", "Add eyes", True), *colors("#80b918", "#111111"), FONT],
      "articulated wiggle dragon print in place fidget snake", ("Flexi Maker",))
def flexi(p):
    L = p.length
    if p.image:
        im = P.open_image(p.image)
        mask = P.subject(im)
        c = S.fit(S.fill(P.trace(mask, .2, 2)), L)
    elif p.text.strip():
        c = backing(S.fit(S.text(p.text, 40, p.font), L - 6), 3)
    elif p.shape == "snake":
        xs = np.linspace(-L / 2, L / 2, 80)
        half = np.interp(xs, [-L / 2, -L * .42, -L * .3, -L * .2, L * .1, L / 2], [L * .035, L * .075, L * .07, L * .05, L * .055, L * .025])
        c = S.poly(np.vstack([np.column_stack([xs, half]), np.column_stack([xs, -half])[::-1]]))
    else:
        c = S.shape(p.shape, L, L) if p.shape != "leaf" else S.shape("leaf", L, L).rotate(90)
        c = S.fit(c, L)
    c = max(grow(grow(c, -.8), .8).decompose(), key=lambda q: q.area())
    x0, _, x1, _ = c.bounds()
    return Build(*_segmented(S.soft(c, p.thickness, 1.4), p, x0, x1, c if p.face and not p.text.strip() and not p.image else None))


def _segmented(solid, p, x0, x1, face=None, keep=None, height=None):
    """Cut along x and put a captive hinge, printed in place, at every cut."""
    T = height or solid.bounding_box()[5]
    n = p.joints
    g = p.gap
    cuts = np.linspace(x0, x1, n + 2)[1:-1]
    pieces, adds = solid, []
    for x in cuts:
        band = solid.slice(T / 2) ^ rect(.2, 9999).translate((x, 0))
        if band.is_empty():
            raise ValueError("a joint landed in empty space; change the number of joints")
        seg = max(band.decompose(), key=lambda q: q.area()).bounds()
        y, width = (seg[1] + seg[3]) / 2, seg[3] - seg[1]
        r = min(max(2.6, min(T * .33, 5)), width / 4.4)
        if r < 1.9:
            raise ValueError("the model is too narrow for a joint there; use fewer joints or a bigger model")
        gapw = 2 * r * .55 + 1.2
        # clear a slot right across, then rebuild a round-headed tongue in a round socket
        slot = S.box(gapw, 9999, T * 3, z=-T).translate((x, 0, 0))
        neck = r * .8
        sx = x + gapw / 2 + r * .9                      # socket center, inside the right-hand piece
        head = _spindle(r, T)
        sock = _spindle(r + g, T, g)
        tongue = join(head.translate((sx, y, 0)), S.box(sx - (x - gapw / 2) + 1.2, neck, T * .5, z=T * .25).translate(((sx + x - gapw / 2) / 2 - .6, y, 0)))
        swing = ext(S.poly([(0, neck / 2 + g), (-(r * .9 + gapw * .6), neck / 2 + g + r * .33), (-(r * .9 + gapw * .6), -neck / 2 - g - r * .33), (0, -neck / 2 - g)]), T * .5 + 2 * g, T * .25 - g).translate((sx, y, 0))
        need = ext(S.circle(2 * r + 2 * g + 3.2), T).translate((sx, y, 0))
        pieces = pieces - slot
        adds.append((need ^ S.box(9999, 9999, 9999, z=-1).translate((x + gapw / 2 + 4999.5, 0, 0)), join(sock.translate((sx, y, 0)), swing), tongue))
    body = pieces
    for need, sock, tongue in adds:
        body = join(body, need if keep is None else need ^ keep) - sock
    body = join(body, *[t for _, _, t in adds])
    bits = body.decompose()
    big = [b for b in bits if b.volume() > 20]
    warn = [] if len(big) == n + 1 else [f"This made {len(big)} moving pieces instead of {n + 1}. Check the preview, and change the number of joints if some look loose."]
    parts = [Part("body", join(big or bits), p.base_color)]
    if face is not None:
        ex = x0 + (x1 - x0) * .07
        band = face ^ rect(.2, 9999).translate((ex, 0))
        if not band.is_empty():
            b = band.bounds()
            for s in (-1, 1):
                eye = S.cyl(2.6, 1.2, z=T - .6).translate((ex + 1.5, (b[1] + b[3]) / 2 + s * min(5, (b[3] - b[1]) * .22), 0))
                parts[0].solid -= eye
                parts.append(Part("eye", eye, p.ink_color))
    return parts, ["Print it flat with no supports. Bend each joint gently once it is cool.", "If the joints fuse, raise the joint gap by 0.05 mm."], warn


def _spindle(r, T, g=0.0):
    """Double cone: wide in the middle so it cannot fall out, narrow at both ends so it prints without support."""
    a = r * .62 + g * .4
    e = .01 if g else 0
    return join(S.cyl(2 * a, T * .5 + e, 2 * r, z=-e), S.cyl(2 * r, T * .5 + e, 2 * a, z=T * .5))


@tool("turtle", "Name turtle", "play", "A round little turtle with a name, number or picture word on its shell.",
      [words("text", "Name or number", "7", 12), pick("pattern", "Shell", "hexagons", ["plain", "hexagons", "ball_seams"]), num("size", "Length", 80, 35, 200), FONT, color("base_color", "Body color", "#7cb518"), color("shell_color", "Shell color", "#386641"), color("ink_color", "Lettering color", "#ffffff")],
      "sports tortoise animal pet mascot cute", ("Sports Turtles", "Shelf Sitter Maker"))
def turtle(p):
    k = p.size / 80
    e = lambda dx, dy, dz, x, y, z: S.ball(1, 64).scale((dx, dy, dz)).translate((x, y, z))
    body = join(e(46, 42, 18, 0, 0, 8), e(24, 22, 22, 31, 0, 15), e(10, 5, 5, -26, 0, 6), *[e(18, 14, 13, x, s * y, 5.5) for x, y in ((17, 18), (-16, 18)) for s in (-1, 1)], S.cyl(14, 14).translate((22, 0, 0)))
    dome = e(50, 46, 46, 0, 0, 8).trim_by_plane((0, 0, 1), 8)
    rim = S.cyl(50, 3, 47, z=6.5).scale((1, .93, 1))
    shell = join(dome, rim)
    if p.pattern != "plain":
        cut = []
        if p.pattern == "hexagons":
            hexa = S.shape("hexagon", 11)
            ring_ = hexa - grow(hexa, -.9)
            for i in range(-3, 4):
                for j in range(-3, 4):
                    x, y = i * 9.6, j * 11 + (i % 2) * 5.5
                    if math.hypot(x, y) > 9 or not p.text.strip():
                        cut.append(ring_.translate((x, y)))
            cut = ext(join(cut), 60)
        else:
            cut = join(*[S.ext(S.circle(52, 128) - S.circle(50.4, 128), 60).translate((s * 34, 0, 0)) for s in (-1, 1)])
        inner = e(48.6, 44.6, 44.6, 0, 0, 8)
        shell -= (cut - inner)
    body -= shell
    parts = [Part("body", body, p.base_color), Part("shell", shell, p.shell_color)]
    if p.text.strip():
        t = ext(S.text(p.text, 15, p.font, max_w=26, max_h=17).rotate(-90), 60)
        ink = (t ^ e(51.6, 47.6, 47.6, 0, 0, 8)) - e(49, 45, 45, 0, 0, 8)
        ink = ink.trim_by_plane((0, 0, 1), 12)
        parts[1].solid -= ink
        parts.append(Part("lettering", ink, p.ink_color))
    eyes = join(*[e(4.6, 4.6, 5.2, 39.5, s * 5.6, 19) for s in (-1, 1)])
    parts[0].solid -= eyes
    parts.append(Part("eyes", eyes, "#111111"))
    for q in parts:
        q.solid = q.solid.trim_by_plane((0, 0, 1), 0).scale((k, k, k))
    return Build(parts)


@tool("potion_bottle", "Potion bottle", "play", "A hollow fantasy bottle with a stopper and a label.",
      [pick("style", "Shape", "round", [("round", "Round flask"), ("cone", "Cone flask"), ("tall", "Tall vial"), ("faceted", "Cut crystal")]), num("height", "Height", 95, 40, 200), words("text", "Label", "Mana", 20), num("wall", "Wall", 1.6, .8, 4, step=.2), FONT, *colors("#7b2cbf", "#ffd60a"), color("cork_color", "Stopper color", "#9c6644")],
      "magic fantasy cosplay dnd wizard prop", ("Potion Set Builder", "Make It a Potion"))
def potion_bottle(p):
    H, t = p.height, p.wall
    prof = {"round": [(0, .20), (.06, .30), (.18, .39), (.30, .42), (.42, .39), (.54, .28), (.62, .17), (.68, .12), (.90, .12), (.92, .15), (1, .15)],
            "cone": [(0, .38), (.05, .42), (.12, .41), (.62, .15), (.68, .12), (.90, .12), (.92, .15), (1, .15)],
            "tall": [(0, .20), (.04, .23), (.60, .23), (.68, .20), (.75, .12), (.90, .12), (.92, .15), (1, .15)],
            "faceted": [(0, .22), (.10, .34), (.34, .42), (.50, .34), (.64, .16), (.68, .12), (.90, .12), (.92, .15), (1, .15)]}[p.style]
    zf, rf = np.array(prof).T
    if p.style in ("round", "tall"):
        from scipy.interpolate import PchipInterpolator
        f = PchipInterpolator(zf, rf)
    else:
        f = lambda u: np.interp(u, zf, rf)
    us = np.unique(np.concatenate([np.linspace(0, 1, 90), zf]))
    seg = 8 if p.style == "faceted" else 96
    rad = np.repeat((f(us) * H)[:, None], seg, 1)
    body = S.turned(rad, us * H)
    ui = us[us * H >= t]
    ui = np.concatenate([[t / H], ui[ui > t / H], [1.001]])
    slope = np.gradient(f(np.clip(ui, 0, 1)) * H, ui * H)
    ri = np.maximum(f(np.clip(ui, 0, 1)) * H - t * np.sqrt(1 + slope ** 2).clip(1, 1.8), 2)
    body -= S.turned(np.repeat(ri[:, None], seg, 1), ui * H)
    neck = 2 * (.12 * H - t)
    cork = join(S.cyl(neck * 1.5, H * .07), S.cyl(neck * .97, H * .11, neck * .9, z=H * .07 - .01))
    parts = [Part("bottle", body, p.base_color, "bottle"), Part("stopper", cork, p.cork_color, "stopper")]
    if p.text.strip():
        R = float(f(.3)) * H
        flat = p.style == "faceted"
        if flat:                                    # one flat face looks forward and carries the label
            parts[0].solid = body = body.rotate((0, 0, 22.5))
        wide = R * (.62 if flat else 1.5)
        plate = backing(S.text(p.text, H * .11, p.font, max_w=wide), 2.2)
        rz = lambda y: f(np.clip(.3 + y / H, 0, 1)) * H
        if flat:
            out = R * math.cos(math.pi / 8)
            put = lambda c, h, y: S.stand_up(ext(c, h)).translate((0, -y, .3 * H))
            tag, ink = put(plate, 3, out - 1.6), put(S.text(p.text, H * .11, p.font, max_w=wide), 1.6, out + .6)
        else:
            tag = S.wrap(ext(plate, 1.4), lambda y: rz(y) - .7).translate((0, 0, .3 * H))
            ink = S.wrap(ext(S.text(p.text, H * .11, p.font, max_w=wide), 1.6), lambda y: rz(y) + .1).translate((0, 0, .3 * H))
        parts[0].solid = join(body, tag) - ink
        parts.append(Part("label", ink, p.ink_color, "bottle"))
    return Build(parts, ["Clear PETG with a small LED inside looks good."], ["This is a prop. It is not safe for drinks."])


@tool("terrain", "Terrain tile", "play", "Landscape tiles for tabletop games that match up edge to edge.",
      [pick("land", "Land", "hills", ["hills", "mountains", "islands", "canyon", "dunes"]), pick("shape", "Tile", "hexagon", ["hexagon", "square"]), num("size", "Size", 80, 30, 250), num("relief", "Height of the land", 18, 3, 90), num("base", "Base thickness", 4, 2, 15), whole("seed", "Land number", 1, 0, 99999), yes("grid", "Flat spots for figures"), yes("magnets", "Magnet holes in the edges (6 x 2 mm)"), color("base_color", "Land color", "#588157"), color("ink_color", "Water or stone color", "#48cae4")],
      "tabletop dnd wargame map hex tile landscape warhammer", ("Terrain Factory",))
def terrain(p):
    from scipy import ndimage
    n = 160
    rng = np.random.default_rng(p.seed)
    z = np.zeros((n, n))
    for o, amp in ((3, 1), (6, .5), (12, .26), (24, .12), (48, .05)):
        z += amp * ndimage.zoom(rng.standard_normal((o + 3, o + 3)), n / (o + 3) * 1.001, order=3)[:n, :n]
    z = (z - z.min()) / np.ptp(z)
    y, x = np.mgrid[-1:1:n * 1j, -1:1:n * 1j]
    if p.land == "mountains":
        z = (1 - np.abs(2 * z - 1)) ** 1.6 * .6 + z ** 2 * .6
    elif p.land == "canyon":
        z = np.round(np.clip(z * 1.3, 0, 1) * 5) / 5 * .85 + z * .15
        z = np.where(np.abs(y + .35 * np.sin(3 * x + p.seed)) < .16, z * .12, z)
        z = ndimage.gaussian_filter(z, .8)
    elif p.land == "dunes":
        z = .35 * z + .5 * np.abs(np.sin(6 * (x + .4 * z) + 2 * y)) ** 1.5
    elif p.land == "islands":
        z = np.clip(z * 1.8 - .75, 0, 1)
    z = (z - z.min()) / max(np.ptp(z), 1e-6)
    # every tile meets its neighbors at the same edge height
    tile = S.shape(p.shape, p.size)
    r = np.maximum(np.abs(x), np.abs(y)) if p.shape == "square" else np.maximum(np.abs(y) / .866, np.abs(x) + np.abs(y) / 1.732)
    fade = np.clip((1 - r) / .22, 0, 1)
    z = z * fade * fade * (3 - 2 * fade)
    if p.grid:
        for i in range(-1, 2):
            for j in range(-1, 2):
                m = np.hypot(x - i * .5, y - j * .45) < .15
                if m.any():
                    z = np.where(ndimage.binary_dilation(m, iterations=1), z[m].mean(), z)
    land = S.relief(p.base + .2 + z * p.relief, p.size, p.size) ^ ext(tile, 999)
    parts = [Part("land", land, p.base_color)]
    if p.land in ("islands", "canyon"):
        lvl = p.base + .2 + p.relief * (.05 if p.land == "islands" else .1)
        water = ext(tile, lvl - p.base + 1, p.base - 1)
        parts.append(Part("water", water - land, p.ink_color))
    if p.magnets:
        k = 6 if p.shape == "hexagon" else 4
        d = p.size / 2 * (.866 if k == 6 else 1)
        if p.base < 7:
            raise ValueError("magnet holes need a base at least 7 mm thick")
        for i in range(k):
            h = S.cyl(6.2, 5).rotate((0, 90, 0)).translate((d - 2.2, 0, 3.6)).rotate((0, 0, 360 / k * i + (30 if k == 6 else 0)))
            for q in parts:
                q.solid -= h
    return Build(parts)
