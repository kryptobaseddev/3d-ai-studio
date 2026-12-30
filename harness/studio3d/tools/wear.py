"""Costumes and things to wear. Original generic designs, not copies of film props."""
from __future__ import annotations

import math

import numpy as np

from . import shapes as S
from .core import Build, Part, color, num, pick, tool, whole, words, yes
from .names import FONT, backing, colors
from .shapes import C, M, ext, grow, join, rect


@tool("party_glasses", "Party glasses", "wear", "Fun glasses with shaped frames, words on top and optional ears.",
      [pick("shape", "Frames", "heart", ["circle", "heart", "star", "rounded", "hexagon", "flower", "cat", "cloud"]), words("text", "Words on top", "2026", 20), pick("ears", "Ears", "none", [("none", "None"), ("cat", "Cat"), ("bear", "Bear"), ("bunny", "Bunny")]),
       num("face", "Face width", 140, 100, 180), num("arm", "Arm length", 125, 80, 160), num("thickness", "Thickness", 3.4, 2.4, 6, step=.2), FONT, *colors("#ff006e", "#ffffff")],
      "shades sunglasses birthday new year costume", ("Party Shades Maker",))
def party_glasses(p):
    W = p.face
    lens = W * .36
    frame = []
    holes = []
    for s in (-1, 1):
        c = S.fit(S.SHAPES[p.shape](), lens, lens * .95).translate((s * W * .235, 0))
        frame.append(grow(c, 3.4))
        holes.append(c)
    bridge = rect(W * .2, 7, 2).translate((0, lens * .12))
    tabs = [rect(W * .5 - W * .235 - lens * .3, 9, 1).translate((s * (W * .5 + W * .235 + lens * .3) / 2, lens * .12)) for s in (-1, 1)]
    out = join(*frame, bridge, *tabs)
    ink = C()
    top = lens / 2 + 2
    if p.text.strip():
        t = S.text(p.text, W * .16, p.font, max_w=W * .85)
        t = t.translate((0, top + S.size(t)[1] / 2 + 1))
        out = join(out, backing(t, 2.4), rect(W * .6, 6, 2).translate((0, top)))
        ink = t
    if p.ears != "none":
        ear = {"cat": S.poly([(-13, 0), (13, 0), (3, 30)]), "bear": S.circle(30).translate((0, 10)), "bunny": S.circle(1).scale((17, 58)).translate((0, 26))}[p.ears]
        ear = grow(grow(ear, -1), 1)
        for s in (-1, 1):
            q = (ear if s > 0 else ear.mirror((1, 0))).rotate(-12 * s).translate((s * W * .34, top))
            out = join(out, q, rect(10, 12).translate((s * W * .32, top - 2)))
            ink = join(ink, (grow(q, -4.5) - grow(ink, 1.5)))
    out = out - join(*holes)
    t = p.thickness
    front = ext(out, t)
    parts = []
    # arms push onto square studs behind the tabs
    for s in (-1, 1):
        front = join(front, S.box(4, 6, 9).translate((s * (W * .5 - 3), lens * .12, 0)))
    parts += [Part("front", front, p.base_color, "front"), Part("lettering", ext(ink, .8, t) - join(*[S.box(5, 7, 30).translate((s * (W * .5 - 3), lens * .12, 0)) for s in (-1, 1)]), p.ink_color, "front")]
    prof = S.C.batch_hull([rect(16, 11, 2).translate((8, 0)), S.circle(6).translate((p.arm * .74, 1))])
    hook = S.C.batch_hull([S.circle(6).translate((p.arm * .74, 1)), S.circle(5).translate((p.arm, -p.arm * .16))])
    arm = ext(join(prof, hook), 4.4)
    arm -= S.box(4.25, 6.25, 99, z=-1).translate((5, 0, 0))
    parts += [Part("left arm", arm, p.base_color, "left arm"), Part("right arm", arm.mirror((0, 1, 0)), p.base_color, "right arm")]
    return Build(parts, ["Push the arms onto the two square studs. A drop of glue makes them permanent."], ["These are for fun. They do not protect eyes from the sun."])


@tool("space_sword", "Space sword", "wear", "A sword with a blade that slides out of the handle.",
      [num("segment", "Length of each blade section", 110, 50, 200), whole("sections", "Blade sections", 5, 3, 8), num("wall", "Blade wall", 1, .8, 2.4, step=.1), num("gap", "Sliding gap", .45, .3, .8, step=.05, advanced=True), pick("grip", "Handle", "ribs", ["ribs", "rings", "smooth"]), color("base_color", "Handle colour", "#adb5bd"), color("ink_color", "Blade colour", "#00f5d4")],
      "lightsaber laser collapsible toy costume cosplay hilt", ("Lightsaber Maker",))
