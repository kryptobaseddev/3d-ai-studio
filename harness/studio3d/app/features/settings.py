"""Every print and filament setting, for the person and for the chat. Nothing here touches a printer."""
from __future__ import annotations

from ...easy import options
from ..web import Feature, Request


def _setup(d: dict) -> options.Setup:
    return options.Setup(d.get("printer") or "h3c", d.get("material") or "PLA", d.get("goal") or "everyday", d.get("brand"))


def _list(req: Request) -> dict:
    """The settings, with their value, the usual one and how far they go. Ask for `every` or `search` to see past the short list."""
    d = req.json()
    s, changes = _setup(d), d.get("changes")
    got = options.check(s, changes)
    return {"settings": options.listing(s, changes, bool(d.get("every")), str(d.get("search") or ""), d.get("kind")), "said": got["said"],
            "warnings": got["warnings"]}


def _check(req: Request) -> dict:
    d = req.json()
    return options.check(_setup(d), d.get("changes"))


def _saved(req: Request) -> dict:
    return {"saved": [{"name": n, **{k: v for k, v in s.items() if k != "before"}, "can_undo": bool(s.get("before"))}
                      for n, s in sorted(options.saved().items())]}


def _save(req: Request) -> dict:
    d = req.json()
    return options.save(d["name"], d["printer"], d["material"], d.get("goal") or "everyday", d.get("changes") or {}, d.get("brand"))


def _forget(req: Request) -> dict:
    options.forget(req.json()["name"])
    return {"removed": True}


_READ = {"POST /api/print-settings": _list, "POST /api/print-settings/check": _check, "GET /api/print-settings/saved": _saved,
         "POST /api/print-settings/save": _save, "POST /api/print-settings/undo": lambda r: options.undo(r.json()["name"])}

# The chat may do all but delete. Saving is safe: the last five versions are kept.
FEATURE = Feature("print-settings", {**_READ, "POST /api/print-settings/delete": _forget},
                  private={k.replace("/api/", "/private/"): v for k, v in _READ.items()})
