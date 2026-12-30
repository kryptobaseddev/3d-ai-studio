"""Things made from a picture. Every one also works with words when there is no picture."""
from __future__ import annotations

import math

import numpy as np

from . import pictures as P
from . import shapes as S
from .core import Build, Part, color, num, pick, tool, upload, whole, words, yes
from .names import FONT, GIFT, backing, loop_at, plate_room, slotted_stand
from .shapes import C, M, ext, grow, join, rect

ART = [upload("image", "image", "Picture", False, help="A simple picture on a plain background works best."),
       words("text", "Or words", "", 40, help="Used when there is no picture. Use | to start a new line."),
       pick("look", "Look", "colors", [("colors", "Flat colours"), ("relief", "Raised like a coin"), ("silhouette", "One-colour outline")]),
       whole("colors", "Colours", 4, 2, 8, show_if={"look": ["colors"]}),
       pick("outline", "Edge", "follow", [("follow", "Follow the picture")] + [(s, s.replace("_", " ").capitalize()) for s in GIFT + ["square"]])]
ART_COLORS = [color("base_color", "Base colour", "#ffffff"), color("ink_color", "Lettering or outline colour", "#1f3a5f"),
              num("thickness", "Base thickness", 2.4, 1, 12, step=.2, advanced=True), num("margin", "Space around the picture", 2.5, .8, 15, advanced=True, step=.1), FONT]


def art(p, w: float) -> tuple[C, object]:
    """(outline of the plate, function(z) -> coloured parts to put on top of it)."""
    follow = p.outline == "follow"
    if not p.image:
        if not p.text.strip():
            raise ValueError("add a picture, or type some words to use instead")
        if follow:
            t = S.text(p.text, 40, p.font)
            t = S.fit(t, w - 2 * p.margin, w * 1.1)
            plate = backing(t, p.margin)
        else:
            plate = S.shape(p.outline, w)
            rw, rh, at = plate_room(plate)
            t = S.text(p.text, 90, p.font, max_w=rw, max_h=rh).translate(at)
        return plate, lambda z: [Part("lettering", ext(t, 1.0, z), p.ink_color)]
    im = P.open_image(p.image)
    mask = P.subject(im) if follow or p.look == "silhouette" else np.ones((im.height, im.width), bool)
    ys, xs = np.nonzero(mask)
    box = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
    im, mask = im.crop(box), mask[box[1]:box[3], box[0]:box[2]]
    H, W = mask.shape
    k = (w - 2 * p.margin) / max(W, H)
    spot = (0, 0)
    if follow:
        plate = backing(P.trace(mask, k), p.margin)
        clip = None
    else:
        plate = S.shape(p.outline, w)
        inner = grow(plate, -1.2)
        x0, y0, x1, y1 = inner.bounds()
        if p.look != "silhouette":
            k = max((x1 - x0) / W, (y1 - y0) / H)          # fill the shape, cropping what sticks out
        else:
            rw, rh, spot = plate_room(plate, 3, W / H)
            k = min(rw / W, rh / H)
        clip = inner
    if p.look == "relief":
        def parts(z):
            lum = np.asarray(im.convert("L"), float) / 255
            step = max(1, int(max(W, H) / 320))
            lum = lum[::step, ::step]
            from scipy import ndimage
            f = ndimage.gaussian_filter(lum, .8)
            lo, hi = np.percentile(f, (2, 98))
            f = np.clip((f - lo) / max(hi - lo, .05), 0, 1)
            r = S.relief(.5 + 1.9 * f, W * k, H * k).translate((0, 0, z - .1))
            cut = P.trace(mask, k) if follow else clip
            return [Part("picture", r ^ ext(cut, 9, z - .1), p.base_color)]
        return plate, parts
    areas = [(p.ink_color, P.drop_specks(P.trace(mask, k), 1).translate(spot))] if p.look == "silhouette" else P.color_areas(im, mask, p.colors, k)

    def flat(z):
        return [Part(f"colour {i + 1}", ext(c if clip is None else c ^ clip, .8, z), col) for i, (col, c) in enumerate(areas)]
    return plate, flat


def keepsake(id, name, blurb, w, lo, hi, keywords, covers, extra=(), finish=None, group="pictures", **defaults):
    """Register one picture product. ``finish(p, plate, put)`` returns a Build; the default is a plain plate."""
    params = [*ART, num("size", "Size", w, lo, hi), *extra, *ART_COLORS]
    if defaults:
        params = [type(q)(**{**q.__dict__, **({"default": defaults[q.name]} if q.name in defaults else {})}) for q in params]
    tool(id, name, group, blurb, params, keywords, covers)(lambda p: finish(p, *art(p, p.size)))


def body(p, plate, put, piece="main", thick=None):
    t = thick or p.thickness
    return [Part("base", ext(plate, t), p.base_color, piece)] + [Part(q.name, q.solid, q.color, piece) for q in put(t)]


