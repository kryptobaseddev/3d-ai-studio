"""Names and gifts."""
from __future__ import annotations

import datetime as dt
import json
import math
import os
import wave

import numpy as np

from . import pictures as P
from . import shapes as S
from .core import Build, Part, color, num, numbers, pick, tool, upload, whole, words, yes
from .shapes import C, M, ext, grow, join, rect

INK, BASE = "#ffffff", "#2f6fdb"
FONT = pick("font", "Lettering", "bold", S.FONT_CHOICES)
GIFT = ["circle", "heart", "star", "rounded", "flower", "hexagon", "shield", "cloud", "paw", "bone", "cat", "bear", "leaf", "drop"]
FESTIVE = ["tree", "stocking", "sweater", "mitten", "gingerbread", "circle", "star", "heart", "house"]


def colors(base=BASE, ink=INK):
    return [color("base_color", "Main colour", base), color("ink_color", "Lettering colour", ink)]


def backing(c: C, margin: float) -> C:
    """One solid outline behind loose letters; bridges any that still float free."""
    b = S.fill(grow(c, margin))
    bits = b.decompose()
    if len(bits) > 1:
        x0, _, x1, _ = c.bounds()
        ys = sorted((p.bounds() for p in bits), key=lambda q: q[1])
        lines = {round((q[1] + q[3]) / 2, 0) for q in ys}
        bars = [rect(x1 - x0, max(margin, 3)).translate(((x0 + x1) / 2, y)) for y in lines]
        spine = rect(max(margin * 2, 6), max(lines) - min(lines) + 1).translate(((x0 + x1) / 2, (max(lines) + min(lines)) / 2))
        b = S.fill(join(b, spine, *bars))
    return b


def loop_at(c: C, hole: float, side: str = "top", wall: float = 2.4) -> tuple[C, C]:
    """(ring to add, hole to cut) for a key ring or string, sitting on the edge of the outline."""
    x0, y0, x1, y1 = c.bounds()
    if side == "top":
        strip = c ^ rect(hole + wall, 4 * (y1 - y0)).translate(((x0 + x1) / 2, (y0 + y1) / 2))
        at = ((x0 + x1) / 2, (strip.bounds()[3] if not strip.is_empty() else y1) + hole * .35)
    else:
        ym = (y0 + y1) / 2
        strip = c ^ rect(4 * (x1 - x0), hole + wall).translate(((x0 + x1) / 2, ym))
        at = ((strip.bounds()[0] if not strip.is_empty() else x0) - hole * .35, ym)
    return S.circle(hole + 2 * wall).translate(at), S.circle(hole).translate(at)


def lettered(plate: C, ink: C, thick: float, raised: float, p, piece="main", sink=0.0) -> list[Part]:
    return [Part("base", ext(plate, thick), p.base_color, piece), Part("lettering", ext(ink, raised + sink, thick - sink), p.ink_color, piece)]


@tool("name_sign", "Name sign", "names", "A name or short phrase as a desk sign, door plate or outlined lettering.",
      [words("text", "Name or words", "Olivia", 60, required=True, help="Use | to start a new line."),
       pick("style", "Style", "outline", [("outline", "Letters on an outline"), ("plate", "Letters on a plate"),
                                          ("standing", "Letters that stand up"), ("tall_tag", "Tall hanging tag")]),
       num("height", "Letter height", 30, 6, 150), FONT, num("thickness", "Thickness", 3, 1, 30, help="Standing letters use at least 12 mm."),
       num("raised", "How far letters stick out", 1.6, .4, 10, advanced=True, step=.2), num("margin", "Space around letters", 4, 1.5, 25, advanced=True),
       yes("holes", "Add screw holes", False, show_if={"style": ["plate"]}), *colors()],
      "nameplate door desk plaque house family sign word text letters welcome office",
      ("Name Maker", "Nameplate Maker", "Text Maker", "Family House Sign Maker", "Kifuda Maker"))
def name_sign(p):
    if p.style == "tall_tag":
        chars = [c for c in p.text if not c.isspace() and c != "|"]
        t = S.text("|".join(chars), p.height, p.font)
        w, h = S.size(t)
        plate = rect(w + 2 * p.margin + 4, h + 2 * p.margin + 12, 3).translate((0, 4))
        plate -= S.circle(5).translate((0, h / 2 + p.margin + 4))
        return Build(lettered(plate, t, p.thickness, p.raised, p))
    t = S.text(p.text, p.height, p.font)
    w, h = S.size(t)
    if p.style == "standing":
        bar_h = max(p.height * .14, 3)
        foot = rect(w + 6, bar_h, 1).translate((0, -h / 2 - bar_h / 2 + p.height * .06))
        lines = [ext(join(t, foot), max(p.thickness, 12))]
        loose = lines[0].decompose()
        notes = ["Print it lying on its back, then stand it up."]
        if len(loose) > 1:      # dots, accents and upper lines need something to hold on to
            rib = ext(S.fill(grow(t, 1.2)), 2)
            for _ in range(6):
                if len(join(lines[0], rib).decompose()) == 1:
                    break
                rib = join(rib, ext(rect(3, h).translate((0, 0)), 2), ext(rect(w, 3), 2))
            lines.append(rib)
            notes.append("A thin backing joins the loose parts of the letters.")
        return Build([Part("letters", join(lines), p.base_color)], notes)
    if p.style == "plate":
        plate = rect(w + 2 * p.margin + (12 if p.holes else 0), h + 2 * p.margin, 4)
        if p.holes:
            for s in (-1, 1):
                plate -= S.circle(4.4).translate((s * (S.size(plate)[0] / 2 - 6), 0))
        rim = plate - grow(plate, -1.2) if not p.holes else C()
        return Build(lettered(plate, join(t, rim), p.thickness, p.raised, p))
    return Build(lettered(backing(t, p.margin), t, p.thickness, p.raised, p))


