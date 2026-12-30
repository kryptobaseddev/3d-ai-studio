"""Bolts, nuts and the parts that hold things together."""
from __future__ import annotations

from . import shapes as S
from .core import Build, Part, color, num, pick, tool, yes
from .shapes import M, join

# ISO coarse pitch, head across flats, head height, nut height
METRIC = {"M4": (4, .7, 7, 2.8, 3.2), "M5": (5, .8, 8, 3.5, 4.7), "M6": (6, 1.0, 10, 4, 5.2), "M8": (8, 1.25, 13, 5.3, 6.8), "M10": (10, 1.5, 16, 6.4, 8.4),
          "M12": (12, 1.75, 18, 7.5, 10.8), "M16": (16, 2.0, 24, 10, 14.8), "M20": (20, 2.5, 30, 12.5, 18), "M24": (24, 3.0, 36, 15, 21.5), "M30": (30, 3.5, 46, 18.7, 25.6)}


@tool("bolt", "Bolt and nut", "parts", "Threaded bolts, matching nuts and washers in metric or your own size.",
      [pick("size", "Size", "M10", list(METRIC) + [("custom", "My own size")]), num("length", "Thread length", 30, 5, 200), pick("head", "Head", "hex", [("hex", "Hex"), ("knob", "Finger knob"), ("socket", "Round with hex hole"), ("none", "No head, threaded rod")]),
       yes("nut", "Nut", True), yes("washer", "Washer"), num("fit", "Thread gap", .4, .1, 1.2, step=.05, help="Raise this if the nut is tight."),
       num("diameter", "Thread width", 10, 4, 80, show_if={"size": ["custom"]}, step=.1), num("pitch", "Distance between threads", 1.5, .7, 10, step=.05, show_if={"size": ["custom"]}), color("base_color", "Colour", "#6c757d")],
      "screw nut washer thread fastener rod metric", ("Bolt Factory",))
def bolt(p):
    if p.size == "custom":
        d, pitch = p.diameter, p.pitch
        if pitch > d / 3:
            raise ValueError("the threads are too far apart for that width")
        af, hh, nh = d * 1.6, d * .65, d * .85
    else:
        d, pitch, af, hh, nh = METRIC[p.size]
    screw = S.thread(d - .1, pitch, p.length)
    parts = []
    if p.head == "none":
        parts.append(Part("rod", screw, p.base_color, "rod"))
    else:
        if p.head == "hex":
            head = S.prism(6, af, hh)
        elif p.head == "knob":
            r = d * 1.25
            head = S.soft(S.circle(2 * r) - join(*S.polar(S.circle(r * .5, 32).translate((0, r * 1.12)), 8)), max(hh, 6), 1.2, True)
        else:
            head = S.cyl(d * 1.5, d) - S.prism(6, d * .8 + .2, d * .55).translate((0, 0, -.01))
        top = head.bounding_box()[5]
        parts.append(Part("bolt", join(head, screw.translate((0, 0, top - .01))), p.base_color, "bolt"))
    if p.nut:
        cut = join(S.thread(d + p.fit, pitch, nh + 2, lead_in=False).translate((0, 0, -1)), S.cyl(d + p.fit + .3, pitch, d - pitch, z=-.01), S.cyl(d - pitch, pitch, d + p.fit + .3, z=nh - pitch + .01))
        parts.append(Part("nut", S.prism(6, af, nh) - cut, p.base_color, "nut"))
    if p.washer:
        parts.append(Part("washer", S.ring(d * 2, d + .6, max(1.2, d * .15)), p.base_color, "washer"))
    small = d < 8
    return Build(parts, ["Print the bolt standing up for smooth threads, or lying down if it must take a pull. Standing bolts snap between layers.", "Printed bolts are for light work, not for anything that holds a person or a heavy load."],
                 [f"{p.size if p.size != 'custom' else 'This size'} threads are very fine for a 0.4 mm nozzle. Use 0.12 mm layers, or M8 and up."] if small else [])


@tool("spacer", "Spacer or washer", "parts", "A ring, tube or foot in the exact size you need.",
      [num("outside", "Outside width", 20, 3, 250, step=.1), num("hole", "Hole width", 8.4, 0, 240, step=.1), num("height", "Height", 10, .4, 250, step=.1), pick("shape", "Shape", "round", [("round", "Round"), ("hex", "Hex")]), num("flange", "Wider foot", 0, 0, 80, help="How much wider the bottom is. 0 for none."), color("base_color", "Colour", "#6c757d")],
      "washer standoff bushing ring tube foot leg riser", ())
def spacer(p):
    if p.hole > p.outside - 1.6:
        raise ValueError("the hole must be at least 1.6 mm smaller than the outside")
    b = S.cyl(p.outside, p.height) if p.shape == "round" else S.prism(6, p.outside, p.height)
    if p.flange:
        b = join(b, S.cyl(p.outside + p.flange, min(2.4, p.height / 2)))
    if p.hole:
        b -= S.cyl(p.hole, p.height + 2, z=-1)
    return Build([Part("spacer", b, p.base_color)])


def rect_slot(c: float):
    """Mouth of a snap clip: narrower than the cable, with a flared entry."""
    return S.poly([(-c * .36, 0), (c * .36, 0), (c * .36, c * .55), (c * .62, c * .95), (-c * .62, c * .95), (-c * .36, c * .55)])


@tool("cable_clip", "Cable clip", "parts", "Snap-in clips that hold cables along a desk or wall.",
      [num("cable", "Cable width", 6, 2, 30, step=.1), num("count", "Cables side by side", 3, 1, 10, unit="", step=1), num("width", "Clip width", 14, 6, 60), yes("screw", "Screw hole"), color("base_color", "Colour", "#343a40")],
      "cord wire desk management holder", ())
def cable_clip(p):
    n, c, t = int(p.count), p.cable + .3, 2.4
    step = c + 2 * t
    L = n * step + (14 if p.screw else 0)
    prof = S.rect(L, 3, .8).translate((0, 1.5))
    x0 = -L / 2 + step / 2
    for i in range(n):
        at = (x0 + i * step, 3 + c / 2 - .6)
        prof = join(prof, S.circle(c + 2 * t, 64).translate(at))
    for i in range(n):
        at = (x0 + i * step, 3 + c / 2 - .6)
        prof -= join(S.circle(c, 64).translate(at), rect_slot(c).translate(at))
    prof ^= S.rect(9999, 9999).translate((0, 4999.5))
    b = S.ext(prof, p.width)
    if p.screw:
        b -= S.cyl(4.4, 40).rotate((90, 0, 0)).translate((L / 2 - 6, 20, p.width / 2))
    return Build([Part("clip", b, p.base_color)], ["It prints on its side so the clips flex without snapping. PETG lasts longest. Fix it with double-sided tape."])