def cut_all(parts, tool_):
    return [Part(q.name, q.solid - tool_, q.color, q.piece) for q in parts]


def with_loop(p, plate, put):
    add, cut = loop_at(plate, p.hole)
    return Build(cut_all(body(p, join(plate, add), put), ext(cut, 40, -1)))


HOLE = lambda d: num("hole", "Ring hole", d, 1.5, 12)
keepsake("picture_keychain", "Picture keychain", "A picture as a keychain.", 50, 20, 120, "photo logo key ring bag tag pet",
         ("Keychain Maker", "Photo to Charm"), [HOLE(5)], with_loop)
keepsake("charm", "Charm", "A small picture charm for a bracelet, zip or shoe.", 22, 10, 50, "photo jewellery pendant necklace",
         ("Photo to Charm",), [HOLE(2.4)], with_loop, margin=1.2, thickness=1.8, colors=3)
keepsake("picture_ornament", "Picture ornament", "A picture as a hanging ornament.", 80, 35, 200, "photo christmas pet family",
         ("Christmas Ornament Maker",), [HOLE(4)], with_loop, outline="circle")


def _earrings(p, plate, put):
    one = with_loop(p, plate, put).parts
    two = [Part(q.name, q.solid.mirror((1, 0, 0)), q.color, "right") for q in one]
    return Build([Part(q.name, q.solid, q.color, "left") for q in one] + two, ["Use nickel-free hooks. Printed plastic should not go through the ear itself."])


keepsake("earrings", "Earrings", "A matching pair, one mirrored.", 28, 12, 70, "jewellery dangle pair", ("Earring Maker",), [HOLE(1.8)], _earrings,
         margin=1.2, thickness=1.6, colors=3)


def _magnet(p, plate, put):
    hole = S.circle(p.magnet + .3)
    if (grow(hole, 1) - plate).area() > .5:
        raise ValueError("that magnet does not fit; make the picture bigger")
    t = max(p.thickness, p.magnet_depth + 1)
    parts = body(p, plate, put, thick=t)
    parts[0].solid -= ext(hole, p.magnet_depth + .1)
    return Build(parts, ["Glue the magnet into the hole on the back."], ["Keep small magnets away from young children."])


keepsake("magnet", "Fridge magnet", "A picture with a hole on the back for a round magnet.", 55, 20, 150, "photo fridge", ("Magnet Maker", "Image to Badge Reel"),
         [num("magnet", "Magnet width", 10, 3, 40, step=.1), num("magnet_depth", "Magnet thickness", 2, .8, 6, step=.1)], _magnet)


def _coaster(p, plate, put):
    rim = plate - grow(plate, -2.2)
    parts = body(p, plate, put)
    top = max(q.solid.bounding_box()[5] for q in parts)
    parts = cut_all(parts, ext(rim, 9, p.thickness))
    return Build(parts + [Part("rim", ext(rim, top - p.thickness + .8, p.thickness), p.ink_color)] if p.rim else body(p, plate, put),
                 ["PLA goes soft at about 60 °C, so use PETG if hot mugs will sit on it."])


keepsake("coaster", "Coaster", "A drinks coaster with your picture and a rim.", 95, 60, 140, "drink mug cup photo table", ("Coaster Maker",),
         [yes("rim", "Raised rim", True)], _coaster, outline="circle", thickness=3)


def _badge(p, plate, put):
    parts = body(p, plate, put)
    parts[0].solid -= ext(S.circle(p.reel + .4), .8) if (grow(S.circle(p.reel), 1) - plate).area() < .5 else M()
    return Build(parts, ["Glue it to the front of a badge reel. The shallow circle on the back lines it up."])


keepsake("badge_reel", "Badge reel cover", "A picture cover for a work or nurse badge reel.", 42, 25, 70, "id nurse teacher lanyard", ("Image to Badge Reel",),
         [num("reel", "Reel front width", 30, 15, 45)], _badge)


def _straw(p, plate, put):
    t = p.straw + .4 + 2.6
    parts = body(p, plate, put, thick=t)
    y0 = plate.bounds()[1]
    deep = min(p.straw_depth, (plate.bounds()[3] - y0) * .7)
    x = (plate.bounds()[0] + plate.bounds()[2]) / 2
    neck = rect(p.straw + 5, deep + 4, 1).translate((x, y0 + deep / 2))
    parts[0].solid = join(parts[0].solid, ext(neck, t)) - S.bore(p.straw + .4, 2 * deep, "y").translate((x, y0 - 2, t / 2 - (p.straw + .4) * .1))
    return Build(parts, ["Wash it by hand and use it as a decoration. Printed plastic is not food safe."])


keepsake("straw_topper", "Straw topper", "A picture that slides onto a drinking straw.", 38, 20, 80, "tumbler cup drink", ("Image to Straw Topper",),
         [num("straw", "Straw width", 7.8, 4, 15, step=.1), num("straw_depth", "How far the straw goes in", 18, 8, 50)], _straw)