def space_sword(p):
    L, w, c, over = p.segment, p.wall, p.gap, 14
    slope = c / (L - over)                            # each section wedges in the one below when it is nearly all the way out
    n = p.sections
    tip = 3.2
    rb = [tip + slope * L + (n - 1 - i) * (w + c) for i in range(n)]
    parts = []
    for i, r in enumerate(rb):
        last = i == n - 1
        o = S.cyl(2 * r, L, 2 * (r - slope * L), seg=80)
        inn = S.cyl(2 * (r - w), L + .02, 2 * (r - w - slope * L), seg=80).translate((0, 0, -.01))
        s = o - inn if not last else o - inn.trim_by_plane((0, 0, -1), -(L - 2))
        parts.append(Part(f"blade {i + 1}", s, p.ink_color, "blade"))
    R = rb[0] + c + .1                               # the handle holds the widest section the same way
    H = L + 12
    out = R + 3.2
    hilt = S.cyl(2 * out, H)
    if p.grip == "ribs":
        hilt = join(hilt, *S.polar(S.box(3, 3.4, H * .6, 1, H * .12).translate((0, -out, 0)), 12))
    elif p.grip == "rings":
        for z in np.linspace(H * .15, H * .7, 7):
            hilt = join(hilt, S.cyl(2 * out, 1.6, 2 * out + 3.2, z=z - 1.6), S.cyl(2 * out + 3.2, 1.6, z=z), S.cyl(2 * out + 3.2, 1.6, 2 * out, z=z + 1.6))
    hilt = join(hilt, S.cyl(2 * out, 3, 2 * out + 5, z=H - 13), S.cyl(2 * out + 5, 10, z=H - 10))
    hilt -= S.cyl(2 * R, L + .02, 2 * (R - slope * L), z=12, seg=80)
    hilt -= S.thread(2 * out - 4.4 + .5, 2.5, 12.02, 1.2, lead_in=False).translate((0, 0, -.01))
    cap = join(S.soft(S.circle(2 * out + 4), 8, 2), S.thread(2 * out - 4.4, 2.5, 10, 1.2).translate((0, 0, 7.99)))
    parts += [Part("handle", hilt, p.base_color, "handle"), Part("end cap", cap, p.base_color, "end cap")]
    total = n * (L - over) + H
    return Build(parts, ["The blade prints nested, all sections at once. Use a brim, because the rings are thin.", "Drop the blade into the handle from the bottom, widest end down, then screw on the cap.", f"Fully open it is about {total:.0f} mm long. Flick it to open."], ["This is a costume toy. It will break if you fight with it."])


@tool("space_helmet", "Space helmet", "wear", "An original sci-fi helmet sized to your head, split to fit the printer.",
      [num("head", "Head, measured around", 580, 450, 660), num("room", "Extra room for padding", 14, 4, 40), num("wall", "Wall", 3, 2, 6, step=.2), num("visor", "Visor height", 62, 30, 100), yes("crest", "Crest on top", True), yes("ears", "Round side pods", True), pick("split", "Pieces", "2", [("1", "One piece"), ("2", "Front and back"), ("4", "Quarters")]), color("base_color", "Helmet colour", "#e0e1dd"), color("ink_color", "Pod and crest colour", "#ee6c4d")],
      "cosplay costume armor mask mandalorian astronaut", ("Mandalorian Forge",))
