"""Models in more than one color. The file is Bambu Studio's own kind of 3MF: a filament number on each part, and paint on single
triangles. Here it is read, set on the plate and written again without anything that isn't shape or color."""
from __future__ import annotations

import json
import math
import os
import re
import zipfile
from types import SimpleNamespace
from xml.etree import ElementTree as ET

import numpy as np
import trimesh

from .. import native, rust
from ..rust import either

CORE = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
PATH = "{http://schemas.microsoft.com/3dmanufacturing/production/2015/06}path"
MODEL, PARTS, MAIN = "3D/3dmodel.model", "Metadata/model_settings.config", "Metadata/project_settings.config"
OURS = "Metadata/bambuly.config"                 # the colors, for files we write; Bambu Studio leaves it alone
MOST = 9                                          # an AMS 3H holds nine spools
BIGGEST = 400_000_000
MOST_USES, MOST_CORNERS = 100_000, 60_000_000     # a small file can use one shape a million times over
FAMILY = {"PLA": "PLA", "PLA-CF": "PLA", "PETG": "PETG", "PETG-CF": "PETG", "ABS": "ABS", "ASA": "ABS"}      # these stick to each other
_Q = f"{{{CORE}}}"


def _xml(data: bytes) -> ET.Element:
    if b"<!DOCTYPE" in data or b"<!ENTITY" in data:
        raise ValueError("that 3MF is not from a slicer")
    return ET.fromstring(data)


def _paint(code: str) -> dict[int, float]:
    """How much of a triangle has which filament, 0 being the part's own. Written from the last digit to the first."""
    digits = iter(int(c, 16) for c in reversed(code))
    out: dict[int, float] = {}

    def walk(share: float) -> None:
        n = next(digits)
        if n & 3:                                 # cut into 2, 3 or 4 smaller ones
            for _ in range((n & 3) + 1):
                walk(share / ((n & 3) + 1))
            return
        state = n >> 2
        if state == 3:
            more = next(digits)
            while more == 15:
                state, more = state + 15, next(digits)
            state += more
        out[state] = out.get(state, 0) + share
    try:
        walk(1.0)
    except (StopIteration, RecursionError):
        raise ValueError("the paint in that 3MF can't be read") from None
    return out


def _matrix(text: str | None) -> np.ndarray:
    m = np.eye(4)
    if text:
        m[:3] = np.array([float(x) for x in text.split()]).reshape(4, 3).T
    return m