@tool("initial_sign", "Big initial with a name", "names", "One large letter with a full name running across it.",
      [words("name", "Name", "Mason", 24, required=True), words("initial", "Letter", "", 2, help="Leave empty to use the first letter."),
       num("height", "Height of the big letter", 90, 25, 230), FONT, pick("name_font", "Name lettering", "script", S.FONT_CHOICES),
       num("thickness", "Thickness", 5, 2, 25), yes("loop", "Add a hanging loop"), *colors("#e4572e")],
      "monogram letter nursery wall initial keychain", ("Name Maker", "Initial & Name Keychain"))
def initial_sign(p):
    big = S.text((p.initial or p.name.strip()[:1]).upper(), p.height, p.font)
    w, _ = S.size(big)
    t = S.text(p.name, p.height * .30, p.name_font, max_w=max(w * 1.7, p.height * 1.2))
    back = backing(t, max(1.6, p.height * .03))
    body = join(big, back)
    if p.loop:
        add, cut = loop_at(big, max(4, p.height * .05))
        body = join(body, add) - cut
    return Build(lettered(body, t, p.thickness, max(1.2, p.thickness * .4), p))


@tool("name_keychain", "Name keychain", "names", "A name tag with a ring hole, as an outline or on a shape.",
      [words("text", "Name", "Leo", 40, required=True, help="Use | to start a new line."),
       pick("shape", "Shape", "outline", [("outline", "Follow the letters")] + [(s, s.replace("_", " ").capitalize()) for s in GIFT]),
       num("size", "Longest side", 60, 20, 150), FONT, num("thickness", "Thickness", 2.6, 1.2, 8, step=.2),
       num("hole", "Ring hole", 5, 2.5, 12), *colors("#ff7a59")],
      "key ring bag tag backpack luggage pet dog tag zipper", ("Keychain Maker", "Initial & Name Keychain", "Botanical Keepsakes"))
def name_keychain(p):
    if p.shape == "outline":
        t = S.text(p.text, 14, p.font)
        k = (p.size - 6 - p.hole) / S.size(t)[0]
        t = t.scale((min(k, 3),) * 2)
        plate = backing(t, 2.4)
        add, cut = loop_at(plate, p.hole, "left")
    else:
        plate = S.shape(p.shape, p.size)
        room = plate_room(plate)
        t = S.text(p.text, 60, p.font, max_w=room[0], max_h=room[1]).translate(room[2])
        add, cut = loop_at(plate, p.hole)
    return Build(lettered(join(plate, add) - cut, t - grow(cut, .8), p.thickness, 1.0, p))


def plate_room(plate: C, margin: float = 2.5, aspect: float = 2.0) -> tuple[float, float, tuple]:
    """Largest roughly aspect-shaped rectangle that fits inside an outline: (width, height, centre)."""
    inner = grow(plate, -margin)
    x0, y0, x1, y1 = inner.bounds()
    best = (0, 0, 0, (0, 0))
    for cy in np.linspace(y0, y1, 15)[1:-1]:
        for h in np.linspace(.12, .9, 14) * (y1 - y0):
            band = inner ^ rect(3 * (x1 - x0), h).translate(((x0 + x1) / 2, cy))
            if band.is_empty():
                continue
            for w in np.linspace(.95, .2, 12) * (x1 - x0):
                r = rect(w, h).translate(((x0 + x1) / 2, cy))
                if (r - inner).area() < 1e-3 * r.area():
                    score = min(w, h * aspect * 1.6) * min(h, w / aspect * 1.6)
                    if score > best[0]:
                        best = (score, w, h, ((x0 + x1) / 2, cy))
                    break
    if not best[0]:
        return (x1 - x0) * .6, (y1 - y0) * .3, ((x0 + x1) / 2, (y0 + y1) / 2)
    return best[1:]


@tool("cake_topper", "Cake topper", "names", "A name, number or message on stakes that push into a cake.",
      [words("text", "Message", "Happy|Birthday", 60, required=True, help="Use | to start a new line."), words("number", "Big number", "", 3),
       num("width", "Width", 130, 40, 240), pick("font", "Lettering", "script", S.FONT_CHOICES), num("stake", "Stake length", 70, 25, 130),
       num("thickness", "Thickness", 3, 2, 6), *colors("#d4a017", "#fff6dc")],
      "birthday wedding party cupcake age", ("Cake Topper",))
def cake_topper(p):
    t = S.text(p.text, 40, p.font)
    t = S.fit(t, p.width - 8)
    ink = [t]
    if p.number:
        n = S.text(p.number, S.size(t)[0] * .42, "chunky")
        ink.append(n.translate((0, t.bounds()[1] - S.size(n)[1] / 2 - 3)))
    ink = join(ink)
    plate = backing(ink, 3)
    x0, y0, x1, y1 = plate.bounds()
    for s in (-1, 1):
        x = (x0 + x1) / 2 + s * (x1 - x0) * .22
        col = plate ^ rect(4, 999).translate((x, 0))
        top = col.bounds()[1] + 4 if not col.is_empty() else y0 + 4
        plate = join(plate, S.poly([(x - 2, top), (x + 2, top), (x + 2, y0 - p.stake + 8), (x, y0 - p.stake), (x - 2, y0 - p.stake + 8)]))
    return Build(lettered(plate, ink, p.thickness, 1.0, p), ["Wrap the stakes in food film, or push them into food-safe straws, before they touch the cake."])


@tool("letter_beads", "Letter beads", "names", "A set of beads that spell a word on a cord.",
      [words("text", "Word", "BESTIE", 24, required=True), pick("shape", "Bead", "cube", [("cube", "Cube"), ("round", "Round")]),
       num("size", "Bead size", 10, 6, 40), num("hole", "Cord hole", 2.5, 1, 12), FONT, *colors("#f7f4ea", "#e4405f")],
      "bracelet necklace jewellery alphabet", ("Letter Bead Factory",))
