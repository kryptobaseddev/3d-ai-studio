"""What a person calls a print, and what they noted about it. Kept beside plan.json, so making the print again keeps it."""
from __future__ import annotations

import json
import os
import re

from ..rust import either

FILE = "about.json"
DULL = {"model", "print", "part", "object", "mesh", "untitled", "output", "file", "scene"}      # names that say nothing


def plain(file: str) -> str:
    """'phone_stand-v2.stl' as a person would say it."""
    stem = re.sub(r"\.(gcode\.)?[A-Za-z0-9]{2,4}$", "", os.path.basename(file))
    return re.sub(r"[_+]+", " ", stem).strip() or stem or "Print"


def first_name(path: str, name: str | None = None) -> str:
    """The name to start with. A file called model.stl is named after its folder, if that says more."""
    if name:
        return plain(name).replace("-", " ")
    said = plain(path)
    folder = os.path.basename(os.path.dirname(os.path.abspath(path)))
    if said.lower() in DULL and re.search(r"[A-Za-z]{3}", folder) and folder[0].isalnum() and folder.lower() not in DULL | {"downloads", "desktop", "documents", "easy", "tmp"}:
        return plain(folder).replace("-", " ")
    return said


def kept_name(slug: str, plan: dict) -> str:
    """The name a print had. One called only 'model' takes its folder's name, if that says more."""
    said = plan.get("name") or plain(plan.get("source") or slug)
    return first_name(slug, slug) if said.lower() in DULL and slug.lower() not in DULL else said


@either
def read(job_dir: str, plan: dict | None = None) -> dict:
    try:
        with open(os.path.join(job_dir, FILE), encoding="utf-8") as f:
            d = json.load(f)
    except (OSError, ValueError):
        d = {}
    if plan is None:
        with open(os.path.join(job_dir, "plan.json"), encoding="utf-8") as f:
            plan = json.load(f)
    name = d.get("name") or kept_name(os.path.basename(os.path.abspath(job_dir)), plan)
    return {"name": name, "note": d.get("note") or ""}


@either
def write(job_dir: str, name: str | None = None, note: str | None = None) -> dict:
    """Leave out what should stay. The folder, and so the print's address, never changes."""
    now = read(job_dir)
    if name is not None:
        name = " ".join(str(name).split())
        if not name or len(name) > 80:
            raise ValueError("give it a name of 1 to 80 letters")
        now["name"] = name
    if note is not None:
        if len(str(note)) > 2000:
            raise ValueError("keep the note under 2000 letters")
        now["note"] = str(note).strip()
    path = os.path.join(job_dir, FILE)
    with open(path + ".new", "w", encoding="utf-8") as f:
        json.dump(now, f)
    os.replace(path + ".new", path)
    return now
