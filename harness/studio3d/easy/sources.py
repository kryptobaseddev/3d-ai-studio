"""Find models. These sites publish no open search API we could confirm, so this returns
links to open in a browser and never scrapes; downloads are picked up from disk."""
from __future__ import annotations

import os
import time
from urllib.parse import quote_plus

from .pipeline import EXTS

SITES = {
    "MakerWorld": "https://makerworld.com/en/search/models?keyword={q}",
    "Printables": "https://www.printables.com/search/models?q={q}",
    "Thingiverse": "https://www.thingiverse.com/search?q={q}&type=things",
    "STL Buddy (customizable)": "https://stlbuddy.com",
}


def search_links(query: str) -> list[dict]:
    return [{"site": s, "url": u.format(q=quote_plus(query.strip()))} for s, u in SITES.items()]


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
