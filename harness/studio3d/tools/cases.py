"""Cases with a lid, a catch and a lift-out tray."""
from __future__ import annotations

import math
from types import SimpleNamespace

from . import pictures as P
from . import shapes as S
from .core import Build, Part, color, num, pick, tool, upload, words
from .names import FONT
from .shapes import C, M, ext, grow, join, rect

# Walls are 4 or 2 lines thick, and floors a whole number of 0.24 mm layers on a 0.2 mm first one: nothing to fill, so quick to print.
WALL, THIN = 1.7, .88
FLOOR, TOP, TRAY = 1.4, 1.64, .92                   # under the case, the lid, and under the tray
INK = .68                                           # lettering goes 3 layers into the lid
R, OFF = 6.0, 6.5                                   # hinge barrel, and how far its middle stands off the wall
PIN, HOLE = 5.0, 5.5                                # an M5 screw or a printed pin, and the hole for it
HEAD, NUT, SPAN = 5.2, 5.0, 45.5                    # deep enough for an M5 x 40 socket head screw and its lock nut
GAP = .35                                           # between knuckles
LATCH = 25.1                                        # width of the latch
SEAT, LIP = 1.4, .96                                # how deep a foot sits in the bottom, and what is left over it and over its dimple
DROP = 12.0                                         # from the rim down to the bar that the latch grabs


def along_x(c: C, x0: float, x1: float) -> M:
    """A drawing with (distance from the wall, height) as its x and y, pulled out from x0 to x1."""
    return ext(c, x1 - x0).transform([[0, 0, 1, x0], [1, 0, 0, 0], [0, 1, 0, 0]])


def hole(d: float, x0: float, x1: float, z: float, flip: bool = False) -> M:
    """Sideways, with a pointed roof. ``flip`` for parts that print upside down."""
    s = S.bore(d, x1 - x0).translate(((x0 + x1) / 2, 0, 0))
    return (s.mirror((0, 0, 1)) if flip else s).translate((0, OFF, z))


def knuckle(x0: float, x1: float, z: float, foot: float, rim: float) -> M:
    """A barrel at height z, grown out of the wall from ``foot`` to ``rim`` so that it holds on along its whole height."""
    out = max(0, OFF + R * 1.5 - abs(z - foot))                               # no steeper than 45 degrees, even close to the plate
    c = C.batch_hull([S.circle(2 * R).translate((OFF, z)), S.poly([(-.6, foot), (out, foot), (0, rim), (-.6, rim)])])
    return along_x(c, x0, x1)


def ends(z: float, flip: bool) -> M:
    """What the two outer knuckles lose: the hole, the seat for the head and the pocket for the nut."""
    h = SPAN / 2
    hexagon = ext(S.poly([(8.2 / math.sqrt(3) * math.sin(math.radians(60 * i)), 8.2 / math.sqrt(3) * math.cos(math.radians(60 * i))) for i in range(6)]), NUT + 1)
    nut = hexagon.transform([[0, 0, 1, h - NUT], [1, 0, 0, OFF], [0, 1, 0, z]])
    return join(hole(HOLE, -h - 1, h + 1, z, flip), hole(9, -h - 1, -h + HEAD, z, flip), nut)


def pin() -> M:
    """Printed lying down, so its layers run along it and it can't snap across them. The split end clicks into the nut pocket."""
    r, grip = PIN / 2 - .02, SPAN - HEAD - NUT
    turn = lambda s: s.rotate((0, 90, 0))
    tip = join(S.cyl(2 * r + 1.1, 1.4), S.cyl(2 * r + 1.1, 2.6, 2 * r - 1.6, z=1.4))
    s = join(S.cyl(8.4, 4.4), S.cyl(2 * r, grip + 4.6, z=4.3), tip.translate((0, 0, 4.4 + grip + .35)))
    s -= S.box(1.5, 20, 40, z=4.4 + grip - 13)                    # the split
    s = turn(s.rotate((0, 0, 90)))
    # flat underneath and on top: it lies still and needs no support
    return (s ^ S.box(200, 20, 2 * 1.8).translate((0, 0, -1.8))).translate((0, 0, 1.8))


