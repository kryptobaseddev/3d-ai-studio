"""Write a design: one STL per piece, a color 3MF for Bambu Studio, a GLB and a picture."""
from __future__ import annotations

import json
import os
import re
import zipfile

import numpy as np
import trimesh

from .. import native, rust
from ..exporters import _hex_to_rgba, _xml_escape


def _rows(meshes: list) -> list:
    """Meshes and their parts as rust/tools takes them."""
    word = lambda x, k: getattr(x, k, None) or ""
    return [(native.points(m.vertices), native.faces(m.faces), word(x, "name"), word(x, "color"), word(x, "piece")) for m, x in meshes]


def _in_rust(name: str) -> bool:
    return rust.on() and native.has(name)


def write(meshes: list, folder: str, slug: str, look: bool = False, show: list | None = None) -> dict:
    """``meshes`` is [(trimesh, Part)], already placed on the plate. ``look`` writes only what a screen needs, which is many
    times quicker. ``show`` is drawn instead of the plate, on the screen and in the picture."""
    if _in_rust("design_files") and (got := native.ask("design_files", _rows(meshes), folder, slug, look, show and _rows(show))):
        return json.loads(got)
    path = lambda n: os.path.join(folder, n)
    glb(show or meshes, path("model.glb"))
    files = {"glb": "model.glb"}
    pieces: dict[str, list] = {}
    for m, x in meshes:
        pieces.setdefault(x.piece, []).append(m)
    if len(pieces) > 1:
        files["pieces"] = [f"parts/{i:02d}-{re.sub(r'[^a-z0-9]+', '-', k.lower()).strip('-') or 'part'}.stl" for i, k in enumerate(pieces, 1)]
    if look:
        return files
    trimesh.util.concatenate([m for m, _ in meshes]).export(path("model.stl"))
    color_3mf(meshes, path("model.3mf"), slug)
    picture(show or meshes, path("preview.png"))
    if len(pieces) > 1:
        os.makedirs(path("parts"), exist_ok=True)
        for n, ms in zip(files["pieces"], pieces.values()):
            trimesh.util.concatenate(ms).export(path(n))
    return {"stl": "model.stl", "3mf": "model.3mf", "preview": "preview.png", **files}


def glb(meshes: list, path: str) -> None:
    scene = trimesh.Scene()
    for i, (m, x) in enumerate(meshes):
        g = m.copy()
        g.visual = trimesh.visual.TextureVisuals(material=trimesh.visual.material.PBRMaterial(
            baseColorFactor=_linear(x.color), metallicFactor=0.0, roughnessFactor=0.7))
        scene.add_geometry(g, geom_name=f"{i + 1} {x.name}")
    scene.apply_transform(trimesh.transformations.rotation_matrix(-np.pi / 2, [1, 0, 0]))   # GLB is Y-up
    scene.export(path)


def _linear(color: str) -> list[float]:
    """glTF wants linear light, not the usual screen values; without this colors look washed out."""
    c = np.array(_hex_to_rgba(color)[:3], float) / 255
    return [*np.where(c <= .04045, c / 12.92, ((c + .055) / 1.055) ** 2.4), 1.0]