def _hair(p, plate, put):
    x0, y0, x1, y1 = plate.bounds()
    w = max(22, (x1 - x0) * .55)
    x = (x0 + x1) / 2
    n = p.room
    bar = join(rect(w * .6, n + 14).translate((x, y0 - n / 2)), rect(w, 7, 3).translate((x, y0 - n - 3)))
    return Build(body(p, join(plate, bar), put), ["Wrap hair ties around the narrow part."])


keepsake("hair_tie_holder", "Hair tie holder", "A picture card that hair ties wrap around.", 60, 35, 120, "bow scrunchie", ("Image to Hair Tie Holder",),
         [num("room", "Room for hair ties", 45, 20, 120)], _hair, thickness=3)


def _tab(p, plate, put):
    x0, y0, x1, y1 = plate.bounds()
    x = (x0 + x1) / 2
    add, cut = loop_at(plate, 5)
    tongue = S.C.batch_hull([rect(16, 2).translate((x, y0 + 6)), rect(11, 2, .9).translate((x, y0 - 19))])
    parts = cut_all(body(p, join(plate, add, tongue), put, thick=max(3, p.thickness)), ext(cut, 40, -1))
    t = max(3, p.thickness)
    wedge = ext(S.poly([(y0 - 21, .9), (y0 - 21, 9), (y0 - 2, 9), (y0 - 2, t)]), 40).translate((0, 0, -20)).rotate((90, 0, 90)).translate((x, 0, 0))
    parts[0].solid -= wedge
    return Build(parts, ["Slide the thin tip under a can's ring and lift.", "Use PETG and 5 walls, because PLA tips snap."])


keepsake("can_opener", "Can tab opener", "A picture keychain that lifts drink-can tabs and saves your nails.", 45, 25, 90, "nail saver soda pop", ("Image to Nail Saver",), [], _tab)


def _on_stand(p, plate, put):
    x0, y0, x1, y1 = plate.bounds()
    w = (x1 - x0)
    foot = rect(w * .6, 12, 1).translate(((x0 + x1) / 2, y0 - 2))
    return join(plate, foot), w


def _phone(p, plate, put):
    plate, w = _on_stand(p, plate, put)
    t = max(3.2, p.thickness)
    parts = body(p, plate, put, "picture", t)
    deep = p.phone + 34
    base = S.soft(rect(max(64, w * .75), deep + 22, 6), 14, 2)
    base -= S.box(200, p.phone, 40).rotate((-14, 0, 0)).translate((0, -deep / 2 + 6, 5))
    base -= S.box(200, t + .35, 40).rotate((-14, 0, 0)).translate((0, -deep / 2 + 6 + p.phone / 2 + t / 2 + 9, 5))
    return Build(parts + [Part("stand", base, p.ink_color, "stand")], ["Slide the picture into the back slot. The phone rests in the front slot."])


keepsake("phone_stand", "Picture phone stand", "Your picture holds up a phone.", 95, 60, 160, "holder dock desk", ("Image to Phone Holder",),
         [num("phone", "Phone thickness with case", 12, 7, 20)], _phone)


def _notes(p, plate, put):
    pad, t = p.pad + 2, 2.4
    tray = S.box(pad + 2 * t, pad + 2 * t, p.depth + t, 3) - S.box(pad, pad, 99, 1, t)
    tray -= S.box(pad * .4, 40, 99, 4, t).translate((0, -pad / 2, 0))
    slot = S.box(pad + 2 * t, p.thickness + 5, 14, 2).translate((0, pad / 2 + t + p.thickness / 2 + 1, 0))
    tray = join(tray, slot) - S.box(p.size * .6 + .6, p.thickness + .35, 40, z=3).translate((0, pad / 2 + t + p.thickness / 2 + 1, 0))
    plate, _ = _on_stand(p, plate, put)
    return Build(body(p, plate, put, "picture") + [Part("tray", tray, p.ink_color, "tray")], ["Press the picture into the slot behind the pad."])


keepsake("note_holder", "Sticky note holder", "A tray for sticky notes with your picture standing behind.", 80, 40, 110, "post-it memo pad desk teacher",
         ("Image to Sticky Note Holder",), [num("pad", "Note size", 76, 35, 130), num("depth", "Pad height", 18, 5, 60)], _notes)


def _candle(p, plate, put):
    d, t = p.holds + 1.2, 2.4
    cup = S.cyl(d + 2 * t, p.cup + t) - S.cyl(d, 99, z=t)
    back = d / 2 + t + p.thickness / 2 + 1.5
    w = p.size * .6 + 10
    base = join(cup, S.box(w, p.thickness + 7, 16, 2).translate((0, back, 0)), S.box(min(w, d), back, 4).translate((0, back / 2, 0)))
    base -= S.box(p.size * .6 + .6, p.thickness + .35, 60, z=3).translate((0, back, 0))
    base -= S.cyl(d, 99, z=t)
    plate, _ = _on_stand(p, plate, put)
    return Build(body(p, plate, put, "picture") + [Part("holder", base, p.ink_color, "holder")], ["Measure what you want it to hold and set the width to match."],
                 ["Use battery candles only. A real flame will melt it and can start a fire."] if p.what == "candle" else [])


