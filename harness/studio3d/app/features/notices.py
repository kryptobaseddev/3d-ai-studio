"""Hands the web server what to tell phones about prints. Who gets it, and sending it, is in web/src/server/notify.server.ts."""
from __future__ import annotations

from ... import notices
from ..web import Feature, Request


def _sent(req: Request) -> dict:
    notices.sent([str(x) for x in req.json()["ids"]])
    return {"ok": True}


# no tool and no route for people: a notification is a switch on a person's own device
FEATURE = Feature("notices", {}, private={"GET /private/notices": lambda r: {"notices": notices.waiting()}, "POST /private/notices/sent": _sent})
