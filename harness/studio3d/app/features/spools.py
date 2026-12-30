"""Filament: what you own, where it is, how much is left."""
from __future__ import annotations

from ...spools import api, track
from ..web import Feature, Request


def _spools(req: Request) -> dict:
    if req.method in ("GET", "HEAD"):
        return api.web_get(req.path)
    return api.web_post(req.path, req.json())


FEATURE = Feature("spools", {"* /api/spools": _spools, "* /api/spools/*": _spools}, start=track.watch)