keepsake("picture_holder", "Picture holder", "Holds a candle, soap or sanitizer bottle in front of your picture.", 110, 60, 200, "candle soap sanitizer bottle lotion bathroom",
         ("Bath & Body Works Candle Holder", "Bath & Body Works Soap Holder", "Bath & Body Works Hand Sanitizer Holder"),
         [pick("what", "What it holds", "candle", [("candle", "Battery candle"), ("bottle", "Bottle")]), num("holds", "Its width", 80, 20, 130), num("cup", "Cup height", 22, 8, 100)], _candle)


def _topper(p, plate, put):
    t = 2
    sock = ext(S.circle(p.cap + .4 + 2 * t) - S.circle(p.cap + .4), p.grip + 1.6) + S.cyl(p.cap + .4 + 2 * t, 1.6)
    return Build(body(p, plate, put, "picture") + [Part("socket", sock, p.base_color, "socket")], ["Glue the socket to the back of the picture, then push it onto the cap."])


keepsake("cap_topper", "Cap topper", "A picture that pushes onto a tube or bottle cap.", 45, 20, 100, "hand cream lotion lid pen", ("Image to Hand Cream Topper",),
         [num("cap", "Cap width", 25, 6, 80, step=.1), num("grip", "Grip depth", 8, 3, 30)], _topper)


def _bag(p, plate, put):
    peg = join(S.cyl(p.bag_hole - .5, p.wall + 1.2), S.soft(S.circle(p.bag_hole + 9), 2.4, 1))
    return Build(body(p, plate, put, "picture") + [Part("back button", peg, p.ink_color, "back button")],
                 ["Push the button through the bag from the inside and glue the picture to it.", "Measure your bag's holes first. Sizes differ between brands."])


keepsake("bag_charm", "Tote bag charm", "A picture that buttons into the holes of a rubber tote or clog.", 50, 20, 110, "bogg beach shoe", ("Bogg Bag Charm Builder",),
         [num("bag_hole", "Hole width", 13, 5, 40), num("wall", "Bag thickness", 5, 1, 15)], _bag)


def _tray(p, plate, put):
    wall = plate - grow(plate, -2.4)
    parts = cut_all(body(p, plate, put), ext(wall, 9, p.thickness))
    return Build(parts + [Part("wall", ext(wall, p.depth, p.thickness), p.ink_color)])


keepsake("trinket_tray", "Trinket tray", "A small tray in the shape of your picture.", 120, 60, 240, "ring dish catch all key jewellery glass cocktail snack", ("Photo to Trinket Tray", "Cocktail Glass Tray Maker"),
         [num("depth", "Wall height", 14, 5, 50)], _tray, margin=6)


def _cookie(p, plate, put):
    parts = [Part("cookie", S.soft(plate, p.thickness, 1.6, True), "#d9a05b")] + put(p.thickness)
    return Build(parts, ["This is a toy or decoration. Do not put it in food."])


keepsake("play_cookie", "Play cookie", "A pretend decorated cookie for a play kitchen or tray display.", 70, 30, 120, "fake food icing toy tiered tray christmas",
         ("Image to Cookie", "Cookie Decorator"), [], _cookie, thickness=7, margin=4)


# ---------------------------------------------------------------- light and layers

@tool("lithophane", "Lithophane", "pictures", "A photo that appears when light shines through it.",
      [upload("image", "image", "Photo"), pick("style", "Shape", "flat", [("flat", "Flat panel with a stand"), ("curved", "Curved, stands by itself"),
       ("lamp", "Round lamp shade"), ("card", "Card with a frame")]), num("width", "Width", 100, 40, 300, help="On a lamp the photo goes round four times, so the lamp is about 1.3 times this wide."),
       num("thinnest", "Thinnest part", .6, .4, 2, step=.1, advanced=True), num("thickest", "Thickest part", 3, 1.5, 6, step=.1), yes("invert", "Swap light and dark", advanced=True),
       words("caption", "Caption", "", 40), color("base_color", "Colour", "#f8f6f0")],
      "photo light lamp night light picture backlit", ("Lithophane Maker", "Image to Lampshade", "Lithophane Card Builder"))
