"""Whose things a call may see, and what that person may do.

The web server decides both (web/src/server/people.server.ts) and sends them with every call: X-User is the account's id, X-Name what they are called (URL-encoded),
X-Home names the folder, X-May lists the rights. Browsers and agents can't set either. A call without a home is refused.

Everything a person makes sits under the app's `out` folder. The first account keeps `out` itself (home "main");
everyone else has the same layout in out/_people/<home>. Handlers get that view as `req.app` or `call.app`, so code
that sticks to app.out, app.uploads, app.job_dir() and app.upload_path() can't reach another person's things.
"""
from __future__ import annotations

import contextvars
import os
import re
import shutil

from .. import journal

MAIN = "main"
NOBODY = "nobody"                    # a private call that touches nobody's things. It gets a desk with no folder at all
RIGHTS = ("admin", "prints", "filament", "settings", "share", "agents", "chat", "credits")
_HOME = re.compile(r"[A-Za-z0-9]{8,64}")
OF = {"reports": "agents"}           # a switch of an agent that goes with a right by another name: whoever may have agents may let them prepare a report
NO = {"admin": "only an admin can do that", "prints": "an admin hasn't given you the printers yet",
      "filament": "an admin hasn't let you change filament yet", "settings": "an admin hasn't let you change saved print settings yet",
      "share": "an admin hasn't let you share with others yet", "agents": "an admin hasn't let you connect agents yet",
      "chat": "an admin hasn't given you the chat yet", "credits": "an admin hasn't let you spend Meshy credits yet"}

# who this call is for: the account's id and the name others see. None on the command line, which acts for the first account
person: contextvars.ContextVar[tuple[str, str] | None] = contextvars.ContextVar("person", default=None)


def rights(header: str | None) -> frozenset[str]:
    return frozenset(RIGHTS) & {x.strip() for x in (header or "").split(",")}


def need(may, right: str) -> None:
    if right not in may:
        raise PermissionError(NO[right])


def folder(out: str, home: str) -> str:
    if home == MAIN:
        return out
    if not _HOME.fullmatch(home or ""):
        raise PermissionError("not allowed")
    return os.path.join(out, "_people", home)


def forget(out: str, home: str) -> None:
    """Delete everything a person made. The first account's folder is the app's own, so never that one."""
    d = folder(out, home)
    if d == out:
        raise ValueError("the first account's things can't be deleted this way")
    shutil.rmtree(d, ignore_errors=True)


def enter(app) -> None:
    """Make this thread work for this person, so it sees their library. Threads started later need copy_context()."""
    journal.home.set(None if app.home == NOBODY else app.home)
    if app.home == NOBODY or not app.user:
        person.set((NOBODY, "") if app.home != MAIN else None)
        return
    from ..shelf import carry
    person.set((app.user, app.name))
    carry.arrive(app.user, app.name, app.home, app.out)
