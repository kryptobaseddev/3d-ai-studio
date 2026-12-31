"""Opening a model file, to one plain shape in the file's own numbers (3MF: in mm). Runs in Rust (rust/ready/src/open.rs)."""
from __future__ import annotations

import os

import numpy as np
import trimesh

from . import native, rust

EXTS = (".stl", ".3mf", ".obj", ".ply", ".glb")
NOTHING = "no printable shape was found in that file"


def read(path: str) -> trimesh.Trimesh:
    """Colors and pictures are left out, and corners in the same place are one. ValueError says what is wrong with the file."""
    if not path.lower().endswith(EXTS):
        raise ValueError(f"can't read {os.path.basename(path)}; use one of {', '.join(EXTS)}")
    if rust.on() and native.has("open_model") and (got := native.ask("open_model", os.path.abspath(path))):
        return trimesh.Trimesh(*got, process=False)
    if path.lower().endswith(".3mf"):
        from .plate import files
        parts = [p for o in files.read_3mf(path) for p in o["parts"]]
        n = np.cumsum([0, *(len(p["v"]) for p in parts)])
        mesh = trimesh.Trimesh(np.vstack([p["v"] for p in parts]), np.vstack([p["f"] + k for p, k in zip(parts, n)]))
    else:
        try:
            mesh = trimesh.load(path, force="mesh")
        except (OSError, MemoryError):
            raise
        except Exception as e:                                         # what trimesh trips over in a damaged file is anybody's guess
            raise ValueError(f"that file is damaged ({type(e).__name__})") from None
        if not isinstance(mesh, trimesh.Trimesh):
            raise ValueError(NOTHING)
        mesh = trimesh.Trimesh(mesh.vertices, mesh.faces)
    if not len(mesh.faces):
        raise ValueError(NOTHING)
    return mesh


def mended(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    """One with holes, closed as well as it goes. Its shape isn't rebuilt; `maker.shape.make_solid` does that."""
    if rust.on() and native.has("heal"):
        v, f = native.module().heal(native.points(mesh.vertices), native.faces(mesh.faces))
        return trimesh.Trimesh(np.array(v, float), np.array(f, np.int64), process=False)
    from .validate import heal
    mesh = mesh.copy()
    heal(mesh)
    return mesh