def lithophane(p):
    if p.thickest <= p.thinnest:
        raise ValueError("the thickest part must be thicker than the thinnest part")
    z, asp = P.gray(p.image, 420)
    if not p.invert:
        z = 1 - z
    t = p.thinnest + z * (p.thickest - p.thinnest)
    w, h = p.width, p.width * asp
    notes = ["Print it standing up in white PLA with 100% infill and 0.12 to 0.16 mm layers."]
    if p.style == "lamp":
        t = np.hstack([t, t[:, ::-1], t, t[:, ::-1]])        # every other copy is mirrored, so the edges meet
        R = p.width * 4 / 2 / math.pi
        a = np.linspace(0, 2 * math.pi, t.shape[1], endpoint=False)
        zs = np.linspace(h, 0, t.shape[0])
        out = np.dstack([(R + t) * np.sin(a), -(R + t) * np.cos(a), np.repeat(zs[:, None], len(a), 1)]).transpose(1, 0, 2)
        inn = np.dstack([R * np.sin(a) * np.ones_like(t), -R * np.cos(a) * np.ones_like(t), np.repeat(zs[:, None], len(a), 1)]).transpose(1, 0, 2)
        shade = S.grid_solid(out, inn, wrap=True)
        rims = join(*[S.ring(2 * (R + p.thickest), 2 * R - 2, 2.4).translate((0, 0, q)) for q in (0, h - 2.4)])
        base = S.cyl(2 * (R + p.thickest) + 8, 4) + S.ring(2 * R - 3, 2 * R - 7, 12)
        base -= S.cyl(min(42, 2 * R - 14), 99, z=-1) + S.box(9, 3 * R, 3).translate((0, R * 1.5, 0))
        return Build([Part("shade", join(shade, rims), p.base_color, "shade"), Part("base", base, "#4a4a4a", "base")],
                     notes[:1] + [f"The base has a {min(42, 2 * R - 14):.0f} mm hole for a small LED light and a slot for its cable."], ["Use an LED light only. Other bulbs get hot enough to melt it."])
    if p.style == "curved":
        R = w * .8
        n, m = t.shape
        a = (np.linspace(-w / 2, w / 2, m) / R)[None, :].repeat(n, 0)
        zs = np.linspace(h, 0, n)[:, None].repeat(m, 1)
        s = S.grid_solid(np.dstack([(R + t) * np.sin(a), R - (R + t) * np.cos(a), zs]), np.dstack([R * np.sin(a), R - R * np.cos(a), zs]))
        return Build([Part("panel", s, p.base_color)], notes)
    s = S.relief(t, w, h)
    if p.style == "card":
        fr = 5
        cap = 12 if p.caption.strip() else 0
        out = rect(w + 2 * fr, h + 2 * fr + cap, 4).translate((0, -cap / 2))
        frame = ext(out - rect(w - .4, h - .4), p.thickest + 1)
        parts = [Part("photo", s, p.base_color), Part("frame", frame - s, "#22223b")]
        if cap:
            parts.append(Part("caption", ext(S.text(p.caption, 7, "bold", max_w=w).translate((0, -h / 2 - cap / 2 - 1)), .8, p.thickest + 1), p.base_color))
        return Build(parts + [Part("stand", slotted_stand(w * .7, p.thickest + 1.4), "#22223b", "stand")], ["Print it with 100% infill. Hold it to a window or put a light behind it."])
    edge = ext(rect(w + 4, h + 4) - rect(w - .4, h - .4), p.thickest)
    parts = [Part("panel", S.stand_up(join(s, edge)), p.base_color, "panel"), Part("stand", slotted_stand(w * .7, p.thickest), p.base_color, "stand")]
    return Build(parts, notes)


@tool("filament_art", "Filament painting", "pictures", "A shaded picture made by stacking thin layers of a few filaments.",
      [upload("image", "image", "Picture"), num("width", "Width", 120, 40, 300), whole("tones", "Filaments", 4, 2, 8), num("layer", "Layer height", .08, .06, .2, step=.02),
       whole("layers_per_tone", "Layers for each filament", 4, 1, 12), num("base", "Base thickness", .6, .3, 3, step=.1),
       color("dark", "Darkest filament", "#141414"), color("light", "Lightest filament", "#ffffff"), yes("frame", "Add a frame")],
      "hueforge layered painting poster color swap", ("Filament Art Factory", "Lithophane Maker"))