def letter_beads(p):
    if p.hole > p.size * .5:
        raise ValueError("the cord hole is too big for that bead")
    parts = []
    for i, ch in enumerate([c for c in p.text if not c.isspace()]):
        body = S.soft(rect(p.size, p.size, p.size * .18) if p.shape == "cube" else S.circle(p.size), p.size * .8, p.size * .1, True)
        body -= S.bore(p.hole, p.size * 2).translate((0, 0, p.size * .36))
        ink = ext(S.text(ch, p.size * .58, p.font, max_w=p.size * .68), 1.0, p.size * .8 - .5)
        parts += [Part(f"bead {ch}", body - ink, p.base_color, f"{i + 1} {ch}"), Part(f"letter {ch}", ink, p.ink_color, f"{i + 1} {ch}")]
    return Build(parts)


@tool("balloon_letters", "Balloon letters", "names", "Puffy letters and numbers that look like foil balloons.",
      [words("text", "Letters", "LOVE", 20, required=True), num("height", "Height", 60, 15, 220), num("puff", "Puffiness", 14, 4, 60),
       pick("font", "Lettering", "rounded", S.FONT_CHOICES), yes("joined", "Join into one piece"), color("base_color", "Colour", "#f2b8c6")],
      "bubble puffy inflated party number", ("Balloon Letter Maker",))
def balloon_letters(p):
    def puff(c):
        return S.soft(grow(c, p.height * .03), p.puff, p.puff * .92, layer=.3)
    if p.joined:
        t = S.text(p.text, p.height, p.font)
        return Build([Part("letters", join(puff(t), ext(backing(t, 1.5), 2)), p.base_color)])
    return Build([Part(ch, puff(S.text(ch, p.height, p.font)), p.base_color, f"{i + 1} {ch}")
                  for i, ch in enumerate(c for c in p.text if not c.isspace())],
                 ["For a rounder balloon, print two of each with the second one mirrored, and glue them back to back."])


@tool("name_cuff", "Name bracelet", "names", "An open cuff bracelet with a word around it.",
      [words("text", "Word", "Dream", 24, required=True), num("wrist", "Wrist, measured around", 165, 110, 240), num("width", "Band width", 16, 8, 45),
       num("thickness", "Band thickness", 2.2, 1.4, 5, step=.2), FONT, *colors("#7b5ea7")],
      "jewellery bangle", ("Text Bracelet Maker",))
def name_cuff(p):
    # an oval sits flatter on a wrist than a circle
    ratio = .78
    t = np.linspace(0, 2 * math.pi, 1441)
    oval = np.column_stack([np.sin(t), -ratio * np.cos(t)])
    arc = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(oval, axis=0), axis=1))])
    k = (p.wrist + 8) / arc[-1]
    length = arc[-1] * k - 28

    def bend(v):
        s = (v[:, 0] / k) % arc[-1]
        a = np.interp(s, arc, t)
        n = np.column_stack([np.sin(a) * ratio, -np.cos(a)])
        n /= np.linalg.norm(n, axis=1)[:, None]
        q = np.column_stack([np.sin(a), -ratio * np.cos(a)]) * k + n * v[:, 2:3]
        return np.column_stack([q, v[:, 1]])
    band = ext(rect(length, p.width, p.width * .45), p.thickness)
    ink = ext(S.text(p.text, p.width * .62, p.font, max_w=length * .55, max_h=p.width * .8), 1.0, p.thickness - .05)
    f = lambda s: s.refine_to_length(1.2).warp_batch(bend)
    return Build([Part("band", f(band), p.base_color), Part("lettering", f(ink), p.ink_color)],
                 ["It prints standing on its edge. PETG bends better than PLA for this."])


def qr_code(data: str, side: float) -> tuple[C, float]:
    import segno
    rows = [list(r) for r in segno.make(data, error="m", micro=False).matrix]
    n = len(rows)
    q = side / n
    cells = []
    for y, r in enumerate(rows):
        x = 0
        while x < n:
            if r[x]:
                e = x
                while e < n and r[e]:
                    e += 1
                cells.append(rect((e - x) * q + .02, q + .02).translate((((x + e) / 2 - n / 2) * q, (n / 2 - y - .5) * q)))
                x = e
            else:
                x += 1
    return join(cells), q


@tool("qr_sign", "QR code sign", "names", "A code people can scan, for a link, Wi-Fi, menu or contact details.",
      [words("link", "Link or text", "https://example.com", 300, required=True), words("caption", "Caption", "Scan me", 50),
       words("wifi_password", "Wi-Fi password", "", 63, help="Fill this in to make a Wi-Fi code. Put the network name in the first box.", advanced=True),
       num("size", "Code size", 60, 25, 200), pick("mount", "How it is used", "stand", [("stand", "Stands on a table"), ("flat", "Lies flat"), ("wall", "Screws to a wall"), ("keychain", "Keychain")]),
       num("thickness", "Thickness", 3, 1.6, 8), color("base_color", "Background", "#ffffff"), color("ink_color", "Code", "#111111")],
      "wifi menu business payment scan url review", ("QR Code Builder", "Image to Pay Wand"))
