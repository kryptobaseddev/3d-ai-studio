"""Any model a plate can take, as objects made of parts: [{"name", "parts": [{"name", "v", "f", "color", "paint"}]}]. Everything in mm."""
from __future__ import annotations

import json
import os
import posixpath
import re
import zipfile

import numpy as np

from . import core

_BIG = 800_000_000
_MOST, _USES = 60_000_000, 100_000          # a small file can use one shape a million times over. rust/ready/src/open.rs has the same
_ONE = np.eye(4)[:3]


def read(path: str) -> list[dict]:
    if path.lower().endswith(".3mf"):
        return read_3mf(path)
    from ..easy import pipeline
    mesh, _ = pipeline.load(path)
    return [{"name": "", "parts": [{"name": "", "v": np.asarray(mesh.vertices), "f": np.asarray(mesh.faces), "color": None, "paint": ""}]}]


def of_design(made: dict) -> list[dict] | None:
    """A design made again, so every part keeps the color it was given. None if it can't be."""
    from ..tools import core as tools
    from ..tools import shapes
    d = (made or {}).get("design")
    if not d:
        return None
    try:
        _, _, b = tools.build(d["tool"], d["params"])
    except (ValueError, KeyError, OSError, AttributeError):
        return None
    out: dict[str, dict] = {}
    for x in b.parts:
        m = shapes.to_trimesh(x.solid)
        out.setdefault(x.piece, {"name": "" if x.piece == "main" else x.piece, "parts": []})["parts"].append(
            {"name": x.name, "v": np.asarray(m.vertices), "f": np.asarray(m.faces), "color": x.color, "paint": ""})
    return list(out.values())


def _matrix(text: str | None) -> np.ndarray:
    """3MF writes a move as 12 numbers, column by column."""
    if not text:
        return _ONE
    n = np.array([float(x) for x in text.split()])
    if len(n) != 12 or not np.isfinite(n).all():
        raise ValueError("bad transform")
    return n.reshape(4, 3).T


def _then(a: np.ndarray, b: np.ndarray) -> np.ndarray:
    return np.column_stack([a[:, :3] @ b[:, :3], a[:, :3] @ b[:, 3] + a[:, 3]])


