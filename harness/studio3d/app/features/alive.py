"""How the app itself is doing, for /health: pages ask it to know when the app is away, back, or about to be updated."""
from __future__ import annotations

from ..web import Feature, Request
from . import updates


def _alive(req: Request) -> dict:
    return {"ok": True, "updating": updates._it.state != "idle"}


FEATURE = Feature("alive", {}, private={"GET /api/alive": _alive})