def qr_sign(p):
    esc = lambda s: "".join("\\" + c if c in '\\;,:"' else c for c in s)
    data = f"WIFI:T:WPA;S:{esc(p.link)};P:{esc(p.wifi_password)};;" if p.wifi_password else p.link
    code, q = qr_code(data, p.size)
    lum = lambda h: sum(int(h[i:i + 2], 16) * w for i, w in ((1, .3), (3, .59), (5, .11)))
    warn = []
    if lum(p.base_color) - lum(p.ink_color) < 90:
        warn.append("Phones may not read this. Use a dark code on a light background.")
    if q < .8:
        warn.append(f"Each square is only {q:.1f} mm. Make the code at least {math.ceil(.8 / q * p.size)} mm for a 0.4 mm nozzle.")
    edge = q * 4
    ink = [code]
    w, y0 = p.size + 2 * edge, -p.size / 2 - edge
    if p.caption:
        t = S.text(p.caption, p.size * .11, "bold", max_w=p.size)
        ink.append(t.translate((0, y0 - S.size(t)[1] / 2 + edge * .3)))
        y0 -= S.size(t)[1] + 1
    foot = 8 if p.mount == "stand" else 0
    y0 -= foot
    plate = rect(w, p.size / 2 + edge - y0, 3).translate((0, (p.size / 2 + edge + y0) / 2))
    if p.mount == "keychain":
        add, cut = loop_at(plate, 5)
        plate = join(plate, add) - cut
    if p.mount == "wall":
        c = plate.bounds()
        plate = join(plate, rect(w + 22, 16, 4).translate((0, (c[1] + c[3]) / 2)))
        for s in (-1, 1):
            plate -= S.circle(4.4).translate((s * (w / 2 + 5.5), (c[1] + c[3]) / 2))
    parts = lettered(plate, join(ink), p.thickness, .8, p)
    if p.mount == "stand":
        parts.append(Part("stand", slotted_stand(w * .8, p.thickness), p.ink_color, "stand"))
    return Build(parts, ["Test the code with your phone before you print it.", "It needs two colours so that phones can read it."], warn)


def slotted_stand(w: float, thick: float, lean: float = 12) -> M:
    """Foot with a leaning slot for a flat panel. The bottom 7 mm of the panel goes in."""
    body = S.soft(rect(w, 34, 5), 13, 2)
    cut = S.box(w + 20, thick + .35, 40).rotate((-lean, 0, 0)).translate((0, -2, 5))
    return body - cut


@tool("hidden_tag", "NFC or magnet tag", "names", "A tag with a sealed pocket for an NFC sticker or a magnet.",
      [words("text", "Words", "Tap me", 40), pick("shape", "Shape", "circle", GIFT), num("size", "Size", 45, 20, 120),
       pick("inside", "Hidden inside", "nfc", [("nfc", "NFC sticker"), ("magnet", "Magnet")]), num("pocket", "Pocket width", 25.6, 3, 60, step=.1),
       num("pocket_depth", "Pocket depth", .8, .2, 6, step=.1), yes("loop", "Add a ring hole"), FONT, *colors("#1b998b")],
      "nfc tap smart fridge magnet spool filament", ("NFC Tag Maker", "Magnet Maker"))
def hidden_tag(p):
    plate = S.shape(p.shape, p.size)
    if (S.circle(p.pocket + 2.4) - plate).area() > .5:
        raise ValueError(f"the {p.pocket:g} mm pocket does not fit in that shape; make the tag bigger or pick a rounder shape")
    under = .6
    thick = under + p.pocket_depth + 1.0
    body = plate
    if p.loop:
        add, cut = loop_at(plate, 5)
        body = join(plate, add) - cut
    base = ext(body, thick) - ext(S.circle(p.pocket), p.pocket_depth, under)
    parts = [Part("base", base, p.base_color)]
    if p.text.strip():
        rw, rh, at = plate_room(plate)
        parts.append(Part("lettering", ext(S.text(p.text, 60, p.font, max_w=rw, max_h=rh).translate(at), .8, thick), p.ink_color))
    z = under + p.pocket_depth
    return Build(parts, [f"Pause the print at {z:.1f} mm (layer {round(z / .2)} with 0.2 mm layers), drop the "
                         f"{'sticker' if p.inside == 'nfc' else 'magnet'} in, then resume. In Bambu Studio, right-click the layer slider and add a pause."],
                 ["Use a magnet that is no thicker than the pocket. A loose magnet can jump to the nozzle, so glue it in."] if p.inside == "magnet" else [])


@tool("jar_label", "Clip-on label", "names", "A label that clips over the edge of a jar, bin or basket.",
      [words("text", "Label", "Oregano", 30, required=True), num("width", "Width", 50, 20, 150), num("height", "Height", 18, 10, 60),
       num("rim", "Edge thickness it clips on", 2.5, .8, 25, step=.1), num("reach", "Clip length", 16, 8, 60), FONT, *colors("#3f704d")],
      "pantry spice shelf tag flag basket bin", ("Pantry Flags",))
def jar_label(p):
    t = 1.8
    # side view, printed upside down so nothing hangs in the air
    side = join(rect(t, p.height).translate((0, p.height / 2)), rect(p.rim + 2 * t, t).translate((p.rim / 2 + t / 2, t / 2)),
                S.poly([(p.rim + t / 2, 0), (p.rim + 1.5 * t, 0), (p.rim + 1.5 * t - .35, p.reach), (p.rim + t / 2 - .35, p.reach)]))
    body = ext(side, p.width).rotate((90, 0, 90)).translate((-p.width / 2, 0, 0))
    ink = ext(S.text(p.text, p.height * .6, p.font, max_w=p.width - 5, max_h=p.height - 5).rotate(180), .8)
    ink = S.stand_up(ink).translate((0, -t / 2 + .01, p.height / 2 + t / 2))
    return Build([Part("clip", body, p.base_color), Part("lettering", ink, p.ink_color)], ["It prints upside down. That is the right way up for the printer."])


@tool("phone_grip_top", "Phone grip top", "names", "A named cover that sticks on a round phone grip.",
      [words("text", "Name", "Mia", 24, required=True), pick("shape", "Shape", "circle", ["circle", "heart", "rounded", "flower", "star", "cat", "bear"]),
       num("size", "Size", 42, 25, 70), num("thickness", "Thickness", 2.4, 1.6, 6, step=.2), FONT, *colors("#ff9fb2")],
      "popsocket holder", ("Phone Grip Name Maker",))
def phone_grip_top(p):
    plate = S.shape(p.shape, p.size)
    w, h, at = plate_room(plate, 3.2)
    return Build([Part("top", S.soft(plate, p.thickness, .8), p.base_color),
                  Part("lettering", ext(S.text(p.text, 40, p.font, max_w=w, max_h=h).translate(at), .8 + .1, p.thickness - .1), p.ink_color)],
                 ["Fix it to the grip with thin double-sided tape."])


