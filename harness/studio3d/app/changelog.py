"""CHANGELOG.md as data, for the app (features/updates.py) and the website (docs/site/build.py, which loads only this file)."""
from __future__ import annotations

import re
from datetime import datetime


def releases(text: str) -> list[dict]:
    """Newest first, as written. Lines written any other way are left out: a newer version's file comes from the internet."""
    found: list[dict] = []
    for line in text.splitlines():
        if m := re.fullmatch(r"## (\d{4}-\d\d-\d\d) (\d\d:\d\d) (.+)", line):
            found.append({"at": f"{m[1]}T{m[2]}:00Z", "title": m[3].strip(), "items": []})
        elif found and (m := re.fullmatch(r"- (New|Better|Fixed): (?:\*\*(.+?)\*\* ?)?(.*)", line)):
            found[-1]["items"].append({"kind": m[1].lower(), "name": m[2], "text": m[3].strip()})
    return [r for r in found if r["items"] and _real(r["at"])]


def numbered(found: list[dict], notes: dict) -> list[dict]:
    """Each with the version that brought it and when that came out, as far as known. The time in the file only tells the entries apart."""
    return [{**r, "version": (n := notes.get(r["at"]) or {}).get("version"), "out": n.get("at") or r["at"]} for r in found]


def _real(at: str) -> bool:
    try:
        return bool(datetime.fromisoformat(at))
    except ValueError:
        return False