def filament_art(p):
    from scipy import ndimage
    z, asp = P.gray(p.image, 420)
    w, h = p.width, p.width * asp
    z = ndimage.gaussian_filter(z, .8)
    k = w / z.shape[1]
    n = p.tones * p.layers_per_tone - 1
    lerp = lambda f: "#" + "".join(f"{round(int(p.dark[i:i + 2], 16) * (1 - f) + int(p.light[i:i + 2], 16) * f):02x}" for i in (1, 3, 5))
    frame = rect(w + 8, h + 8, 1) - rect(w - .5, h - .5)
    base = rect(w, h)
    parts, notes = [], []
    for t in range(p.tones):
        z0 = p.base + max(0, t * p.layers_per_tone - 1) * p.layer
        slabs = [ext(base, p.base)] if t == 0 else []
        for q in range(p.layers_per_tone):
            i = t * p.layers_per_tone + q
            if i == 0:
                continue
            mask = np.pad(z > i / (n + 1), 3, mode="edge")
            c = P.trace(mask, k, .6, .05) ^ base
            slabs.append(ext(c, p.layer, p.base + (i - 1) * p.layer))
        parts.append(Part(f"filament {t + 1}", join(slabs), lerp(t / max(1, p.tones - 1))))
        if t:
            notes.append(f"Change to filament {t + 1} at {z0:.2f} mm.")
    if p.frame:
        parts.append(Part("frame", ext(frame, p.base + n * p.layer + 1.5), p.dark))
    return Build(parts, [f"Slice with {p.layer:g} mm layers, a {p.layer:g} mm first layer and 100% infill."] + notes +
                 ["With an AMS, the 3MF already has the colours. How they blend depends on how see-through your filaments are."])


@tool("cookie_cutter", "Cookie cutter", "pictures", "A cutter in any shape, with an optional stamp for the details.",
      [upload("image", "image", "Picture", False), pick("shape", "Or a ready shape", "heart", list(S.SHAPES)), words("text", "Or letters", "", 12),
       num("size", "Size", 80, 25, 200), num("height", "Height", 15, 8, 40), num("blade", "Cutting edge", .8, .4, 2, step=.1), yes("stamp", "Add a stamp", True),
       color("base_color", "Colour", "#ef476f")], "baking dough clay fondant biscuit stamp", ("Cookie Cutter Factory",))
def cookie_cutter(p):
    lines = C()
    if p.image:
        im = P.open_image(p.image)
        mask = P.subject(im)
        k = p.size / max(np.ptp(np.nonzero(mask)[0]), np.ptp(np.nonzero(mask)[1]))
        c = S.fill(P.trace(mask, k, 1.5))
        lum = np.asarray(im.convert("L"), float)
        dark = (lum < np.median(lum[mask]) - 35) & mask
        if dark.any():
            lines = P.drop_specks(grow(P.trace(dark, k), .25), 1.5)
        b = c.bounds()
        off = (-(b[0] + b[2]) / 2, -(b[1] + b[3]) / 2)
        c, lines = c.translate(off), lines.translate(off)
    elif p.text.strip():
        t = S.fit(S.text(p.text, 40, "rounded"), p.size)
        c = backing(t, 4)
        lines = grow(t, -.8) - grow(t, -2)
    else:
        c = S.shape(p.shape, p.size)
        lines = grow(c, -5) - grow(c, -6.4)
    c = grow(grow(c, 1.5), -1.5)                             # round off corners that would trap dough
    bits = c.decompose()
    c = max(bits, key=lambda q: q.area())
    ring_ = lambda o: grow(c, o) - c
    cutter = join(ext(ring_(4), 2.4), ext(ring_(1.6), p.height * .6), ext(ring_(p.blade), p.height))
    parts = [Part("cutter", cutter, p.base_color, "cutter")]
    if p.stamp:
        face = grow(c, -.7)
        back = ext(face, 2.4)
        inner = lines ^ grow(face, -1)
        parts.append(Part("stamp", join(back, ext(inner, 3, 2.4)).mirror((1, 0, 0)), p.base_color, "stamp"))
        parts.append(Part("stamp handle", S.box(min(26, p.size * .4), 8, 14, 2), p.base_color, "stamp handle"))
    return Build(parts, (["The stamp is mirrored so the dough comes out the right way. Glue the handle to its back."] if p.stamp else []) +
                 ["Printed layers can hold bacteria. Wash it by hand, use it for one session, or put food film over the dough."],
                 ["Only the largest shape was used, because a cutter must be one piece."] if len(bits) > 1 else [])


@tool("stained_glass", "Stained glass picture", "pictures", "A picture as coloured see-through panes with dark lines between them.",
      [upload("image", "image", "Picture"), num("width", "Width", 120, 50, 280), whole("colors", "Colours", 5, 2, 8), whole("panes", "How many panes", 60, 8, 400),
       num("lead", "Line width", 1.6, .8, 5, step=.1), num("thickness", "Glass thickness", 1, .4, 3, step=.1), yes("loop", "Add a hanging loop", True), color("ink_color", "Line colour", "#111111")],
      "suncatcher window mosaic", ("Photo to Stained Glass",))