@tool("spirit_bell", "Cheer bell", "names", "A hand bell with a team name and number.",
      [words("text", "Team or name", "GO TEAM", 24), words("number", "Number", "12", 3), num("height", "Bell height", 80, 40, 150), FONT, *colors("#c1121f")],
      "sports cowbell team school", ("Sports Spirit Bell Maker",))
def spirit_bell(p):
    h, w0, d0, w1, d1, t = p.height, p.height * .62, p.height * .42, p.height * .95, p.height * .66, 2.4

    def tub(g, z0):
        a = ext(rect(w0 - 2 * g, d0 - 2 * g, 6), .01, z0)
        b = ext(rect(w1 - 2 * g, d1 - 2 * g, 9), .01, h - .01)
        return M.batch_hull([a, b])
    bell = tub(0, 0) - tub(t, 3)
    for x in (-w0 * .3, w0 * .3):
        bell -= S.cyl(5.2, 10, z=-1).translate((x, 0, 0))
    bell -= S.cyl(2.5, 10, z=-1).translate((-3.5, 0, 0)) + S.cyl(2.5, 10, z=-1).translate((3.5, 0, 0))
    lean = math.degrees(math.atan2((d1 - d0) / 2, h))
    msg = "|".join(x for x in (p.text, p.number) if x.strip()) or "GO"
    ink = ext(S.text(msg, h * .26, p.font, max_w=w0 * .92, max_h=h * .62).rotate(180), 1.6)
    ink = S.stand_up(ink).rotate((lean, 0, 0)).translate((0, -(d0 + d1) / 4 + .6, h * .5))
    ink -= tub(t * .5, 1)
    grip = S.soft(rect(w0 * .6 + 14, 34, 12) - rect(w0 * .6 - 4, 18, 8).translate((0, -1)), 9, 2, True)
    feet = [S.box(4.9, 7, 5).translate((x, -17 - 3.4, 2)) for x in (-w0 * .3, w0 * .3)]
    grip = join(grip, feet)
    clap = join(S.ball(h * .2).translate((0, 0, h * .09)) ^ S.box(99, 99, 99), S.cyl(6, h * .2 + 4)) - S.bore(2.5, 30).translate((0, 0, h * .2 + 1))
    return Build([Part("bell", bell - ink, p.base_color, "bell"), Part("lettering", ink, p.ink_color, "bell"),
                  Part("handle", grip, p.ink_color, "handle"), Part("clapper", clap, p.ink_color, "clapper")],
                 ["Glue the handle's two pegs into the top of the bell.", "Tie the clapper through the two small holes with strong cord.",
                  "The bell prints with its mouth facing up."])


def link(length: float, width: float, bar: float) -> M:
    path = C.batch_hull([S.circle(width, 48).translate((s * (length - width) / 2, 0)) for s in (-1, 1)])
    return S.soft(path - grow(path, -bar), bar, bar * .28, True).translate((0, 0, -bar / 2))


@tool("chain", "Chain necklace", "names", "A chunky chain that prints already linked, with an optional name pendant.",
      [num("around", "Length around", 560, 120, 700), num("link_length", "Link length", 22, 12, 45), num("bar", "Link thickness", 4, 2.4, 9),
       words("text", "Pendant words", "", 24), FONT, *colors("#d4a017", "#1c1c1c")],
      "hype necklace costume jewellery bling bracelet links", ("Hype Chain Factory", "Mickey Wreath Maker"))
def chain(p):
    L, B = p.link_length, p.bar
    if L < B * 4.6:
        raise ValueError(f"those links are too short to move; use a link length of at least {B * 4.6:.0f} mm")
    W, pitch = max(L * .66, B * 3.4), L - 2 * B - B * .25
    n = max(6, 2 * round(p.around / pitch / 2))
    r = pitch / 2 / math.sin(math.pi / n)
    one = link(L, W, B)
    links = []
    for i in range(n):
        q = one.rotate((45 if i % 2 else -45, 0, 0)).translate((0, -r, 0)).rotate((0, 0, 360 * i / n))
        links.append(q)
    floor = min(q.bounding_box()[2] for q in links[:2]) + B * .22      # a small flat so each link grips the plate
    links = [q.trim_by_plane((0, 0, 1), floor) for q in links]
    if not (links[0] ^ links[1]).is_empty() or not (links[1] ^ links[2]).is_empty():
        raise ValueError("those links would fuse together; use longer or thinner links")
    parts = [Part("chain", join(links), p.base_color, "chain")]
    if p.text.strip():
        t = S.text(p.text, 18, p.font, max_w=110)
        plate = backing(t, 4)
        add, cut = loop_at(plate, 7, wall=3)
        parts += lettered(join(plate, add) - cut, t, 3.5, 1.2, p, "pendant")
        clip = link(L, W, B) - S.box(B * .55, W, B * 2, z=-B).translate((0, W / 2, 0))
        parts.append(Part("clip link", clip, p.base_color, "clip link"))
    return Build(parts, ["Print it as it lies, without supports, then flex each link gently to free it."]
                 + (["The clip link has a slit. Twist it open to hang the pendant."] if p.text.strip() else [])
                 + ["This is a costume piece. Keep it away from small children, because a closed chain does not break open."])


@tool("ornament", "Flat ornament", "names", "A hanging ornament in a holiday shape, with names and a year.",
      [words("text", "Names", "Mia|2026", 90, help="Use | to start a new line."), pick("shape", "Shape", "tree", FESTIVE + ["wreath"]),
       num("size", "Size", 85, 35, 200), pick("pattern", "Pattern", "dots", ["none", "stripes", "dots", "zigzag"]),
       num("thickness", "Thickness", 2.8, 1.6, 8, step=.2), FONT, *colors("#1f7a4d", "#fff8e7")],
      "christmas holiday family names year gift tag sweater stocking gingerbread wreath bow", ("Christmas Ornament Maker", "Christmas Knits",
      "Gingerbread Name Ornament Factory", "Family Tree Ornament Maker", "Mickey Wreath Maker"))