def space_helmet(p):
    # heads are longer than wide by about 1.27 to 1
    k = p.head / (math.pi * 1.0) / 1.135
    ix, iy = k / 2 + p.room, k * 1.27 / 2 + p.room
    iz = iy * 1.12

    def dome(g):
        s = S.ball(2, 128).scale((ix + g, iy + g, iz + g))
        low = ext(S.circle(2, 128), 1).scale((ix + g, iy + g, iz * .78)).translate((0, 0, -iz * .78))
        return join(s.trim_by_plane((0, 0, 1), 0), low)
    t = p.wall
    shell = dome(t) - dome(0)
    shell = shell.trim_by_plane((0, 0, 1), -iz * .775)
    v = rect(ix * 1.62, p.visor, p.visor * .38)
    vis = S.stand_up(ext(v, 3 * iy)).translate((0, 0, iz * .02))
    vis = vis.trim_by_plane((0, -1, 0), iy * .18)
    vents = join(*[S.stand_up(ext(rect(5, 26, 2.4), 3 * iy)).trim_by_plane((0, -1, 0), 0).translate((x, 0, -iz * .52)) for x in (-18, -9, 0, 9, 18)])
    brow = S.stand_up(ext(grow(v, 6) - v, 3 * iy)).translate((0, 0, iz * .02)).trim_by_plane((0, -1, 0), iy * .18) ^ (dome(t + 3) - dome(t - .5))
    body = join(shell, brow) - vis - vents
    extra = []
    if p.crest:
        cr = ext(S.circle(2, 128).scale((iy + t + 12, iz + t + 12)) - S.circle(2, 128).scale((iy + t - 1, iz + t - 1)), 12).rotate((90, 0, 90)).translate((-6, 0, 0))
        cr = cr.trim_by_plane((0, 0, 1), iz * .35) - dome(t - .3)
        extra.append(("crest", cr))
    if p.ears:
        for s in (-1, 1):
            pod = S.soft(S.circle(58), 14, 4).rotate((0, 90 * s, 0)).translate((s * (ix + t - 5), 0, -iz * .05)) - dome(t - .3)
            extra.append((f"{'left' if s < 0 else 'right'} pod", pod))
    body = body - join(*[e for _, e in extra]) if extra else body
    parts = []
    cuts = {"1": [("helmet", None)], "2": [("front", (0, -1)), ("back", (0, 1))], "4": [("front left", (-1, -1)), ("front right", (1, -1)), ("back left", (-1, 1)), ("back right", (1, 1))]}[p.split]
    for nm, side in cuts:
        q, xs = body, [(n2, e) for n2, e in extra]
        for ax in (0, 1):
            if side and side[ax]:
                nv = [0, 0, 0]
                nv[ax] = side[ax]
                q = q.trim_by_plane(nv, 0)
                xs = [(n2, e.trim_by_plane(nv, 0)) for n2, e in xs]
        parts.append(Part(nm, q, p.base_color, nm))
        parts += [Part(f"{n2} {nm}", e, p.ink_color, nm) for n2, e in xs if not e.is_empty()]
    return Build(parts, ["Print it upright with tree supports inside. The dome needs them.", "Glue the seams, then line it with foam pads.", "Tape dark film behind the visor opening."], ["You cannot see well to the sides in a helmet. Do not wear it on stairs or near traffic."])


@tool("armor_cuff", "Armour cuff", "wear", "Forearm or shin armour fitted to your measurements.",
      [num("top", "Around the wide end", 290, 120, 600), num("bottom", "Around the narrow end", 190, 100, 500), num("length", "Length", 200, 60, 320), num("room", "Room for clothes", 6, 0, 30), num("wall", "Wall", 3, 1.6, 6, step=.2), pick("style", "Detail", "ridge", [("ridge", "Centre ridge"), ("plates", "Stacked plates"), ("plain", "Plain")]), yes("both", "Front and back halves", True), color("base_color", "Colour", "#6c757d")],
      "cosplay bracer greave gauntlet arm leg fit costume", ("MyFit",))
def armor_cuff(p):
    if p.bottom > p.top:
        raise ValueError("the wide end must be bigger than the narrow end")
    r1, r0, L, t = p.top / 2 / math.pi + p.room, p.bottom / 2 / math.pi + p.room, p.length, p.wall
    seg = 192
    zs = np.linspace(0, L, 100)
    a = np.arange(seg) * 2 * math.pi / seg
    A, Z = np.meshgrid(a, zs)
    inner = r0 + (r1 - r0) * Z / L
    d = np.zeros_like(A)
    front = np.abs((A - 1.5 * math.pi + math.pi) % (2 * math.pi) - math.pi)
    if p.style == "ridge":
        d = 7 * np.clip(1 - front / .35, 0, 1) * np.clip(np.minimum(Z, L - Z) / 25, 0, 1)
    elif p.style == "plates":
        d = 4.5 * ((Z / L * 5) % 1) * np.clip((1.35 - front) / .1, 0, 1)
    body = S.turned(inner + t + d, zs) - S.cyl(2 * r0, L + .02, 2 * r1, z=-.01, seg=seg)
    parts = []
    for s, nm in ((-1, "front"), (1, "back")):
        if nm == "back" and not p.both:
            continue
        h = body.trim_by_plane((0, s, 0), 1.5)
        for z in (L * .2, L * .8):
            r = r0 + (r1 - r0) * z / L
            for x in (-1, 1):
                h -= S.box(60, 4, 27).translate((x * r, s * 9, z - 13.5))
        parts.append(Part(nm, h, p.base_color, nm))
    return Build(parts, ["The slots fit 25 mm straps. Print it standing up.", "Warm water makes PLA bend a little if you need to adjust the fit."])
