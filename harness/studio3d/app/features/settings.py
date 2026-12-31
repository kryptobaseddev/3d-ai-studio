"""Every print and filament setting, for the person and for the chat. Nothing here touches a printer."""
from __future__ import annotations

from ...easy import options
from ...easy.settings import GOALS, MATERIALS, PRINTERS
from ..agents import Call
from ..web import Feature, Request, Tool, one_of, text, yes
from .printing import CHANGES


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


# ---- for agents

FOR = {"printer": one_of(sorted(PRINTERS)), "material": one_of(sorted(MATERIALS)), "goal": one_of(GOALS), "brand": text("filament brand, if known")}


def _t_list(call: Call, every: bool = False, search: str = "", kind: str | None = None, changes: dict | None = None, **d) -> dict:
    s = _setup(d)
    got = options.check(s, changes)
    return {"settings": options.listing(s, changes, every, search, kind), "said": got["said"], "warnings": got["warnings"]}


_READ = {"POST /api/print-settings": _list, "POST /api/print-settings/check": _check, "GET /api/print-settings/saved": _saved,
         "POST /api/print-settings/save": _save, "POST /api/print-settings/undo": lambda r: options.undo(r.json()["name"])}

# The chat may do all but delete. Saving is safe: the last five versions are kept.
FEATURE = Feature("print-settings", {**_READ, "POST /api/print-settings/delete": _forget},
                  private={k.replace("/api/", "/private/"): v for k, v in _READ.items()},
                  tools=[
    Tool("settings_list", "Every print and filament setting Bambu Studio has: temperatures, cooling, speeds, walls, infill, supports, flow, retraction "
         "and more, with the value now, Bambu's own, and how far it may safely go. Shows the common ones unless you give `search` "
         "words or `every`. Pass `changes` to see their effect and warnings without saving. Use the keys in print_prepare's `changes`.", _t_list,
         {**FOR, "search": text("plain words, like 'bridge fan'"), "kind": one_of(options.KINDS), "every": yes("all of them; long"), "changes": CHANGES},
         ("printer", "material"), "read"),
    Tool("settings_saved", "Settings the person or an agent saved under a name, for print_prepare's `saved`.", lambda call: _saved(None), kind="read"),
    Tool("settings_save", "Save changes under a name to use again. Replacing a name keeps its last five versions for settings_undo.",
         lambda call, name, changes, printer, material, goal="everyday", brand=None: options.save(name, printer, material, goal, changes, brand),
         {"name": text(), "changes": CHANGES, **FOR}, ("name", "changes", "printer", "material"), needs="settings"),
    Tool("settings_undo", "Go back to the version before, for one saved name.", lambda call, name: options.undo(name), {"name": text()}, ("name",), needs="settings"),
    Tool("settings_delete", "Delete saved settings and all their earlier versions, for good. Only when the person asked.",
         lambda call, name: options.forget(name) or {"deleted": name}, {"name": text()}, ("name",), "careful", needs="settings"),
])