def ornament(p):
    s = p.size
    if p.shape == "wreath":
        leaf = S.shape("leaf", s, s * .26)
        plate = join(S.circle(s * .84) - S.circle(s * .60), *[c for i in range(18) for c in
                     (leaf.rotate(35).translate((0, s * .38)).rotate(i * 20), leaf.rotate(-35).translate((0, s * .34)).rotate(i * 20 + 10))])
        bow = join(S.shape("heart", s * .2).rotate(90).translate((-s * .1, 0)), S.shape("heart", s * .2).rotate(-90).translate((s * .1, 0)), S.circle(s * .07))
        bow = bow.translate((0, -s * .36))
        ink = [bow]
        if p.text.strip():
            t = S.text(p.text, s * .16, p.font, max_w=s * .72, max_h=s * .42)
            back = join(backing(t, 2.4), rect(s * .72, 5, 1).translate((0, 0)))
            plate = join(plate, back)
            ink.append(t)
        ink = join(ink)
        room = None
    else:
        plate = S.shape(p.shape, s)
        room = plate_room(plate, aspect=1.3)
        ink = S.text(p.text, s * .3, p.font, max_w=room[0], max_h=room[1]).translate(room[2]) if p.text.strip() else C()
        rim = plate - grow(plate, -1.4)
        x0, y0, x1, y1 = plate.bounds()
        deco = []
        if p.pattern == "stripes":
            deco = [rect(x1 - x0, 1.4).translate(((x0 + x1) / 2, y)) for y in np.arange(y0 + 5, y1, s * .09)]
        elif p.pattern == "zigzag":
            for y in np.arange(y0 + 6, y1, s * .12):
                xs = np.arange(x0 - 4, x1 + 4, 4)
                top = np.column_stack([xs, y + 1.6 * (np.arange(len(xs)) % 2)])
                deco.append(S.poly(np.vstack([top, (top - (0, 1.3))[::-1]])))
        elif p.pattern == "dots":
            deco = [S.circle(s * .035, 24).translate((x + (j % 2) * s * .06, y)) for j, y in enumerate(np.arange(y0 + 4, y1, s * .1))
                    for x in np.arange(x0, x1, s * .12)]
        if deco:
            deco = join(deco) ^ grow(plate, -2.4)
            if p.text.strip():
                deco -= grow(S.fill(grow(ink, 2)), 1)
            ink = join(ink, deco)
        ink = join(ink, rim)
    add, cut = loop_at(plate, max(3.5, s * .045))
    body = join(plate, add) - cut
    return Build(lettered(body, ink - grow(cut, .6), p.thickness, .8, p))


@tool("bauble", "3D bauble", "names", "A hollow-looking round ornament with twists, facets or ribs.",
      [pick("style", "Style", "twist", [("twist", "Twisted ribs"), ("facets", "Diamond facets"), ("ribs", "Straight ribs"), ("wave", "Soft waves")]),
       num("size", "Width", 60, 25, 150), num("stretch", "Tall or round", 1.15, .7, 2.2, unit="x", step=.05), whole("ribs", "Number of ribs", 12, 5, 40),
       num("depth", "Rib depth", 3, .5, 12), color("base_color", "Colour", "#b5179e")],
      "geometric christmas ornament vase mode sphere", ("Geometric Ornament Maker",))
def bauble(p):
    R, H = p.size / 2, p.size * p.stretch
    zs = np.linspace(0, H, 110)
    a = np.arange(240) * 2 * math.pi / 240
    u = zs / H
    lo, hi = .16, .93
    base = np.sin(np.pi * (lo + (hi - lo) * u)) ** .8 * R
    env = np.sin(np.pi * u) ** .5
    A, U = np.meshgrid(a, u)
    if p.style == "twist":
        k = np.abs(np.sin(p.ribs / 2 * (A + 2.2 * U)))
    elif p.style == "ribs":
        k = np.abs(np.sin(p.ribs / 2 * A))
    elif p.style == "wave":
        k = .5 + .5 * np.sin(p.ribs * A) * np.sin(U * 9 * math.pi)
    else:
        k = 1 - .5 * (np.abs(((p.ribs * A / (2 * math.pi) + 5 * U) % 1) * 2 - 1) + np.abs(((p.ribs * A / (2 * math.pi) - 5 * U) % 1) * 2 - 1))
    body = S.turned(base[:, None] - p.depth * env[:, None] * (1 - k) * .999, zs)
    top = base[-1]
    cap = join(S.cyl(top * 2 + 2, 5, z=H - 1), (S.stand_up(S.ring(12, 7, 3)).translate((0, 1.5, H + 8)) ^ S.box(20, 20, 40, z=H)))
    return Build([Part("bauble", join(body, cap), p.base_color)], ["Print it with 0% infill and 2 walls for a light ornament, or use a brim if it wobbles."])


@tool("snowflake", "Snowflake", "names", "A new snowflake every time. Change the number to get another one.",
      [whole("seed", "Snowflake number", 7, 0, 99999), num("size", "Size", 90, 25, 230), num("line", "Arm width", 2.6, 1.2, 8, step=.2),
       whole("branches", "Branches on each arm", 4, 1, 8), num("thickness", "Thickness", 2.4, 1, 10, step=.2), yes("loop", "Add a hanging loop", True),
       color("base_color", "Colour", "#cfe8ff")], "winter christmas ornament decoration", ("Snowflake Maker",))
