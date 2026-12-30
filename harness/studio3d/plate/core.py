"""Painting and arranging, from Python. The work is in Rust (harness/plate-core), built to core.wasm, which the browser runs too.
Node runs it here; the app always has Node, because its screens need it."""
from __future__ import annotations

import json
import os
import shutil
import tempfile

import numpy as np

from .. import helper

HERE = os.path.dirname(os.path.abspath(__file__))


def ask(do: str, **what):
    node = shutil.which("node")
    if not node:
        raise RuntimeError("Node is missing on this computer, and the plate needs it")
    r = helper.run([node, os.path.join(HERE, "run.mjs")], input=json.dumps({"do": do, **what}), capture_output=True, text=True, timeout=120)
    if r.returncode:
        raise ValueError("that couldn't be done to this shape") from RuntimeError(r.stderr[-800:])
    return json.loads(r.stdout)


def write_mesh(path: str, v: np.ndarray, f: np.ndarray) -> None:
    with open(path, "wb") as out:
        out.write(np.array([len(v), len(f)], "<u4").tobytes() + np.asarray(v, "<f4").tobytes() + np.asarray(f, "<u4").tobytes())


def read_mesh(path: str) -> tuple[np.ndarray, np.ndarray]:
    with open(path, "rb") as f:
        b = f.read()
    nv, nf = np.frombuffer(b, "<u4", 2)
    return np.frombuffer(b, "<f4", nv * 3, 8).reshape(-1, 3).astype(float), np.frombuffer(b, "<u4", nf * 3, 8 + nv * 12).reshape(-1, 3).astype(np.int64)


def turned_over(v: np.ndarray, f: np.ndarray, paint: str) -> tuple[np.ndarray, str]:
    """A mirrored shape is inside out. Its triangles the right way round, with their paint."""
    over = np.asarray(f)[:, ::-1]
    if not paint:
        return over, ""
    if not any(len(r.partition("*")[0]) > 2 for r in paint.split(",")):
        return over, paint                      # whole triangles don't care which way round they are
    with tempfile.TemporaryDirectory(prefix="plate-") as d:
        a, b = os.path.join(d, "was"), os.path.join(d, "now")
        write_mesh(a, np.asarray(v) * [-1, 1, 1], f)            # mirrored back, and drawn mirrored: outside is outside
        write_mesh(b, v, over)
        return over, ask("take", mesh=b, scale=[1, 1, 1], paint="", **{"from": [{"mesh": a, "scale": [-1, 1, 1], "paint": paint}]})["paint"]


def codes(paint: str, count: int) -> list[str]:
    """One `paint_color` for each triangle, from the short form the plate keeps."""
    if not paint:
        return [""] * count
    out = []
    for run in paint.split(","):
        c, _, n = run.partition("*")
        out += [c] * int(n or 1)
    if len(out) != count:
        raise ValueError("this paint belongs to another shape")
    return out


def short(all_codes) -> str:
    out, last, n = [], None, 0
    for c in [*all_codes, None]:
        if c == last:
            n += 1
            continue
        if last is not None:
            out.append(f"{last}*{n}" if n > 1 else last)
        last, n = c, 1
    return "" if all(not r.partition("*")[0] for r in out) else ",".join(out)
