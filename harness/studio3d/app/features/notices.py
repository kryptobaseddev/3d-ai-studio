"""Hands the web server what to tell phones. Who gets it, and sending it, is in web/src/server/notify.server.ts."""
from __future__ import annotations

from ... import notices
from ..web import Feature, Request


def _sent(req: Request) -> dict:
    notices.sent([str(x) for x in req.json()["ids"]])
    return {"ok": True}


def _seen(req: Request) -> dict:
    notices.seen(req.app.home, str(req.json()["what"]))
    return {"ok": True}


# no tool and no route for people: what they hear about is theirs to choose, in the web server
FEATURE = Feature("notices", {}, private={"GET /private/notices": lambda r: {"notices": notices.waiting()}, "POST /private/notices/sent": _sent, "POST /private/notices/seen": _seen,
                                         "POST /private/notices/asking": lambda r: {"asking": notices.asking(str(r.json()["chat"]))}})
