"""Turn pictures into outlines, color areas and heights."""
from __future__ import annotations

import re

import numpy as np

from . import shapes as S
from .shapes import C, join


def open_image(path: str, most: int = 700):
    from PIL import Image, ImageOps, UnidentifiedImageError
    try:
        im = Image.open(path)
        if im.width * im.height > 80_000_000:
            raise ValueError("that picture is too large; save a smaller copy first")
        im = ImageOps.exif_transpose(im)
        if im.mode.startswith("I;16"):
            im = Image.fromarray((np.asarray(im) >> 8).astype(np.uint8))         # Pillow itself would turn nearly all of it white
        im = im.convert("RGBA")
    except (UnidentifiedImageError, OSError, Image.DecompressionBombError) as e:
        raise ValueError(f"that picture could not be opened ({type(e).__name__})") from None
    im.thumbnail((most, most), Image.LANCZOS)
    if min(im.size) < 8:
        raise ValueError("that picture is too small")
    return im


def gray(path: str, most: int = 400) -> tuple[np.ndarray, float]:
    """Brightness 0..1 with contrast stretched, and height / width."""
    im = open_image(path, most)
    a = np.asarray(im, float)
    lum = a[..., :3] @ [.299, .587, .114] * a[..., 3] / 255 + 255 - a[..., 3]
    lo, hi = np.percentile(lum, (1, 99))
    return np.clip((lum - lo) / max(hi - lo, 1), 0, 1), im.height / im.width