def latch(apart: float) -> M:
    """From the side: an eye for the pin, a springy strip, and a hook that clicks under the bar. The eye's middle is 0, 0."""
    t, inner = 2.0, PIN / 2 + .25                   # the strip, and how far it stands from the pins
    floor = -(apart + PIN / 2 - .6)                 # where the bar rests: the play in the holes is taken up when it pulls
    top = floor + .35                               # the bump that the bar has to click over
    eye = S.circle(11)
    strip = S.poly([(inner, 0), (inner + t, 0), (inner + t, floor - 2.4), (inner, floor - 2.4)])
    hook = S.poly([(inner + t, floor), (-1.3, floor), (-1.6, top), (-2.0, top), (-3.3, floor - 1.0), (-3.3, floor - 1.6),
                   (-2.6, floor - 2.4), (inner + t, floor - 2.4)])
    corner = S.poly([(inner, floor), (inner, floor + 1.0), (inner - 1.0, floor)])
    tab = S.poly([(inner, floor - 2.4), (inner, floor - .6), (inner + t, floor - .2), (inner + t + 4.6, floor - 6.0),
                  (inner + t + 4.6, floor - 8.0), (inner + t + 2.8, floor - 8.0), (inner + .5, floor - 4.6)])
    blade = grow(grow(join(eye, strip, hook, corner, tab), .3), -.3)
    return ext(blade - S.circle(PIN + .4), LATCH)


def sizes(p) -> SimpleNamespace:
    """Everything that follows from the size of a pen. Heights are of the closed case standing on the table."""
    s = SimpleNamespace(slot=p.pen_width + 1.0, long=p.pen_length + 4.0)
    s.lin = s.long + 2 * WALL + 1.0                                            # inside the case
    s.strip = 54.0                                                             # the row for cartridges, needles and wipes
    s.bay = 32.0                                                               # the middle of the tray, for a hand
    s.win = max(4 * s.slot + 6 * THIN + s.bay + 1.0, 3 * s.slot + 2 * THIN + WALL + s.strip)
    s.L, s.W = s.lin + 2 * WALL, s.win + 2 * WALL
    s.strip = s.win - 3 * s.slot - 2 * THIN - WALL
    s.room = max(p.pen_width, 17) + 1.2                                        # height for one layer of pens
    s.tray = FLOOR + s.room                                                    # where the tray rests
    s.rim = round(s.tray + s.room * .56, 2)
    s.top = s.tray + TRAY + s.room + TOP
    s.catch = (s.rim + OFF, s.rim - DROP)                                      # the latch's pin, and the bar it grabs
    s.hinge = s.L / 2 - 36
    s.feet = [(x * (s.L / 2 - 14), y * (s.W / 2 - 14)) for x in (-1, 1) for y in (-1, 1)] if p.feet != "none" else []
    s.dimple = min(1.64, p.foot_height - SEAT - .4)                            # a bit less than a foot stands out, so the case rests on its feet
    s.boss = p.foot_width + 8.2                                                # the thicker round behind each of them
    return s


def each(s, m: M) -> M:
    return join(*[m.translate((*at, 0)) for at in s.feet])


def foot(p) -> M:
    """A printed foot, the size of a bought bumper, with three thin ribs that hold it in the pocket. It prints with the free end down."""
    d, h = p.foot_width, p.foot_height
    ribs = [S.box(.5, .8, SEAT - .3, z=h - SEAT).translate((d / 2 + .1, 0, 0)).rotate((0, 0, a)) for a in (0, 120, 240)]
    return join(S.cyl(d - 1.6, .8, d), S.cyl(d, h - 1.1, z=.8), S.cyl(d, .3, d - .6, z=h - .3), *ribs)


def shell(s, height: float) -> M:
    """The outside, with a slanted edge where it meets the plate."""
    c = rect(s.L, s.W, 8)
    return join(ext(c, height - 1.2, 1.2), M.batch_hull([ext(grow(c, -1.0), .01), ext(c, .2, 1.0)]))


def outside(s, x: float, back: bool, part: M) -> M:
    """Put something made at the wall y = 0 on the back or the front of the case."""
    part = part.translate((x, s.W / 2, 0))
    return part if back else part.mirror((0, 1, 0))


