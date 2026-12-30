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

MAIN = "main"
NOBODY = "nobody"                    # a private call that touches nobody's things. It gets a desk with no folder at all
RIGHTS = ("admin", "prints", "chat", "credits")
_HOME = re.compile(r"[A-Za-z0-9]{8,64}")
NO = {"admin": "only an admin can do that", "prints": "an admin hasn't given you the printers yet",
      "chat": "an admin hasn't given you the chat yet", "credits": "an admin hasn't let you spend Meshy credits yet"}

# where this call's own templates are kept. None is the shared folder, which belongs to the first account
own_templates: contextvars.ContextVar[str | None] = contextvars.ContextVar("own_templates", default=None)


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
    """Make this thread see the templates of the person it works for. Threads started later need copy_context()."""
    if app.home == NOBODY:
        return
    own_templates.set(None if app.home == MAIN else os.path.join(app.out, "_templates"))