def snowflake(p):
    rng = np.random.default_rng(p.seed)
    R = p.size / 2 - p.line / 2
    bar = lambda a, b, w: C.batch_hull([S.circle(w, 16).translate(a), S.circle(w, 16).translate(b)])
    arm = [bar((0, 0), (0, R), p.line)]
    ang = rng.choice([45, 60, 60, 75])
    for d in np.sort(rng.uniform(.22, .9, p.branches)):
        n = R * (rng.uniform(.18, .5) * (1.15 - d))
        dx, dy = n * math.sin(math.radians(ang)), n * math.cos(math.radians(ang))
        for s in (-1, 1):
            arm.append(bar((0, d * R), (s * dx, d * R + dy), p.line * .85))
            if rng.random() < .45 and n > p.line * 4:
                arm.append(bar((s * dx * .55, d * R + dy * .55), (s * dx * .55, d * R + dy * .55 + n * .4), p.line * .7))
    if rng.random() < .6:
        arm.append(S.circle(p.line * 2.2, 6 if rng.random() < .5 else 40).translate((0, R - p.line * .6)))
    flake = join(*[join(arm).rotate(60 * i) for i in range(6)], S.shape("hexagon", R * rng.uniform(.15, .45)))
    if rng.random() < .6:
        hx = R * rng.uniform(.3, .6)
        flake = join(flake, S.shape("hexagon", hx * 2) - grow(S.shape("hexagon", hx * 2), -p.line * .8))
    flake = flake ^ S.circle(p.size)
    if p.loop:
        add, cut = loop_at(flake, 4)
        flake = join(flake, add) - cut
    return Build([Part("snowflake", ext(flake, p.thickness), p.base_color)])


@tool("song_plaque", "Song plaque", "names", "A music-player plaque with a song, an artist, a photo and a code to scan.",
      [words("title", "Song", "Our Song", 40, required=True), words("artist", "Artist or message", "Us", 40), words("link", "Song link", "", 300),
       upload("photo", "image", "Photo", False), num("width", "Width", 100, 60, 220), num("progress", "Progress", 60, 0, 100, unit="%", step=1),
       *colors("#1d1d1f", "#f5f5f7")], "music spotify player couple anniversary lyrics", ("Song Plaque Maker",))
def song_plaque(p):
    w = p.width
    ink, y, pic = [], 0.0, []
    m = w * .08
    inner = w - 2 * m
    if p.photo:
        z, asp = P.gray(p.photo, 180)
        ph = min(inner * asp, inner * 1.2)
        z = P.crop(z, ph / inner)
        from skimage.filters import threshold_otsu
        spot = P.drop_specks(P.trace(z > threshold_otsu(z), inner / z.shape[1], .8), .8) ^ rect(inner, ph)
        pic = [spot.translate((0, y - m - ph / 2)), (rect(inner + 2, ph + 2, 1) - rect(inner, ph)).translate((0, y - m - ph / 2))]
        y -= m + ph
    t = S.text(p.title, w * .07, "bold", max_w=inner)
    y -= m * .8 + S.size(t)[1] / 2
    ink.append(t.translate((0, y)))
    y -= S.size(t)[1] / 2
    if p.artist.strip():
        a = S.text(p.artist, w * .042, "plain", max_w=inner)
        y -= m * .5 + S.size(a)[1] / 2
        ink.append(a.translate((0, y)))
        y -= S.size(a)[1] / 2
    y -= m * .9
    ink += [rect(inner, 1.2, .5).translate((0, y)), S.circle(w * .035).translate((-inner / 2 + inner * p.progress / 100, y))]
    y -= m * 1.3
    tri = lambda s: S.poly([(-.5, -.6), (.6, 0), (-.5, .6)]).scale((s, abs(s)))
    k = w * .05
    for sx in (-1, 1):
        ink += [tri(sx * k).translate((sx * w * .2, y)), tri(sx * k).translate((sx * (w * .2 + k * .8), y)), rect(1.2, k * 1.2).translate((sx * (w * .2 + k * 1.6), y))]
    ink += [rect(k * .4, k * 1.5).translate((s * k * .45, y)) for s in (-1, 1)]
    y -= m
    notes, warn = [], []
    parts = []
    if p.link:
        side = min(inner * .55, 60)
        code, q = qr_code(p.link, side)
        y -= side / 2 + m * .4
        parts.append(Part("code patch", ext(rect(side + 8 * q, side + 8 * q, 1).translate((0, y)), .4, 3), "#ffffff"))
        parts.append(Part("code", ext(code.translate((0, y)), .8, 3.4), "#111111"))
        y -= side / 2 + m
        notes.append("Test the code with your phone before you print.")
        if q < .8:
            warn.append("The code's squares are very small. Use a shorter link or a wider plaque.")
    y -= m * .4 + 7
    h = -y
    parts = [Part("base", ext(rect(w, h, 5).translate((0, y / 2)), 3), p.base_color), Part("player", ext(join(ink, pic), 1, 3), p.ink_color)] \
        + parts
    parts.append(Part("stand", slotted_stand(w * .7, 3), p.base_color, "stand"))
    return Build(parts, notes, warn)


@tool("sound_wave", "Sound wave", "names", "A voice message or song clip turned into a plaque or keychain.",
      [upload("sound", "audio", "Sound (WAV)"), words("caption", "Caption", "I love you", 50), num("width", "Width", 140, 40, 250),
       pick("style", "Style", "plaque", [("plaque", "Plaque with stand"), ("keychain", "Keychain")]), whole("bars", "Number of bars", 60, 15, 140), *colors("#22223b", "#ffb703")],
      "audio voice recording heartbeat music", ("Sound Wave Maker",))
