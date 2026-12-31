"""The optional Rust part (harness/native). Every function that uses it keeps its Python version, which is the
reference the tests compare against and what runs when the Rust part is missing, too old, or fails.

STUDIO3D_NATIVE=0 switches it off."""
from __future__ import annotations

import logging
import os

import numpy as np

NEEDS = "0.1."


def _load():
    try:
        import studio3d_native as m
    except ImportError:
        return None
    return m if m.VERSION.startswith(NEEDS) else None


_module = _load()


def on() -> bool:
    return _module is not None and os.environ.get("STUDIO3D_NATIVE") != "0"


def status() -> dict:
    return {"on": on(), "version": getattr(_module, "VERSION", None)}


def call(name: str, *args):
    """The Rust answer, or None when the caller should use its Python version."""
    try:
        return ask(name, *args)
    except ValueError as e:
        logging.getLogger(__name__).warning("Rust %s refused, using Python instead: %s", name, e)
        return None


def ask(name: str, *args):
    """The same, for a function that may say no: a ValueError is its answer."""
    if not on():
        return None
    try:
        return getattr(_module, name)(*args)
    except (KeyboardInterrupt, SystemExit, ValueError):
        raise
    except BaseException as e:            # a Rust panic is not an Exception
        logging.getLogger(__name__).warning("Rust %s failed, using Python instead: %s", name, e)
        return None


def points(a) -> np.ndarray:
    return np.ascontiguousarray(a, np.float64)


def faces(a) -> np.ndarray:
    return np.ascontiguousarray(a, np.int64)


def has(name: str) -> bool:
    """Whether the installed Rust part is new enough to hold this function."""
    return hasattr(_module, name)


def module():
    return _module