def fences(lines: list, length: float, tall: float, floor: float, posts: float = 0) -> M:
    """The walls between pens: half as high as a pen, lower in the middle for fingers, and as high as ``posts`` at the ends."""
    out = []
    for y in lines:
        side = [(-length / 2 - .5, 0), (length / 2 + .5, 0), (length / 2 + .5, tall), (34, tall), (26, tall * .45), (-26, tall * .45), (-34, tall), (-length / 2 - .5, tall)]
        s = ext(S.poly(side), THIN).rotate((90, 0, 0)).translate((0, y + THIN / 2, floor))
        if posts:
            s = join(s, *[S.box(14, THIN, posts, z=floor).translate((k * (length / 2 - 6.5), y, 0)) for k in (-1, 1)])
        out.append(s)
    return join(*out)


def base(s, p) -> M:
    b = shell(s, s.rim) - S.box(s.lin, s.win, 200, 4, FLOOR)
    deep = s.room - .1
    y0 = -s.win / 2
    lines = [y0 + (k + 1) * s.slot + (k + .5) * THIN for k in range(2)]
    y = y0 + 3 * s.slot + 2 * THIN + WALL / 2                                            # the full wall behind the pens
    inside = [fences(lines, s.lin, s.slot / 2, FLOOR - .01, deep), S.box(s.lin + 1, WALL, deep, z=FLOOR - .01).translate((0, y, 0))]
    mid, x = y + (WALL + s.strip) / 2, -s.lin / 2
    s.cartridges, s.needles = 76.0, (s.lin - 76 - 2 * THIN) * .42
    for w in (s.cartridges, s.needles):
        x += w + THIN
        inside.append(S.box(THIN, s.strip + 1, deep, z=FLOOR - .01).translate((x - THIN / 2, mid, 0)))
    # two combs hold the cartridges up near the top, with air under them for a finger
    n = int(s.strip // 13.4)
    comb = rect(s.strip + 1, 14).translate((0, 7)) - join(*[S.circle(12.6).translate(((i - (n - 1) / 2) * s.strip / n, s.room - 7.4)) for i in range(n)])
    for at in (17.0, 55.0):
        inside.append(ext(comb, WALL).rotate((90, 0, 90)).translate((-s.lin / 2 + at, mid, FLOOR - .01)))
    b = join(b, *inside)
    if s.feet:
        b = join(b, each(s, S.cyl(s.boss, SEAT + LIP - .5, z=.5))) - each(s, S.cyl(p.foot_width + .5, SEAT + .01, z=-.01))
    h, inner = SPAN / 2, 7.78
    for x in (-s.hinge, s.hinge):
        k = join(knuckle(-h, -h + 10.38, s.rim, s.rim - 20, s.rim), knuckle(-inner / 2, inner / 2, s.rim, s.rim - 20, s.rim), knuckle(h - 10.38, h, s.rim, s.rim - 20, s.rim))
        b = join(b, outside(s, x, True, k - S.box(200, 20, 20, z=s.rim).translate((0, -9.8, 0)) - ends(s.rim, False)))   # nothing over the rim
    z = s.catch[1]
    ears = join(knuckle(-h, -h + 10, z, z - 16, z + 6), knuckle(h - 10, h, z, z - 16, z + 6))
    return join(b, outside(s, 0, False, ears - ends(z, False)))


def lid(s, p) -> M:
    """As it sits on the closed case. It prints the other way up."""
    b = (shell(s, s.top - s.rim) - S.box(s.lin, s.win, 200, 4, TOP)).mirror((0, 0, 1)).translate((0, 0, s.top))
    if s.feet:                                                               # wider at the mouth, so the next case finds its place
        deep, d = s.dimple, p.foot_width + 1.2
        b = join(b, each(s, S.cyl(s.boss, deep + LIP - .5, z=s.top - deep - LIP)))
        b -= each(s, join(S.cyl(d, deep + .01, z=s.top - deep), S.cyl(d, .61, d + 1.22, z=s.top - .6)))
    a, w = 7.78 / 2 + GAP, 7.78
    for x in (-s.hinge, s.hinge):
        k = join(*[knuckle(min(q, q + d), max(q, q + d), s.rim, s.top, s.rim) for q, d in ((a, w), (-a, -w))])
        b = join(b, outside(s, x, True, (k ^ under(s)) - S.box(200, 20, 20, z=s.rim - 20).translate((0, -9.8, 0)) - hole(HOLE, -30, 30, s.rim, True)))
    z, h = s.catch[0], SPAN / 2
    ears = join(knuckle(-h, -h + 10, z, s.top, s.rim), knuckle(h - 10, h, z, s.top, s.rim))
    return join(b, outside(s, 0, False, (ears ^ under(s)) - ends(z, True)))


def under(s) -> M:
    return S.box(400, 400, 200, z=s.top - 200)


def tray(s, p) -> M:
    """Standing on the table. The handle is a fin in the middle with room for fingers on both sides, just lower than the lid."""
    L, W, tall = s.lin - 1.0, s.win - 1.0, s.rim - s.tray + 2.6
    slot = (W - s.bay - 6 * THIN) / 4
    b = ext(rect(L, W, 5.5), tall) - S.box(L - 2 * WALL, W - 2 * THIN, 99, 4, TRAY)
    near, half = s.bay / 2 + THIN / 2, s.slot / 2
    b = join(b, fences([k * y for k in (-1, 1) for y in (near, near + slot + THIN)], L - 2 * WALL, half, TRAY - .01))
    # two cross walls carry the fin and tie it to the rest; what is left at each end is a tray for needle tips
    h = s.room - .8
    fin = S.poly([(-1.6, 0), (1.6, 0), (1.6, h - 7.0), (3.6, h - 5.0), (3.6, h - 1.5), (2.1, h), (-2.1, h), (-3.6, h - 1.5), (-3.6, h - 5.0), (-1.6, h - 7.0)])
    side = S.poly([(-37, 0), (37, 0), (37, half), (32, h - 3), (29, h), (-29, h), (-32, h - 3), (-37, half)])
    fin = along_x(fin, -40, 40) ^ ext(side, 40).rotate((90, 0, 0)).translate((0, 20, 0))
    cross = [S.box(WALL, s.bay + .5, half).translate((k * 36.15, 0, 0)) for k in (-1, 1)]
    foot = S.box(72, s.bay + .5, .73)                                              # a thicker floor where it is pulled
    return join(b, join(fin, foot, *cross).translate((0, 0, TRAY - .01)))


def artwork(p):
    """The logo, about 1 wide, or None."""
    if p.picture:
        if p.picture.lower().endswith(".svg"):
            logo = join(*[c for _, c in P.svg_outline(p.picture)])
        else:
            im = P.open_image(p.picture)
            mask = P.subject(im) if p.picture_look == "shape" else P.gray(p.picture, 700)[0] < .5
            logo = P.drop_specks(P.trace(~mask if p.picture_look == "light" else mask, 100 / im.width), .15)
        if logo.is_empty():
            raise ValueError("nothing in that picture stands out; try another look")
        return logo
    if p.emblem == "plus":
        return join(rect(1, .34, .05), rect(.34, 1, .05))
    return None if p.emblem == "none" else S.shape(p.emblem, 1)


def drawing(p, w: float, h: float) -> list[tuple[str, C, str]]:
    """What goes on the lid, seen from above. The logo starts over the words, and each can be moved anywhere in w x h."""
    logo, out, space, high, tall = artwork(p), [], h, 0, 0
    has = p.text.strip()
    if logo is not None:
        logo = S.fit(logo, w, min(p.logo_size, h * .62 if has else h))
        tall = S.size(logo)[1]
        space = h - tall - 6
    if has:
        t = S.text(p.text, p.text_size, p.font, max_w=w, max_h=space)
        high = S.size(t)[1]
    total = high + tall + (6 if high and tall else 0)

    def put(c: C, x: float, y: float) -> C:
        cw, ch = S.size(c)
        lim = lambda v, room: max(-room, min(room, v))
        return S.center(c).translate((lim(x, (w - cw) / 2), lim(y, (h - ch) / 2)))
    if has:
        t = put(t, p.text_x, p.text_y - total / 2 + high / 2)
        out.append(("words", t, p.ink_color))
    if logo is not None:
        logo = put(logo, p.logo_x, p.logo_y + total / 2 - tall / 2)
        out.append(("logo", logo - grow(t, .01) if has else logo, p.logo_color))             # where they cross, the words are on top
    return [x for x in out if not x[1].is_empty()]


def closed(p) -> tuple[SimpleNamespace, dict]:
    """The three big parts where they are in the closed case, and the lid's drawings."""
    s = sizes(p)
    top = lid(s, p)
    art = drawing(p, s.L - 12, s.W - 12)
    if s.feet:
        sockets = join(*[S.circle(p.foot_width + 4).translate(at) for at in s.feet])
        art = [(n, c - sockets, hue) for n, c, hue in art]
    inks = [(n, ext(c, INK).translate((0, 0, s.top - INK)), hue) for n, c, hue in art]
    for _, c, _ in art:                                                     # a hair wider, so the colors touch but share no faces
        top -= ext(grow(c, .01), INK + 1).translate((0, 0, s.top - INK - .005))
    return s, {"base": base(s, p), "lid": top, "tray": tray(s, p).translate((0, 0, s.tray)), "inks": inks}


def apart(s, made: dict, p) -> list:
    """The case with its lid and tray lifted off, to look at: on the plate the lid lies on its face."""
    up = lambda m, z: m.translate((0, 0, z))
    blade = latch(s.catch[0] - s.catch[1]).transform([[0, 0, 1, -LATCH / 2], [1, 0, 0, OFF], [0, 1, 0, s.catch[0] - .7]])
    feet = [Part("feet", each(s, S.cyl(p.foot_width, p.foot_height, z=SEAT - p.foot_height)), p.base_color if p.feet == "printed" else "#3a3d42")] if s.feet else []
    return [Part("base", made["base"], p.base_color), *feet, Part("tray", up(made["tray"], 34), p.tray_color), Part("lid", up(made["lid"], 78), p.base_color),
            Part("latch", up(outside(s, 0, False, blade), 78), p.latch_color), *[Part(n, up(m, 78), hue) for n, m, hue in made["inks"]]]


def trial(s, made: dict, p) -> Build:
    """The corners that matter, cut out of the real case: one hinge and the latch, to try before the long print."""
    front = S.box(56, 30, 200).translate((0, -s.W / 2 - 5, 0))
    back = S.box(56, 30, 200, z=s.rim - 21).translate((s.hinge, s.W / 2 + 5, 0))
    over = lambda m: m.rotate((0, 180, 0))
    hue = p.base_color
    parts = [Part("latch side of the case", made["base"] ^ front, hue, "a"), Part("latch side of the lid", over(made["lid"] ^ front), hue, "b"),
             Part("hinge side of the case", made["base"] ^ back, hue, "c"), Part("hinge side of the lid", over(made["lid"] ^ back), hue, "d"),
             Part("latch", latch(s.catch[0] - s.catch[1]), p.latch_color, "latch")]
    if p.pins == "printed":
        parts += [Part(f"pin {i + 1}", pin(), hue, f"pin {i + 1}") for i in range(3)]
    notes = ["Put it together like the real case: the lid should swing freely, and the latch should click with a firm thumb press."]
    if s.feet:                                                               # one pocket, one dimple and a foot, to try bought bumpers in
        x, y = s.feet[-1]
        parts += [Part("pocket under the case", made["base"] ^ S.cyl(23, SEAT + LIP).translate((x, y, 0)), hue, "pocket"),
                  Part("dimple in the lid", over(made["lid"] ^ S.cyl(23, s.dimple + LIP, z=s.top - s.dimple - LIP).translate((x, y, 0))), hue, "dimple"),
                  Part("foot", foot(p), hue, "foot")]
        notes.append("The two round pieces show how a foot or a bought bumper sits under the case and in the lid.")
    return Build(parts, notes)


@tool("pen_case", "Insulin and peptide pen case", "home",
      "Seven pens, needles, cartridges and wipes in a stackable case with a lift-out tray, strong hinges and your logo on the lid.",
      [words("text", "Words on the lid", "", 60, example="Insulin Pens", help="Use | to start a new line."), FONT, num("text_size", "Letter height", 15, 5, 50, step=1),
       pick("emblem", "Logo", "heart", [("none", "None"), ("heart", "Heart"), ("plus", "Plus"), ("drop", "Drop"), ("star", "Star"), ("shield", "Shield"), ("flower", "Flower"), ("leaf", "Leaf"), ("paw", "Paw"), ("cat", "Cat")]),
       upload("picture", "logo", "Your own logo", required=False, help="An SVG, or a simple picture with strong contrast. It takes the place of the logo above."),
       pick("picture_look", "What to keep of it", "dark", [("dark", "The dark parts"), ("light", "The light parts"), ("shape", "Its outline, filled")], advanced=True),
       num("logo_size", "Logo height", 34, 8, 90, step=1),
       num("text_x", "Words, side to side", 0, -90, 90, step=1, moves=("words", "x"), help="You can also drag the words in the picture."), num("text_y", "Words, front to back", 0, -90, 90, step=1, moves=("words", "y")),
       num("logo_x", "Logo, side to side", 0, -90, 90, step=1, moves=("logo", "x"), help="You can also drag the logo in the picture."), num("logo_y", "Logo, front to back", 0, -90, 90, step=1, moves=("logo", "y")),
       color("base_color", "Case color", "#f4f4f2"), color("ink_color", "Word color", "#1d3557"), color("logo_color", "Logo color", "#1d3557"),
       color("tray_color", "Tray color", "#f4f4f2", help="A second color here makes the print much slower. The lid's words and logo hardly do."),
       color("latch_color", "Latch color", "#f4f4f2", advanced=True),
       pick("pins", "Hinge pins", "printed", [("printed", "Printed, nothing to buy"), ("screws", "M5 x 40 screws and lock nuts, 4 of each")]),
       pick("make", "Make", "case", [("case", "The whole case"), ("test", "A small test of the hinge, latch and feet")]),
       pick("feet", "Feet for stacking", "printed", [("printed", "Printed feet"), ("bumpers", "Stick-on bumpers"), ("none", "No feet, flat lid and bottom")], help="Feet sit in four pockets under the case and drop into four dimples in the lid of the case below."),
       num("foot_width", "Foot or bumper width", 12.75, 8, 16, step=.05, advanced=True), num("foot_height", "Foot or bumper height", 3.5, 2.6, 6, step=.1, advanced=True),
       num("pen_length", "Longest pen", 177, 100, 185, step=1), num("pen_width", "Thickest pen", 22, 14, 23, advanced=True)],
      "insulin peptide injector diabetes needle cartridge vial alcohol wipe medical medicine travel organizer glp", print_with={"wall_loops": "4", "enable_support": "0"})
def pen_case(p):
    s, made = closed(p)
    if p.make == "test":
        return trial(s, made, p)
    flip = lambda m: m.rotate((0, 180, 0)).translate((0, s.W + OFF + R + 3, s.top))   # the lid's ears fit between the hinges
    white = p.base_color
    parts = [Part("base", made["base"], white, "base"), Part("lid", flip(made["lid"]), white, "lid")]
    parts += [Part(n, flip(m), hue, "lid") for n, m, hue in made["inks"]]
    side = s.L / 2 + 4                                                                # everything else goes to the right of them
    y = -s.W / 2 - 12
    t = made["tray"].translate((0, 0, -s.tray)).rotate((0, 0, 90))
    b = t.bounding_box()
    parts.append(Part("tray", t.translate((side - b[0], y - b[1], 0)), p.tray_color, "tray"))
    y += b[4] - b[1] + 6
    if p.pins == "printed":
        one = pin().rotate((0, 0, 90))
        parts += [Part(f"pin {i + 1}", one.translate((side + 5 + i * 11.5, y, 0)), white, f"pin {i + 1}") for i in range(4)]
    blade = latch(s.catch[0] - s.catch[1]).rotate((0, 0, 90))
    b = blade.bounding_box()
    parts.append(Part("latch", blade.translate((side + 48 - b[0], y - b[1], 0)), p.latch_color, "latch"))
    if p.feet == "printed":
        parts += [Part(f"foot {i + 1}", foot(p).translate((side + 94 + i % 2 * 20, y + 8.6 + i // 2 * 20, 0)), white, f"foot {i + 1}") for i in range(4)]
    how = ("Push a printed pin into each hinge and two into the latch, from the round side, until the split end clicks." if p.pins == "printed" else
           "Use four M5 x 40 socket head screws with lock nuts: two hinges, the latch, and the bar it grabs. Stop tightening while the lid still swings freely.")
    notes = [f"Holds pens up to {p.pen_length:g} mm long and {p.pen_width:g} mm thick: 4 in the tray and 3 under it.", how, "No supports needed. 4 walls and 0.24 mm layers are fast and strong here."]
    if p.feet == "printed":
        notes.append("Press the four feet into the pockets under the case, ribs first, with a drop of glue. Bumpers of the same size fit there too.")
    elif p.feet == "bumpers":
        notes.append(f"Stick four bumpers, {p.foot_width:g} mm wide and {p.foot_height:g} mm high, into the pockets under the case.")
    warnings = [] if s.L + s.win + 3 <= 326.5 and s.W <= 138 else ["At this length not everything fits on one H3C plate. Print the tray by itself."]
    return Build(parts, notes, warnings, laid=True, show=apart(s, made, p))