def sound_wave(p):
    a = read_wav(p.sound)
    bins = np.array_split(np.abs(a), p.bars)
    v = np.array([np.sqrt((b.astype(float) ** 2).mean()) for b in bins])
    if v.max() <= 0:
        raise ValueError("that sound is silent")
    v = (v / v.max()) ** .7
    w = p.width
    step = (w - 12) / p.bars
    if step < 1.2:
        raise ValueError(f"those bars are too thin to print; use at most {int((w - 12) / 1.2)} bars")
    hmax = w * .3 if p.style == "plaque" else w * .26
    wave_ = join([rect(step * .6, max(step * .6, hmax * q), step * .28).translate((-w / 2 + 6 + step * (i + .5), 0)) for i, q in enumerate(v)])
    ink, lo = [wave_], -hmax / 2 - 5
    if p.caption.strip():
        t = S.text(p.caption, w * .05, "script", max_w=w - 14)
        ink.append(t.translate((0, lo - S.size(t)[1] / 2)))
        lo -= S.size(t)[1] + 4
    if p.style == "plaque":
        lo -= 7
    top = hmax / 2 + 6
    plate = rect(w, top - lo, 4).translate((0, (top + lo) / 2))
    if p.style == "keychain":
        add, cut = loop_at(plate, 5, "left")
        plate = join(plate, add) - cut
    parts = lettered(plate, join(ink), 3, 1, p)
    if p.style == "plaque":
        parts.append(Part("stand", slotted_stand(w * .6, 3), p.base_color, "stand"))
    return Build(parts)


def read_wav(path: str) -> np.ndarray:
    try:
        with wave.open(path) as f:
            n, ch, sw = f.getnframes(), f.getnchannels(), f.getsampwidth()
            raw = f.readframes(min(n, f.getframerate() * 600))
    except (wave.Error, EOFError) as e:
        raise ValueError(f"that WAV file could not be read ({e}); save it again as a normal 16-bit WAV") from None
    if sw == 1:
        a = np.frombuffer(raw, np.uint8).astype(float) - 128
    elif sw == 2:
        a = np.frombuffer(raw, "<i2").astype(float)
    elif sw == 3:
        b = np.frombuffer(raw, np.uint8).reshape(-1, 3)
        a = ((b[:, 0].astype(np.int32) << 8 | b[:, 1].astype(np.int32) << 16 | b[:, 2].astype(np.int32) << 24) >> 8).astype(float)
    else:
        a = np.frombuffer(raw, "<i4").astype(float)
    a = a[:len(a) // ch * ch].reshape(-1, ch).mean(1)
    if len(a) < 200:
        raise ValueError("that sound is too short")
    return a


@tool("star_map", "Star map", "names", "The real night sky over a place at a date and time.",
      [words("date", "Date", "2026-06-21", 10, required=True, help="Year-month-day"), words("time", "Local time", "22:00", 5),
       num("latitude", "Latitude", 34.05, -90, 90, unit="°", step=.01), num("longitude", "Longitude", -118.24, -180, 180, unit="°", step=.01),
       num("utc_offset", "Hours from UTC", -8, -12, 14, unit="h", step=.25), words("caption", "Caption", "The night we met", 50),
       num("size", "Sky width", 120, 60, 230), yes("lines", "Show constellations", True), *colors("#14213d", "#ffffff")],
      "constellation night sky anniversary wedding birth", ("Star Map Maker",))
def star_map(p):
    try:
        when = dt.datetime.strptime(f"{p.date} {p.time or '22:00'}", "%Y-%m-%d %H:%M") - dt.timedelta(hours=p.utc_offset)
    except (ValueError, OverflowError):
        raise ValueError("write the date like 2026-06-21 and the time like 22:00") from None
    alt_az = sky_position(when, p.latitude, p.longitude)
    with open(os.path.join(os.path.dirname(__file__), "data", "sky.json"), encoding="utf-8") as f:
        sky = json.load(f)
    R = p.size / 2 - 3

    def project(ra_dec):
        alt, az = alt_az(np.asarray(ra_dec, float))
        r = R * np.tan((math.pi / 2 - alt) / 2)              # zenith in the middle, horizon at the edge
        return np.column_stack([-r * np.sin(az), r * np.cos(az)]), alt   # east is left: you look up
    s = np.array(sky["stars"])
    xy, alt = project(s[:, :2])
    up = (alt > .02) & (s[:, 2] <= (4.6 if p.size > 100 else 3.9))
    k = p.size / 120
    ink = [S.circle(max(.8, (3.4 - .55 * m) * k), 12).translate(q) for q, m in zip(xy[up], s[up, 2])]
    if p.lines:
        for seg in sky["lines"]:
            q, al = project(seg)
            for a, b, x, y in zip(q[:-1], q[1:], al[:-1], al[1:]):
                if x > 0 and y > 0:
                    ink.append(C.batch_hull([S.circle(.6, 8).translate(a), S.circle(.6, 8).translate(b)]))
    ink = [join(ink) ^ S.circle(2 * R), S.circle(p.size - 2) - S.circle(p.size - 4.4)]
    lo = -p.size / 2 - 2
    cap = "|".join(x for x in (p.caption, p.date) if x.strip())
    t = S.text(cap, p.size * .06, "script", max_w=p.size * .9)
    ink.append(t.translate((0, lo - S.size(t)[1] / 2)))
    lo -= S.size(t)[1] + 11
    top = p.size / 2 + 4
    plate = rect(p.size + 8, top - lo, 5).translate((0, (top + lo) / 2))
    return Build(lettered(plate, join(ink), 3, .8, p) + [Part("stand", slotted_stand(p.size * .7, 3), p.base_color, "stand")],
                 ["North is at the top and east is on the left, as if you were looking up.", "Planets and the Moon are not shown."])


def sky_position(utc: dt.datetime, lat: float, lon: float):
    """Function turning (ra, dec) degrees into (altitude, azimuth from north) radians."""
    days = (utc - dt.datetime(2000, 1, 1, 12)).total_seconds() / 86400
    lst = math.radians((280.46061837 + 360.98564736629 * days + lon) % 360)
    la = math.radians(lat)

    def f(rd):
        ra, dec = np.radians(rd[:, 0]), np.radians(rd[:, 1])
        ha = lst - ra
        alt = np.arcsin(np.sin(dec) * math.sin(la) + np.cos(dec) * math.cos(la) * np.cos(ha))
        az = np.arctan2(-np.cos(dec) * np.sin(ha), np.sin(dec) * math.cos(la) - np.cos(dec) * np.cos(ha) * math.sin(la))
        return alt, az
    return f