def stained_glass(p):
    from skimage.segmentation import slic
    im = P.open_image(p.image, 420)
    a = np.asarray(im)
    mask = a[..., 3] > 128
    seg = slic(a[..., :3], n_segments=p.panes, compactness=14, sigma=1.5, start_label=1, mask=mask if not mask.all() else None)
    k = p.width / seg.shape[1]
    means = {i: a[seg == i][:, :3].mean(0) for i in np.unique(seg) if i > 0}
    from scipy.cluster.vq import kmeans2
    ids = list(means)
    v = np.array([means[i] for i in ids])
    n = min(p.colors, len(ids))
    cent, lab = kmeans2(v, n, minit="++", seed=1)
    panes: dict[int, list] = {}
    whole_ = P.trace(mask, k) if not mask.all() else rect(p.width, seg.shape[0] * k)
    for i, l in zip(ids, lab):
        c = grow(P.trace(seg == i, k, 1.2), -p.lead / 2)
        if not c.is_empty():
            panes.setdefault(int(l), []).append(c)
    outer = join(whole_, grow(whole_, 2.4))
    glass = {l: join(cs) ^ whole_ for l, cs in panes.items()}
    lead = outer - join(*glass.values())
    parts = []
    if p.loop:
        add, cut = loop_at(outer, 4)
        lead = join(lead, add - outer) - cut
        glass = {l: c - cut for l, c in glass.items()}
    parts.append(Part("lines", ext(lead, p.thickness + .8), p.ink_color))
    parts += [Part(f"glass {l + 1}", ext(c, p.thickness), "#%02x%02x%02x" % tuple(int(np.clip(x, 0, 255)) for x in cent[l])) for l, c in glass.items()]
    return Build(parts, ["Use clear or see-through filament for the glass colours, then hang it in a window."])


@tool("papel_picado", "Paper-cut panel", "pictures", "A picture or words cut out of a thin banner with a scalloped edge.",
      [upload("image", "image", "Picture", False), words("text", "Or words", "Fiesta", 40), num("width", "Width", 140, 60, 280), num("thickness", "Thickness", 1.2, .6, 4, step=.1),
       num("bridge", "Thinnest strip left", 1.2, .6, 4, step=.1), color("base_color", "Colour", "#d81159"), FONT],
      "banner party mexican stencil cut out", ("Photo to Papel Picado",))