def crop(z: np.ndarray, aspect: float) -> np.ndarray:
    """Middle of the picture at the wanted height / width."""
    h, w = z.shape[:2]
    if h / w > aspect:
        n = max(2, int(w * aspect))
        return z[(h - n) // 2:(h - n) // 2 + n]
    n = max(2, int(h / aspect))
    return z[:, (w - n) // 2:(w - n) // 2 + n]


def subject(im) -> np.ndarray:
    """Mask of the thing in the picture: its transparency, or whatever differs from the edges."""
    from scipy import ndimage
    from skimage import color, filters
    a = np.asarray(im)
    if (a[..., 3] < 128).mean() > .02:
        mask = a[..., 3] >= 128
    else:
        lab = color.rgb2lab(a[..., :3])
        edge = np.vstack([lab[:3].reshape(-1, 3), lab[-3:].reshape(-1, 3), lab[:, :3].reshape(-1, 3), lab[:, -3:].reshape(-1, 3)])
        d = np.linalg.norm(lab - np.median(edge, 0), axis=2)
        d = ndimage.gaussian_filter(d, 1)
        mask = d > max(8, min(filters.threshold_otsu(d), 28))
        seen = ndimage.label(~mask)[0]                       # only background that touches the border is background
        border = np.unique(np.concatenate([seen[0], seen[-1], seen[:, 0], seen[:, -1]]))
        mask = ~np.isin(seen, border[border > 0])
    lab, n = ndimage.label(mask)
    if not n:
        raise ValueError("nothing stands out in that picture; use one with a plain background")
    sizes = ndimage.sum(mask, lab, range(1, n + 1))
    return np.isin(lab, 1 + np.flatnonzero(sizes > max(sizes.max() * .02, 12)))


def trace(mask: np.ndarray, k: float, smooth: float = 1.0, detail: float = .08) -> C:
    """Mask -> outline in mm (k mm per pixel), centered on the picture, y up."""
    from scipy import ndimage
    from skimage.measure import find_contours
    f = np.pad(ndimage.gaussian_filter(mask.astype(float), smooth) if smooth else mask.astype(float), 2)
    h, w = mask.shape
    loops = [np.column_stack([(q[:, 1] - 2 - (w - 1) / 2) * k, ((h - 1) / 2 - q[:, 0] + 2) * k]) for q in find_contours(f, .5) if len(q) > 5]
    return C.even_odd([q[:-1] for q in loops]).simplify(detail) if loops else C()


def drop_specks(c: C, area: float) -> C:
    bits = [p for p in c.decompose() if p.area() >= area]
    return join(bits) if bits else C()


def color_areas(im, mask: np.ndarray, n: int, k: float, speck: float = 1.2) -> list[tuple[str, C]]:
    """Up to n flat colors as outlines that tile exactly, biggest first."""
    from PIL import Image
    from scipy import ndimage
    rgb = Image.fromarray(np.asarray(im)[..., :3])
    px = np.asarray(rgb)[mask]
    pal_im = Image.fromarray(px.reshape(1, -1, 3)).quantize(n, method=Image.Quantize.MAXCOVERAGE, kmeans=3)
    lab = np.full(mask.shape, -1)
    lab[mask] = np.asarray(pal_im).ravel()
    pal = np.array(pal_im.getpalette()[:3 * n]).reshape(-1, 3)
    used = [i for i in range(len(pal)) if (lab == i).any()]
    # majority vote cleans up speckle and soft edges
    votes = np.array([ndimage.uniform_filter((lab == i).astype(float), 5) for i in used])
    lab = np.where(mask, votes.argmax(0), -1)
    order = np.argsort([-(lab == i).sum() for i in range(len(used))])
    left, out = trace(mask, k), []
    for r, i in enumerate(order):
        rest = np.isin(lab, order[r + 1:])
        upper = trace(rest, k) ^ left if rest.any() else C()
        area = drop_specks(left - upper, speck) if not left.is_empty() else C()
        if not area.is_empty():
            out.append(("#%02x%02x%02x" % tuple(int(v) for v in pal[used[i]]), area))
        left = upper
    return out


# ---------------------------------------------------------------- SVG

_NUM = re.compile(r"[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?")
_ARGS = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "S": 4, "Q": 4, "T": 2, "A": 7, "Z": 0}


def svg_outline(path: str) -> list[tuple[str, C]]:
    """Filled shapes of an SVG in document units, y up, grouped by color. Strokes become thin lines."""
    from lxml import etree
    try:
        root = etree.parse(path, etree.XMLParser(resolve_entities=False, no_network=True, huge_tree=False)).getroot()
    except etree.XMLSyntaxError as e:
        raise ValueError(f"that SVG could not be read ({e.msg})") from None
    layers: list[tuple[str, C]] = []

    def style_of(el, inherited):
        s = dict(inherited)
        for k in ("fill", "stroke", "stroke-width", "fill-rule", "display"):
            if el.get(k):
                s[k] = el.get(k).strip()
        for bit in (el.get("style") or "").split(";"):
            if ":" in bit:
                a, b = bit.split(":", 1)
                s[a.strip()] = b.strip()
        return s

    def walk(el, mat, st):
        if not isinstance(el.tag, str):
            return
        tag = etree.QName(el).localname
        if tag in ("defs", "clipPath", "mask", "symbol", "metadata", "title", "text", "style", "image"):
            return
        mat = mat @ _matrix(el.get("transform"))
        st = style_of(el, st)
        if st.pop("display", "") == "none":
            return
        for closed, pts in _loops(tag, el):
            q = np.column_stack([pts, np.ones(len(pts))]) @ mat.T
            el_loops.append((closed, q[:, :2] * (1, -1)))
        if el_loops:
            k = abs(np.linalg.det(mat[:2, :2])) ** .5
            fill, stroke = st.get("fill", "#000000"), st.get("stroke", "none")
            if fill != "none":
                rings = [q for _, q in el_loops if len(q) > 2]
                if rings:
                    c = (C.even_odd if st.get("fill-rule") == "evenodd" else _nonzero)(rings)
                    if not c.is_empty():
                        layers.append((_hex(fill), c))
            if stroke != "none":
                w = float((_NUM.findall(st.get("stroke-width", "1")) or [1])[0]) * k
                pens = []
                for closed, q in el_loops:
                    q = np.vstack([q, q[:1]]) if closed else q
                    pens += [C.batch_hull([S.circle(w, 12).translate(a), S.circle(w, 12).translate(b)]) for a, b in zip(q[:-1], q[1:]) if np.hypot(*(b - a)) > 1e-9]
                if pens:
                    layers.append((_hex(stroke), join(pens)))
            el_loops.clear()
        for ch in el:
            walk(ch, mat, st)
    el_loops: list = []
    walk(root, np.eye(3), {})
    if not layers:
        raise ValueError("that SVG has no shapes in it. If it is lettering, convert the text to paths and save it again")
    # later shapes cover earlier ones
    out, over = [], C()
    for col, c in reversed(layers):
        seen = c - over
        over = join(over, c)
        if not seen.is_empty():
            out.append((col, seen))
    merged: dict[str, list] = {}
    for col, c in reversed(out):
        merged.setdefault(col, []).append(c)
    return [(k, join(v)) for k, v in merged.items()]


def _nonzero(rings):
    c = C.non_zero(rings)
    return c if not c.is_empty() else C.non_zero([r[::-1] for r in rings])


def _hex(v: str) -> str:
    from PIL import ImageColor
    try:
        return "#%02x%02x%02x" % ImageColor.getrgb(v)[:3]
    except ValueError:
        return "#000000"


def _matrix(t: str | None) -> np.ndarray:
    m = np.eye(3)
    for name, args in re.findall(r"(\w+)\s*\(([^)]*)\)", t or ""):
        a = [float(x) for x in _NUM.findall(args)]
        q = np.eye(3)
        if name == "matrix" and len(a) == 6:
            q[:2] = [[a[0], a[2], a[4]], [a[1], a[3], a[5]]]
        elif name == "translate" and a:
            q[:2, 2] = a[0], a[1] if len(a) > 1 else 0
        elif name == "scale" and a:
            q[0, 0], q[1, 1] = a[0], a[-1]
        elif name == "rotate" and a:
            c, s = np.cos(np.radians(a[0])), np.sin(np.radians(a[0]))
            q[:2, :2] = [[c, -s], [s, c]]
            if len(a) == 3:
                p = np.array(a[1:])
                q[:2, 2] = p - q[:2, :2] @ p
        elif name == "skewX" and a:
            q[0, 1] = np.tan(np.radians(a[0]))
        elif name == "skewY" and a:
            q[1, 0] = np.tan(np.radians(a[0]))
        m = m @ q
    return m


def _loops(tag: str, el):
    g = lambda k, d=0.0: float((_NUM.findall(el.get(k) or "") or [d])[0])
    if tag == "path":
        yield from _path(el.get("d") or "")
    elif tag == "rect" and g("width") > 0 and g("height") > 0:
        x, y, w, h = g("x"), g("y"), g("width"), g("height")
        rx = min(g("rx") or g("ry"), w / 2)
        ry = min(g("ry") or g("rx"), h / 2)
        if rx and ry:
            a = np.linspace(0, np.pi / 2, 12)
            pts = np.vstack([np.column_stack([cx + rx * np.cos(a + s), cy + ry * np.sin(a + s)]) for cx, cy, s in
                             ((x + w - rx, y + h - ry, 0), (x + rx, y + h - ry, np.pi / 2), (x + rx, y + ry, np.pi), (x + w - rx, y + ry, 1.5 * np.pi))])
        else:
            pts = np.array([(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
        yield True, pts
    elif tag in ("circle", "ellipse"):
        rx, ry = (g("r"), g("r")) if tag == "circle" else (g("rx"), g("ry"))
        if rx > 0 and ry > 0:
            a = np.linspace(0, 2 * np.pi, 96, endpoint=False)
            yield True, np.column_stack([g("cx") + rx * np.cos(a), g("cy") + ry * np.sin(a)])
    elif tag in ("polygon", "polyline"):
        v = [float(x) for x in _NUM.findall(el.get("points") or "")]
        if len(v) >= 4:
            yield tag == "polygon", np.array(v[:len(v) // 2 * 2]).reshape(-1, 2)
    elif tag == "line":
        yield False, np.array([(g("x1"), g("y1")), (g("x2"), g("y2"))])


def _path(d: str):
    tok = re.findall(r"[MmLlHhVvCcSsQqTtAaZz]|" + _NUM.pattern, d)
    i, cmd, p, start, pts, ctrl = 0, "", np.zeros(2), np.zeros(2), [], None
    t = np.linspace(0, 1, 17)[1:, None]
    while i < len(tok):
        if tok[i].isalpha() and tok[i] not in "eE":
            cmd = tok[i]
            i += 1
        elif not cmd or cmd in "Zz":
            break
        up, rel = cmd.upper(), cmd.islower()
        if up == "Z":
            if len(pts) > 1:
                yield True, np.array(pts)
            p, pts, ctrl = start.copy(), [start.copy()], None
            continue
        n = _ARGS[up]
        a = tok[i:i + n]
        if up == "A" and len(a) >= 5 and not all(x in ("0", "1") for x in a[3:5]):     # flags may be glued: "01 5"
            glued = re.match(r"\s*([01])\s*,?\s*([01])", a[3])
            if glued and len(a[3]) > 1:
                rest = a[3][2:]
                tok[i + 3:i + 4] = [a[3][0], a[3][1]] + ([rest] if rest else [])
                a = tok[i:i + n]
        if len(a) < n or any(x.isalpha() for x in a):
            break
        i += n
        v = np.array([float(x) for x in a])
        o = p if rel else np.zeros(2)
        if up == "M":
            if len(pts) > 1:
                yield False, np.array(pts)
            p = v + o
            start, pts, ctrl = p.copy(), [p.copy()], None
            cmd = "l" if rel else "L"
            continue
        if up in "LT" and up == "L":
            p, new = v + o, None
        elif up == "H":
            p = np.array([v[0] + o[0], p[1]])
        elif up == "V":
            p = np.array([p[0], v[0] + o[1]])
        if up in "LHV":
            pts.append(p.copy())
            ctrl = None
            continue
        if up in "CS":
            q = v.reshape(-1, 2) + o
            c1 = q[0] if up == "C" else (2 * p - ctrl[1] if ctrl and ctrl[0] == "C" else p)
            c2, e = q[-2], q[-1]
            new = (1 - t) ** 3 * p + 3 * (1 - t) ** 2 * t * c1 + 3 * (1 - t) * t ** 2 * c2 + t ** 3 * e
            ctrl = ("C", c2)
        elif up in "QT":
            q = v.reshape(-1, 2) + o
            c1 = q[0] if up == "Q" else (2 * p - ctrl[1] if ctrl and ctrl[0] == "Q" else p)
            e = q[-1]
            new = (1 - t) ** 2 * p + 2 * (1 - t) * t * c1 + t ** 2 * e
            ctrl = ("Q", c1)
        else:
            e = v[5:] + o
            new, ctrl = _arc(p, e, abs(v[0]), abs(v[1]), np.radians(v[2]), v[3] != 0, v[4] != 0), None
        pts.extend(new)
        p = np.array(e, float)
    if len(pts) > 1:
        yield False, np.array(pts)


def _arc(p, e, rx, ry, phi, large, sweep):
    if rx == 0 or ry == 0 or np.allclose(p, e):
        return [e]
    R = np.array([[np.cos(phi), np.sin(phi)], [-np.sin(phi), np.cos(phi)]])
    q = R @ (p - e) / 2
    s = max(1.0, np.hypot(q[0] / rx, q[1] / ry))
    rx, ry = rx * s, ry * s
    den = (rx * q[1]) ** 2 + (ry * q[0]) ** 2
    k = np.sqrt(max((rx * ry) ** 2 - den, 0) / den) * (-1 if large == sweep else 1)
    c = k * np.array([rx * q[1] / ry, -ry * q[0] / rx])
    a0, a1 = np.arctan2((q[1] - c[1]) / ry, (q[0] - c[0]) / rx), np.arctan2((-q[1] - c[1]) / ry, (-q[0] - c[0]) / rx)
    da = a1 - a0
    if sweep and da < 0:
        da += 2 * np.pi
    if not sweep and da > 0:
        da -= 2 * np.pi
    a = a0 + da * np.linspace(0, 1, 33)[1:]
    return np.column_stack([rx * np.cos(a) + c[0], ry * np.sin(a) + c[1]]) @ R + (p + e) / 2