def _mesh_xml(m) -> tuple[str, str]:
    return ("".join(f'<vertex x="{a:.4f}" y="{b:.4f}" z="{c:.4f}"/>' for a, b, c in m.vertices),
            "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in m.faces))


def color_3mf(meshes: list, path: str, title: str) -> None:
    """Bambu Studio / OrcaSlicer 3MF. Each piece is one object; its colors are parts inside it,
    so a raised letter stays on top of its plate instead of dropping to the bed."""
    if _in_rust("color_3mf") and native.ask("color_3mf", _rows(meshes), path, title):
        return
    slots: list[str] = []
    for _, x in meshes:
        if x.color not in slots:
            slots.append(x.color)
    blocks, items, cfg = [], [], []
    pieces: dict[str, list] = {}
    for m, x in meshes:
        pieces.setdefault(x.piece, []).append((m, x))
    oid = 0
    for k, g in pieces.items():
        ids = []
        cfg_parts = []
        for m, x in g:
            oid += 1
            ids.append(oid)
            v, t = native.call("mesh_xml", native.points(m.vertices), native.faces(m.faces)) or _mesh_xml(m)
            blocks.append(f'<object id="{oid}" type="model"><mesh><vertices>{v}</vertices>'
                          f'<triangles>{t}</triangles></mesh></object>')
            cfg_parts.append(f'<part id="{oid}" subtype="normal_part"><metadata key="name" value="{_xml_escape(x.name)}"/>'
                             f'<metadata key="extruder" value="{slots.index(x.color) + 1}"/></part>')
        oid += 1
        blocks.append(f'<object id="{oid}" type="model"><components>'
                      + "".join(f'<component objectid="{i}"/>' for i in ids) + "</components></object>")
        items.append(f'<item objectid="{oid}" printable="1"/>')
        name = title if len(pieces) == 1 else k
        cfg.append(f'<object id="{oid}"><metadata key="name" value="{_xml_escape(name)}"/>'
                   f'<metadata key="extruder" value="{slots.index(g[0][1].color) + 1}"/>{"".join(cfg_parts)}</object>')
    head = '<?xml version="1.0" encoding="UTF-8"?>\n'
    model = (head + '<model unit="millimeter" xml:lang="en-US" '
             'xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">'
             f'<metadata name="Title">{_xml_escape(title)}</metadata><metadata name="Application">studio3d</metadata>'
             f'<resources>{"".join(blocks)}</resources><build>{"".join(items)}</build></model>')
    types = (head + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
             '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
             '<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>'
             '<Default Extension="config" ContentType="application/octet-stream"/></Types>')
    rels = (head + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Target="/3D/3dmodel.model" Id="rel0" '
            'Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", types)
        z.writestr("_rels/.rels", rels)
        z.writestr("3D/3dmodel.model", model)
        z.writestr("Metadata/model_settings.config", head + "<config>" + "".join(cfg) + "</config>")
        z.writestr("Metadata/bambuly.config", json.dumps({"colors": slots}))          # so they are still known when it is printed


def picture(meshes: list, path: str, width: int = 900, view=(-62, 38)) -> None:
    """Shaded color picture with true hidden surfaces. Draws at 1.6x and shrinks, for smooth edges."""
    if _in_rust("model_picture") and native.ask("model_picture", _rows(meshes), path, width, tuple(float(v) for v in view)):
        return
    from PIL import Image
    a, e = np.radians(view[0]), np.radians(view[1])
    toward = np.array([np.cos(e) * np.cos(a), np.cos(e) * np.sin(a), np.sin(e)])
    right = np.array([-np.sin(a), np.cos(a), 0.0])
    axes = np.column_stack([right, np.cross(toward, right), toward])
    big = int(width * 1.6)
    v = np.vstack([m.vertices for m, _ in meshes]) @ axes
    lo, span = v.min(0), np.ptp(v, axis=0)
    k = 0.9 * big / max(span[:2])
    w, h = (np.ceil(span[:2] * k) + 0.1 * big).astype(int)
    light = np.array([0.30, -0.45, 0.84])
    layers = []
    for m, x in meshes:
        n = m.face_normals
        keep = n @ toward > 1e-6
        at = (m.vertices @ axes - lo) * k
        at[:, :2] += 0.05 * big
        layers.append((native.points(at), native.faces(m.faces[keep]), native.points(0.42 + 0.58 * np.clip(n[keep] @ light, 0, 1)),
                       [float(c) for c in _hex_to_rgba(x.color)[:3]]))
    img = native.call("draw", layers, int(w), int(h), 246)
    if img is None:
        img = _draw(layers, w, h, 246)
    im = Image.fromarray(img.reshape(h, w, 3))
    im.resize((round(w / 1.6), round(h / 1.6)), Image.LANCZOS).save(path)


def _draw(layers: list, w: int, h: int, background: int) -> np.ndarray:
    """The picture's pixels. Each layer is (corners on screen, faces, shade per face, color)."""
    depth, img = np.full(w * h, -np.inf), np.full((w * h, 3), background, np.uint8)
    for points, faces, shade, color in layers:
        tri, rgb = points[faces], np.array(color)
        for _ in range(12):                              # long triangles waste time, so halve them first
            side = np.ptp(tri[..., :2], axis=1).max(1)
            long = side > 48
            if not long.any():
                break
            t, sh = tri[long], shade[long]
            e2 = np.linalg.norm(t - np.roll(t, -1, axis=1), axis=2).argmax(1)
            r = np.arange(len(t))
            p, q, o = t[r, e2], t[r, (e2 + 1) % 3], t[r, (e2 + 2) % 3]
            mid = (p + q) / 2
            tri = np.concatenate([tri[~long], np.stack([p, mid, o], 1), np.stack([mid, q, o], 1)])
            shade = np.concatenate([shade[~long], sh, sh])
        x0, y0 = np.floor(tri[..., 0].min(1)).astype(int), np.floor(tri[..., 1].min(1)).astype(int)
        nx, ny = np.ceil(tri[..., 0].max(1)).astype(int) - x0 + 1, np.ceil(tri[..., 1].max(1)).astype(int) - y0 + 1
        cells = nx * ny
        start = 0
        ends = np.cumsum(cells)
        while start < len(tri):
            stop = max(start + 1, int(np.searchsorted(ends, (ends[start - 1] if start else 0) + 6_000_000)))
            s = slice(start, stop)
            f = np.repeat(np.arange(start, stop), cells[s])
            i = np.arange(len(f)) - np.repeat(np.cumsum(cells[s]) - cells[s], cells[s])
            px, py = x0[f] + i % nx[f], y0[f] + i // nx[f]
            A, B, D = tri[f, 0], tri[f, 1], tri[f, 2]
            den = (B[:, 1] - D[:, 1]) * (A[:, 0] - D[:, 0]) + (D[:, 0] - B[:, 0]) * (A[:, 1] - D[:, 1])
            den = np.where(np.abs(den) < 1e-9, np.inf, den)
            u = ((B[:, 1] - D[:, 1]) * (px - D[:, 0]) + (D[:, 0] - B[:, 0]) * (py - D[:, 1])) / den
            t = ((D[:, 1] - A[:, 1]) * (px - D[:, 0]) + (A[:, 0] - D[:, 0]) * (py - D[:, 1])) / den
            ok = (u >= -1e-3) & (t >= -1e-3) & (u + t <= 1.001) & np.isfinite(den) & (px >= 0) & (px < w) & (py >= 0) & (py < h)
            z = (u * A[:, 2] + t * B[:, 2] + (1 - u - t) * D[:, 2])[ok]
            at = ((h - 1 - py) * w + px)[ok]
            order = np.argsort(z)
            at, z, sh = at[order], z[order], shade[f[ok][order]]
            last = np.full(w * h, -1)
            last[at] = np.arange(len(at))                # the nearest one is written last
            hit = np.flatnonzero(last >= 0)
            j = last[hit]
            near = z[j] > depth[hit]
            depth[hit[near]] = z[j[near]]
            img[hit[near]] = (rgb * sh[j[near], None]).astype(np.uint8)
            start = stop
    return img