class Plate:
    """`parts` is [(mesh on the plate, filament of each face)]; `used` the filaments that are somewhere on it."""

    def __new__(cls, path: str):
        return object.__new__(_RustPlate if cls is Plate and rust.on() and native.has("Plate") else cls)

    def __init__(self, path: str):
        with zipfile.ZipFile(path) as z:
            if sum(i.file_size for i in z.infolist()) > BIGGEST:
                raise ValueError("that 3MF is too big")
            names = set(z.namelist())
            if MODEL not in names:
                raise ValueError("that is not a 3MF model")
            self.files = {n: z.read(n) for n in names if n.startswith("3D/") and not n.endswith("/")}
            settings = _xml(z.read(PARTS)) if PARTS in names else ET.Element("config")
            self.colors = _colors(z, names)
        self.plates = len(settings.findall("plate"))
        self.models = {n: _xml(b) for n, b in self.files.items() if n.endswith(".model")}
        self.shapes = {(n, o.get("id")): o for n, m in self.models.items() for o in m.iter(_Q + "object")}
        self.own, self.names = {}, {}             # object, or object and part, to its filament
        for o in settings.findall("object"):
            self.names[o.get("id")] = _meta(o, "name")
            self.own[o.get("id")] = _filament(_meta(o, "extruder"), 1)
            for p in o.findall("part"):
                if p.get("subtype", "normal_part") != "normal_part":
                    raise ValueError("that 3MF has cut-outs or special areas, which only Bambu Studio can print")
                self.own[o.get("id"), p.get("id")] = _filament(_meta(p, "extruder"), self.own[o.get("id")])
        self.items = [i for i in self.models[MODEL].iter(_Q + "item") if i.get("printable") != "0"]
        self.parts, self.used, self.groups = [], set(), []
        self._seen = [0, 0, 0]                    # shapes looked at, corners, triangles
        for i in self.items:
            start = len(self.parts)
            self._add(i.get(PATH), i.get("objectid"), _matrix(i.get("transform")), i.get("objectid"), None, 0)
            self.groups.append(self.parts[start:])
        if not self.parts:
            raise ValueError("no printable shape was found in that file")

    def _add(self, where, oid, place, top, part, depth) -> None:
        where = (where or "/" + MODEL).lstrip("/")
        o = self.shapes.get((where, oid))
        if o is None or depth > 8:
            raise ValueError("that 3MF is damaged")
        self._count(1, 0, 0)
        for c in o.iter(_Q + "component"):
            self._add(c.get(PATH) or "/" + where, c.get("objectid"), place @ _matrix(c.get("transform")), top, part or c.get("objectid"), depth + 1)
        mesh = o.find(_Q + "mesh")
        if mesh is None:
            return
        points = np.array([[float(v.get(k)) for k in "xyz"] for v in mesh.iter(_Q + "vertex")]).reshape(-1, 3)
        own = self.own.get((top, part), self.own.get(top, 1))
        faces, which = [], []
        for t in mesh.iter(_Q + "triangle"):
            faces.append([int(t.get(k)) for k in ("v1", "v2", "v3")])
            shares = _paint(code) if (code := t.get("paint_color")) else {0: 1.0}
            self.used |= {s or own for s in shares}
            which.append(max(shares, key=shares.get) or own)
        if any(not 0 <= i < len(points) for f in faces for i in f):
            raise ValueError("that 3MF is damaged")
        self._count(0, len(points), len(faces))
        m = trimesh.Trimesh(points, np.array(faces).reshape(-1, 3), process=False)
        m.apply_transform(place)
        self.parts.append((m, np.array(which, int)))

    def _count(self, *more: int) -> None:
        self._seen = [a + b for a, b in zip(self._seen, more)]
        if self._seen[0] > MOST_USES or max(self._seen[1:]) > MOST_CORNERS:
            raise ValueError("that 3MF is too big")

    @property
    def mesh(self) -> trimesh.Trimesh:
        return trimesh.util.concatenate([m for m, _ in self.parts])

    def by_color(self, colors: list[str]) -> list:
        """[(mesh, {color})] for a picture or a colored model."""
        out = []
        for n in sorted(set(np.concatenate([w for _, w in self.parts]).tolist())):
            bits = [m.submesh([np.flatnonzero(w == n)], append=True, repair=False) for m, w in self.parts if (w == n).any()]
            out.append((trimesh.util.concatenate(bits), SimpleNamespace(color=colors[n - 1], name=f"Color {n}", piece="")))
        return out

    def write(self, path: str, move=(0, 0, 0), one: bool = False) -> None:
        """Only shapes, places and colors, moved on the plate. With `one`, all in the first filament, to compare."""
        root = self.models[MODEL]
        build = root.find(_Q + "build")
        shift = np.eye(4)
        shift[:3, 3] = move
        before = [(i, i.get("transform")) for i in self.items]
        gone = [i for i in build if i not in self.items]
        paint = [(t, t.attrib.pop("paint_color")) for m in self.models.values() for t in m.iter(_Q + "triangle") if "paint_color" in t.attrib] if one else []
        for i in gone:
            build.remove(i)
        for i, was in before:
            i.set("transform", " ".join(f"{x:.6f}" for x in (shift @ _matrix(was))[:3].T.ravel()))
        cfg = ET.Element("config")
        for oid in {i.get("objectid"): 1 for i in self.items}:
            o = ET.SubElement(cfg, "object", id=oid)
            ET.SubElement(o, "metadata", key="name", value=self.names.get(oid) or "Part")
            ET.SubElement(o, "metadata", key="extruder", value="1" if one else str(self.own.get(oid, 1)))
            for key, n in self.own.items():
                if isinstance(key, tuple) and key[0] == oid:
                    p = ET.SubElement(o, "part", id=key[1], subtype="normal_part")
                    ET.SubElement(p, "metadata", key="extruder", value="1" if one else str(n))
        ET.register_namespace("", CORE)
        ET.register_namespace("p", PATH[1:].split("}")[0])
        head = b'<?xml version="1.0" encoding="UTF-8"?>\n'
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("[Content_Types].xml", head + b'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                       b'<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                       b'<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>'
                       b'<Default Extension="config" ContentType="application/octet-stream"/></Types>')
            z.writestr("_rels/.rels", head + b'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship '
                       b'Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
            for n, b in self.files.items():
                if n in self.models:
                    b = head + ET.tostring(self.models[n])
                elif not n.endswith(".rels"):
                    continue
                z.writestr(n, b)
            z.writestr(PARTS, head + ET.tostring(cfg))
        for i, was in before:                      # as it was read, so it can be written again
            i.set("transform", was) if was else i.attrib.pop("transform", None)
        build.extend(gone)
        for t, code in paint:
            t.set("paint_color", code)


class _RustPlate(Plate):
    """The same, read and written by rust/ready."""

    def __init__(self, path: str):
        p = self._plate = native.module().Plate(path)
        self.colors, self.plates, self.used = p.colors, p.plates, set(p.used)
        self.parts = [(trimesh.Trimesh(v, f, process=False), which) for v, f, which in p.parts()]
        self.groups = [self.parts[a:b] for a, b in p.groups]

    def write(self, path: str, move=(0, 0, 0), one: bool = False) -> None:
        self._plate.write(path, [float(x) for x in move], one)


def _meta(o: ET.Element, key: str) -> str | None:
    return next((m.get("value") for m in o.findall("metadata") if m.get("key") == key), None)


def _filament(text: str | None, other: int) -> int:
    return int(text) if text and text.isdigit() and int(text) else other


def _colors(z: zipfile.ZipFile, names: set) -> list[str]:
    for n, key in ((OURS, "colors"), (MAIN, "filament_colour")):
        if n in names:
            try:
                got = json.loads(z.read(n))[key]
                return [clean(c) for c in got]
            except (ValueError, KeyError, TypeError):
                continue
    return []


@either
def clean(color) -> str:
    m = re.fullmatch(r"#?([0-9a-fA-F]{6})([0-9a-fA-F]{2})?", str(color or "").strip())
    if not m:
        raise ValueError(f"{color!r} is not a color like #1b2a4a")
    return "#" + m[1].lower()


@either
def several(path: str) -> list[str] | None:
    """The colors in this file, if it can be printed in them from here. Otherwise None, and it prints in one color as before."""
    if not path.lower().endswith(".3mf"):
        return None
    try:
        with zipfile.ZipFile(path) as z:
            if len(_colors(z, set(z.namelist()))) < 2:
                return None
        p = Plate(path)
    except (ValueError, TypeError, zipfile.BadZipFile, ET.ParseError):
        return None
    return p.colors if len(p.used) > 1 and max(p.used) <= min(len(p.colors), MOST) and p.plates < 2 else None


@either
def far(a: str | None, b: str | None) -> float:
    """How different two colors look, 0 to about 765."""
    if not a or not b:
        return 765.0
    (r, g, x), (s, h, y) = ([int(clean(c)[i:i + 2], 16) for i in (1, 3, 5)] for c in (a, b))
    m = (r + s) / 2
    return math.sqrt((2 + m / 256) * (r - s) ** 2 + 4 * (g - h) ** 2 + (2 + (255 - m) / 256) * (x - y) ** 2)


# ---- the small tower the slicer adds, where each color starts cleanly

@either
def room(boxes: list, bed, size, gap: float = 6) -> tuple[float, float] | None:
    """The front left corner of a free spot, as near to the parts as it goes. Boxes are x0, y0, x1, y1."""
    w, d = size
    edge = 8
    middle = np.mean([[(b[0] + b[2]) / 2, (b[1] + b[3]) / 2] for b in boxes], axis=0)
    best = None
    for x in np.arange(edge, bed[0] - edge - w + .01, 4):
        for y in np.arange(edge, bed[1] - edge - d + .01, 4):
            if any(x < b[2] + gap and x + w > b[0] - gap and y < b[3] + gap and y + d > b[1] - gap for b in boxes):
                continue
            away = math.hypot(x + w / 2 - middle[0], y + d / 2 - middle[1])
            if best is None or away < best[0]:
                best = away, float(x), float(y)
    return best and best[1:]


@either
def tower_in(path: str) -> list | None:
    """Where the slicer really put it."""
    with zipfile.ZipFile(path) as z:
        try:
            d = json.loads(z.read("Metadata/plate_1.json"))
        except (KeyError, ValueError):
            return None
    return next(([round(v, 1) for v in o["bbox"]] for o in d.get("bbox_objects", []) if o.get("name") == "wipe_tower"), None)


def write_glb(shown: list, path: str) -> None:
    from ..tools.export import _linear
    scene = trimesh.Scene()
    for m, x in shown:
        g = m.copy()
        g.visual = trimesh.visual.TextureVisuals(material=trimesh.visual.material.PBRMaterial(baseColorFactor=_linear(x.color), metallicFactor=0.0, roughnessFactor=0.7))
        scene.add_geometry(g, geom_name=x.name)
    scene.apply_transform(trimesh.transformations.rotation_matrix(-np.pi / 2, [1, 0, 0]))
    scene.export(path)
    assert os.path.getsize(path)
