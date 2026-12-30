"""Model files recently downloaded on this computer. Searching other sites is in find/."""
from __future__ import annotations

import os
import time

from ..rust import either
from .pipeline import EXTS


@either
def recent_downloads(folder: str | None = None, days: float = 14, limit: int = 12) -> list[dict]:
    folder = folder or os.path.expanduser("~/Downloads")
    out = []
    try:
        with os.scandir(folder) as it:
            for e in it:
                n = e.name.lower()
                if n.endswith(EXTS) and not n.endswith(".gcode.3mf") and e.is_file():
                    out.append({"name": e.name, "path": e.path, "modified": e.stat().st_mtime})
    except OSError:
        return []
    cut = time.time() - days * 86400
    return sorted((x for x in out if x["modified"] > cut), key=lambda x: -x["modified"])[:limit]
