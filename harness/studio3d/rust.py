"""Hands filament records (rust/spools), print settings (rust/settings), finding models (rust/find), My Prints (rust/prints),
printers (rust/printers), designs, templates and the Library (rust/designs, rust/shelf), shapes (rust/shape, called by maker/measure.py and maker/shape.py themselves) and the person's keys and Meshy (rust/maker) to Rust, through the app's Rust part (harness/native).

It is all or nothing for a running program: two copies of SQLite in one program can undo each other's file locks, so
nothing here falls back to Python halfway. STUDIO3D_RUST=0 or STUDIO3D_NATIVE=0 keeps everything in Python."""
from __future__ import annotations

import functools
import inspect
import json
import os

from . import journal, native

HERE = os.path.dirname(os.path.abspath(__file__))
KINDS = {"value": ValueError, "missing": KeyError, "no file": FileNotFoundError, "runtime": RuntimeError, "denied": PermissionError}


def on() -> bool:
    return native.on() and native.has("run") and os.environ.get("STUDIO3D_RUST") != "0"


def places() -> dict:
    """Where the filament list, the person's own catalog, the makers' catalogs and Bambu Studio's profiles are."""
    from .easy.settings import profiles_dir
    from .profiles import config_dir
    from .spools.store import db_path
    return {"db": db_path(), "config": config_dir(), "data": HERE, "bambu": profiles_dir()}


def error(kind: str, *said) -> Exception:
    if kind == "printer":
        from .bambu.link import PrinterError
        return PrinterError(*said)
    return KINDS.get(kind, OSError)(*said)


def ask(name: str, given: dict):
    """Runs one Rust function by its name. Only when `on()`."""
    kind, answer = native.module().run(json.dumps(places()), name, json.dumps(given, default=vars))
    if native.has("noted"):
        for code, printer, why in native.module().noted():
            journal.note(code, printer=printer, error=error(why))
    if kind:
        raise error(kind, answer)
    return json.loads(answer)


def either(fn, area: str | None = None, also=None, python_too: bool = False):
    """The Rust function of the same name when it is there, else this one. area: what comes before its name, when that isn't the module.
    also: gives more to send along. python_too: null from Rust means that only Python can do this one, and ``fn`` runs after all."""
    name, takes = f"{area or fn.__module__.rpartition('.')[2]}.{fn.__name__}", inspect.signature(fn)
    in_tuple = str(takes.return_annotation).startswith("tuple")           # JSON has only lists

    @functools.wraps(fn)
    def run(*a, **k):
        if not on():
            return fn(*a, **k)
        given = takes.bind(*a, **k)
        given.apply_defaults()
        said = ask(name, {**given.arguments, **(also() if also else {})})
        if said is None and python_too:
            return fn(*a, **k)
        return tuple(said) if in_tuple and said is not None else said
    run.python = fn
    return run


def me() -> dict:
    """The person something is for, or null for the first account."""
    from .app.people import person
    return {"me": person.get()}


mine = functools.partial(either, also=me)            # for what depends on who asks