def read_3mf(path: str, palette: list | None = None) -> list[dict]:
    from lxml import etree
    xml = lambda b: etree.fromstring(b, etree.XMLParser(resolve_entities=False, no_network=True, huge_tree=True))
    try:
        with zipfile.ZipFile(path) as z:
            if sum(i.file_size for i in z.infolist()) > _BIG:
                raise ValueError("that 3MF is too large")
            names, extruder, called, modifiers = z.namelist(), {}, {}, set()
            named = palette is not None
            palette = palette or []
            if "Metadata/project_settings.config" in names and not named:
                try:
                    palette = [c[:7] for c in json.loads(z.read("Metadata/project_settings.config")).get("filament_colour") or []]
                except (ValueError, AttributeError, TypeError):
                    pass
            if "Metadata/bambuly.config" in names and not named:      # files this app writes name their colors here
                try:
                    palette = [str(c)[:7] for c in json.loads(z.read("Metadata/bambuly.config")).get("colors") or []] or palette
                except (ValueError, AttributeError, TypeError):
                    pass
            if "Metadata/model_settings.config" in names:
                for ob in xml(z.read("Metadata/model_settings.config")).iter("object"):
                    for el in (ob, *ob.iter("part")):
                        key = (ob.get("id"), el.get("id") if el is not ob else None)
                        if el.get("subtype") not in (None, "normal_part"):
                            modifiers.add(key)
                        for md in el.findall("metadata"):
                            if md.get("key") == "extruder":
                                extruder[key] = int(md.get("value") or 0)
                            if md.get("key") == "name":
                                called[key] = md.get("value") or ""
            files = {}

            def model(name):
                if name not in files:
                    root = xml(z.read(name))
                    files[name] = ({o.get("id"): o for o in root.iter("{*}object")}, root)
                return files[name]

            main = next((n for n in names if n.lower() == "3d/3dmodel.model"), None) or next(n for n in names if n.lower().endswith(".model"))
            groups = {}
            for g in model(main)[1].iter("{*}colorgroup", "{*}basematerials"):
                groups[g.get("id")] = [(c.get("color") or c.get("displaycolor") or "#cccccc")[:7] for c in g]

            def color(n):
                return palette[n - 1] if 0 < n <= len(palette) else None

            uses, points, faces, shapes = 0, 0, 0, {}

            def shape(file, oid, ob, mesh):
                """Its corners, triangles, paint and colors, read once however often it is used."""
                if (file, oid) not in shapes:
                    v = np.array([[float(e.get(a)) for a in "xyz"] for e in mesh.find("{*}vertices")])
                    f, codes, shown = [], [], []
                    pid = ob.get("pid")
                    for t in mesh.find("{*}triangles"):
                        f.append([int(t.get(a)) for a in ("v1", "v2", "v3")])
                        codes.append((t.get("paint_color") or t.get("mmu_segmentation") or t.get("{http://schemas.slic3r.org/3mf/2017/06}mmu_segmentation") or "").upper())
                        g = t.get("pid", pid)
                        shown.append(groups[g][int(t.get("p1"))] if g in groups and t.get("p1") is not None else None)
                    f = np.array(f)
                    if len(f) and (f.min() < 0 or f.max() >= len(v) or not np.isfinite(v).all()):
                        raise ValueError("bad mesh")
                    shapes[file, oid] = v, f, core.short(codes), shown
                return shapes[file, oid]

            def walk(file, oid, move, top, part, depth=0):
                nonlocal uses, points, faces
                uses += 1
                if uses > _USES:
                    raise ValueError("that 3MF is too large")
                ob = model(file)[0][oid]
                if depth > 8 or (top, part) in modifiers:
                    return
                mesh = ob.find("{*}mesh")
                if mesh is not None:
                    v, f, paint, shown = shape(file, oid, ob, mesh)
                    pid = ob.get("pid")
                    base = groups[pid][int(ob.get("pindex") or 0)] if pid in groups else color(extruder.get((top, part)) or extruder.get((top, None)) or 1)
                    if len(f):
                        points, faces = points + len(v), faces + len(f)
                        if points > _MOST or faces > _MOST:
                            raise ValueError("that 3MF is too large")
                        v = v @ move[:, :3].T + move[:, 3]
                        if np.linalg.det(move[:, :3]) < 0:
                            f, paint = core.turned_over(v, f, paint)
                        yield {"name": called.get((top, part)) or "", "v": v, "f": f, "color": base, "paint": paint, "shown": shown}
                    return
                comps = ob.find("{*}components")
                for c in comps if comps is not None else ():
                    to = next((x for k, x in c.items() if k.endswith("}path")), None)
                    to = posixpath.normpath(to).lstrip("/") if to else file
                    yield from walk(to, c.get("objectid"), _then(move, _matrix(c.get("transform"))), top, c.get("objectid") if part is None else part, depth + 1)

            out = []
            for it in model(main)[1].iter("{*}item"):
                if it.get("printable") == "0":
                    continue
                oid = it.get("objectid")
                parts = list(walk(main, oid, _matrix(it.get("transform")), oid, None))
                if parts:
                    out.append({"name": called.get((oid, None)) or model(main)[0][oid].get("name") or "", "parts": parts, "palette": palette})
    except (zipfile.BadZipFile, etree.XMLSyntaxError, KeyError, IndexError, TypeError, StopIteration, AttributeError) as e:
        raise ValueError(f"that 3MF could not be read ({type(e).__name__})") from None
    if not out:
        raise ValueError("there are no models in that 3MF")
    unit = {"micron": .001, "centimeter": 10, "inch": 25.4, "foot": 304.8, "meter": 1000}.get(files[main][1].get("unit") or "", 1)
    if unit != 1:
        for o in out:
            for p in o["parts"]:
                p["v"] = p["v"] * unit
    return out


def tidy_name(name: str) -> str:
    name = re.sub(r"[_\s]+", " ", re.sub(r"\.(stl|3mf|obj|ply|glb|step|stp)$", "", os.path.basename(name or ""), flags=re.I)).strip()
    if " " not in name:                               # a file name: words with dashes
        name = name.replace("-", " ").strip()
    return name[:60]