def papel_picado(p):
    w = p.width
    if p.image:
        z, asp = P.gray(p.image, 360)
        ih = min((w - 24) * asp, w * 1.3)
        z = P.crop(z, ih / (w - 24))
        from scipy import ndimage
        z = ndimage.gaussian_filter(z, 1.5)
        from skimage.filters import threshold_otsu
        art_ = P.trace(z > threshold_otsu(z), (w - 24) / z.shape[1], 1)
    else:
        art_ = S.text(p.text or "Fiesta", w * .3, p.font, max_w=w - 30)
        ih = S.size(art_)[1] + 14
    h = ih + 46
    sheet = join(rect(w, h - 8).translate((0, 4)), *[S.circle(w / 8).translate((-w / 2 + w / 16 + i * w / 8, -h / 2 + 8)) for i in range(8)])
    art_ = grow(grow(art_, -p.bridge / 2), p.bridge / 2)
    holes = [art_.translate((0, 6))]
    n = int(w // 14)
    x = (np.arange(n) - (n - 1) / 2) * 14
    for y in (6 + ih / 2 + 8, 6 - ih / 2 - 8):
        holes += [S.circle(6, 4 if i % 2 else 24).translate((q, y)) for i, q in enumerate(x)]
    holes += [S.circle(w / 22).translate((-w / 2 + w / 16 + i * w / 8, -h / 2 + 7)) for i in range(8)]
    cut = sheet - join(holes)
    bits = sorted(cut.decompose(), key=lambda q: -q.area())
    # islands would fall out: hold each one with straight strips to the sheet
    keep = bits[0]
    for b in bits[1:]:
        if b.area() < 4:
            continue
        x0, y0, x1, y1 = b.bounds()
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        keep = join(keep, b, rect(w - 6, p.bridge).translate((0, cy)) ^ sheet) if (y1 - y0) < (x1 - x0) * 3 else join(keep, b, rect(p.bridge, h - 12).translate((cx, 0)) ^ sheet)
    rod = rect(w, 7, 3).translate((0, h / 2 + 1))
    keep = join(keep, rod)
    for s in (-1, 1):
        keep -= S.circle(3.2).translate((s * (w / 2 - 5), h / 2 + .8))
    return Build([Part("panel", ext(keep, p.thickness), p.base_color)], ["Thread string through the two top holes to hang it."],
                 [f"{len(bits) - 1} loose islands were tied in with thin strips."] if len(bits) > 1 else [])


@tool("svg_to_model", "SVG to 3D", "pictures", "Gives a flat drawing or logo thickness, keeping its colours.",
      [upload("svg", "svg", "SVG drawing"), num("width", "Width", 80, 5, 320), num("thickness", "Thickness", 3, .4, 100, step=.2),
       yes("base", "Put it on a base plate"), num("base_thickness", "Base thickness", 2, .6, 20, step=.2, show_if={"base": [True]}), num("margin", "Base border", 3, 0, 40, show_if={"base": [True]}),
       color("base_color", "Base colour", "#ffffff"), num("edge", "Rounded edge", 0, 0, 10, advanced=True, step=.1)],
      "logo vector extrude laser icon", ("SVG to STL",))
def svg_to_model(p):
    layers = P.svg_outline(p.svg)
    b = join(*[c for _, c in layers]).bounds()
    k = p.width / (b[2] - b[0])
    put = lambda c: c.translate((-(b[0] + b[2]) / 2, -(b[1] + b[3]) / 2)).scale((k, k)).simplify(.01)
    layers = [(col, put(c)) for col, c in layers]
    z = p.base_thickness if p.base else 0
    parts = [Part(f"shape {i + 1}", (S.soft(c, p.thickness, p.edge) if p.edge else ext(c, p.thickness)).translate((0, 0, z)), col) for i, (col, c) in enumerate(layers)]
    if p.base:
        parts.insert(0, Part("base", ext(backing(join(*[c for _, c in layers]), p.margin) if p.margin else S.fill(join(*[c for _, c in layers])), z), p.base_color))
    return Build(parts)


@tool("picture_to_model", "Picture to flat 3D", "pictures", "Turns a drawing or logo into a raised model. For a full 3D figure from a photo, use the Make screen.",
      [upload("image", "image", "Picture"), num("width", "Size", 80, 10, 320), num("thickness", "Thickness", 4, .6, 60, step=.2),
       pick("look", "Look", "solid", [("solid", "Solid cut-out"), ("layers", "Colour layers"), ("relief", "Raised by brightness")]), whole("colors", "Colours", 4, 2, 8, show_if={"look": ["layers"]}),
       yes("invert", "Swap high and low", advanced=True), color("base_color", "Colour", "#3a86ff")],
      "image to stl logo drawing kids art relief heightmap silhouette", ("Image to STL",))
def picture_to_model(p):
    if p.look == "relief":
        z, asp = P.gray(p.image, 420)
        z = 1 - z if p.invert else z
        w, h = (p.width, p.width * asp) if asp <= 1 else (p.width / asp, p.width)
        return Build([Part("relief", S.relief(1 + z * p.thickness, w, h), p.base_color)])
    im = P.open_image(p.image)
    mask = P.subject(im)
    ys, xs = np.nonzero(mask)
    k = p.width / max(np.ptp(xs), np.ptp(ys))
    if p.look == "solid":
        return Build([Part("shape", ext(P.trace(mask, k), p.thickness), p.base_color)])
    areas = P.color_areas(im, mask, p.colors, k)
    base = P.trace(mask, k)
    parts = [Part("back", ext(base, p.thickness * .5), areas[0][0])]
    return Build(parts + [Part(f"colour {i + 1}", ext(c, p.thickness * (.5 + .12 * i), p.thickness * .5), col) for i, (col, c) in enumerate(areas)])


@tool("tool_tracer", "Tool tray from a photo", "home", "Traces things in a photo and makes a tray with a fitted hole for each.",
      [upload("image", "image", "Photo from straight above", help="Lay the items on plain paper and take the photo from directly above."),
       num("photo_width", "Real width of the photo", 297, 20, 1500, help="How wide the area in the photo is. A sheet of A4 on its side is 297 mm."),
       num("depth", "Hole depth", 15, 3, 60), num("clearance", "Extra room", .8, 0, 5, step=.1), num("border", "Border", 8, 3, 40), yes("finger", "Finger notches", True), color("base_color", "Colour", "#2d3142")],
      "shadow board foam insert organizer drawer kit outline custom", ("Photo to Organizer", "Bathroom Organizer"))
def tool_tracer(p):
    im = P.open_image(p.image, 900)
    mask = P.subject(im)
    k = p.photo_width / im.width
    c = P.drop_specks(grow(S.fill(P.trace(mask, k, 1.5)), p.clearance), 40)
    if c.is_empty():
        raise ValueError("no items were found; use plain paper and even light")
    x0, y0, x1, y1 = c.bounds()
    mid = ((x0 + x1) / 2, (y0 + y1) / 2)
    tray = S.soft(rect(x1 - x0 + 2 * p.border, y1 - y0 + 2 * p.border, 6), p.depth + 2, 1).translate((*mid, 0))
    tray -= ext(c, 99, 2)
    if p.finger:
        for b in c.decompose():
            q = b.bounds()
            if min(q[2] - q[0], q[3] - q[1]) > 8:
                wide = q[2] - q[0] < q[3] - q[1]
                n = rect((q[2] - q[0] + 16) if wide else 20, 20 if wide else (q[3] - q[1] + 16), 9).translate(((q[0] + q[2]) / 2, (q[1] + q[3]) / 2))
                tray -= ext(n ^ rect(x1 - x0 + 2 * p.border - 5, y1 - y0 + 2 * p.border - 5).translate(mid), 99, 2 + p.depth * .45)
    return Build([Part("tray", tray, p.base_color)], [f"Found {len(c.decompose())} item{'s' if len(c.decompose()) != 1 else ''}. Measure one hole in the preview against the real thing before you print."])
