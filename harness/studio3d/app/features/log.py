"""The activity log: what went wrong and what happened. Who may see which entry is decided in journal.read."""
from __future__ import annotations

from ... import journal
from ..web import Feature, Request, Tool, one_of, text, whole


def _number(s: str | None) -> int | None:
    if not s:
        return None
    if not s.isascii() or not s.isdigit() or len(s) > 9:
        raise ValueError("printer and limit are whole numbers")
    return int(s)


def _list(req: Request) -> dict:
    q = req.query
    return journal.read(req.app.home, req.app.may, q.get("kind"), q.get("part"), _number(q.get("printer")), q.get("before"), _number(q.get("limit")) or 50)


def _note(req: Request) -> dict:
    """From the web server, which has no log of its own. It goes through the same table."""
    d = req.json()
    if isinstance(d.get("fields"), dict):
        journal.note(d.get("code"), **{k: v for k, v in d["fields"].items() if k != "printer"})
    return {"ok": True}


def _t_log(call, **asked) -> dict:
    return journal.read(call.app.home, call.app.may, **asked, named=False)


FEATURE = Feature("log", {"GET /api/log": _list}, private={"POST /private/log": _note}, tools=[
    Tool("activity_log", "What went wrong and what happened lately, newest first: errors, alerts and news from the app, its printers, slicing, chats, backups and updates. "
         "Look here first when something doesn't work. Each entry has a fixed code, when it was first and last seen, how often, and the version that ran. "
         "It never holds names, addresses or messages: a printer is its model and a number, and printers_list has the names. You see what the person may see; "
         "for an admin that includes other people's errors and alerts, marked someone else.", _t_log,
         {"kind": one_of(journal.KINDS), "part": one_of(journal.PARTS), "printer": whole("a number from printers in an earlier answer", minimum=0, maximum=999_999_999),
          "before": text("next from an earlier answer, to go further back"), "limit": whole(minimum=1, maximum=100)}, kind="read"),
])
