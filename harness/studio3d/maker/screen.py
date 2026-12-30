"""What the person has open while they talk, told to Claude in a line or two.

The page names it: print:JOB, plate:ID, file:UPLOAD, design:ID, spool:ID, or the name of a screen. It only ever becomes words here;
the tools look things up again for themselves.
"""
from __future__ import annotations

import json
import os
import re

from ..easy import about

SCREENS = {"prints": "My prints, the list of every print made ready", "printers": "the Printers screen", "printing": "the Printing screen, with what "
           "every printer is doing now", "plates": "the list of build plates", "spools": "the Filament screen, with every spool and printer slot", "designs": "the list of ready-made designs",
           "find": "the search for models on other sites", "settings": "Settings"}
ITEM = re.compile(r"(print|plate|file|design|spool):([^\x00-\x1f\[\]]{1,160})")


def plan(out: str, job: str) -> dict:
    """A print's own record."""
    folder = os.path.join(out, job or "")
    if not re.fullmatch(r"[a-z0-9][a-z0-9_-]*", job or "") or not os.path.isfile(os.path.join(folder, "plan.json")):
        raise ValueError(f"there is no print called {job!r}; my_prints lists them")
    with open(os.path.join(folder, "plan.json"), encoding="utf-8") as f:
        return json.load(f)


def _print(out: str, job: str) -> str:
    p = plan(out, job)
    s = p["slice"]
    said = about.read(os.path.join(out, job), p)
    facts = {"job": job, **{k: p[k] for k in ("printer", "material", "goal", "size_mm", "issues") if p.get(k)}, **{k: v for k, v in said.items() if v},
             "changed_settings": {k: v for k, v in (p.get("changes") or {}).items() if v},
             "sliced": {k: s[k] for k in ("print_time", "filament_g") if s.get(k) is not None} if s.get("sliced") else f"no: {s.get('reason')}"}
    return "a print that is ready, " + json.dumps(facts)


def looking(out: str, at) -> str | None:
    if not isinstance(at, str):
        return None
    if at in SCREENS:
        return f"They have {SCREENS[at]} open."
    m = ITEM.fullmatch(at)
    if not m:
        return None
    kind, ref = m.groups()
    if kind == "print":
        try:
            what = _print(out, ref)
        except (OSError, ValueError, KeyError):
            return None
    elif kind == "plate":
        from .. import plate as plates
        try:
            p = plates.read(out, ref)
        except (OSError, ValueError, KeyError):
            return None
        what = f"the build plate {json.dumps(p['name'])}, id {p['id']}, for the {p['printer']['model']}, holding " + json.dumps([o["name"] for o in p["objects"]][:20])
    elif kind == "design":
        from .. import tools
        try:
            t = tools.get(ref)
        except (KeyError, ValueError):
            return None
        what = f"the form of the ready-made design {json.dumps(t.name)}, id {t.id}"
    elif kind == "file":
        name = os.path.basename(ref)
        if not os.path.isfile(os.path.join(out, "_uploads", name)):
            return None
        what = f"the page that gets the file {json.dumps(name)} ready to print"
    else:
        what = f"spool {json.dumps(ref)} on the Filament screen"
    return f"On their screen: {what}. \"This\" or \"it\" means that, unless they are talking about the model in this chat."
