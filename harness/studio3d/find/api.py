"""What the screen, the command line and the MCP server all call."""
from __future__ import annotations

import json
import os

from ..maker import keys
from ..rust import either
from . import inbox, sites, thingiverse

STEPS = "https://www.thingiverse.com/apps/create"


class Place:
    """Where files go: `uploads` is what printing reads, and notes about their origin sit beside it."""

    def __init__(self, out: str, downloads: str | None = None):
        self.uploads, self.added = os.path.join(out, "_uploads"), os.path.join(out, "_find", "added")
        self.notes, self.downloads = os.path.join(out, "_find", "sources"), downloads

    def remember(self, upload: str, source: dict) -> None:
        """Keep creator, license and page with the model, so credit is never lost."""
        keep = {k: source.get(k) for k in ("site", "title", "creator", "page", "licence")}
        os.makedirs(self.notes, exist_ok=True)
        with open(os.path.join(self.notes, upload + ".json"), "w", encoding="utf-8") as f:
            json.dump(keep, f)

    def source(self, upload: str) -> dict:
        try:
            with open(os.path.join(self.notes, os.path.basename(upload) + ".json"), encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}


@either
def status() -> dict:
    return {"thingiverse": {"connected": thingiverse.connected(), "get_a_token": STEPS}, "sites": sites.listing()}


@either
def connect(token: str) -> dict:
    """Save the token once Thingiverse has accepted it. An empty one disconnects. Only the app's own screen calls this."""
    token = (token or "").strip()
    if token:
        if not token.isascii() or any(c.isspace() for c in token):
            raise ValueError("that doesn't look like an App Token")
        thingiverse.check(token)
    keys.save("thingiverse", token)
    return status()


@either
def search(query: str, page: int = 1, sort: str = "relevant") -> dict:
    """Results from sites with an API, and addresses to open for the rest. A failing site never hides the others."""
    query = (query or "").strip()
    if not query:
        raise ValueError("type what you're looking for")
    out = {"query": query, "sites": sites.listing(query), "results": [], "more": False, "total": None, "page": page,
           "connected": thingiverse.connected(), "problem": None}
    if out["connected"]:
        try:
            out.update(thingiverse.search(query, page, sort))
        except RuntimeError as e:
            out["problem"] = str(e)
    return out


@either
def show(link: str) -> dict:
    """What a pasted link is, and whether the app can fetch it."""
    d = sites.read_link(link)
    if d["site"] == "thingiverse" and d["id"] and thingiverse.connected():
        return {**d, "model": thingiverse.model(d["id"])}
    return {**d, "model": None}


@either
def fetch(place: Place, model, file) -> dict:
    name, body, source = thingiverse.fetch(model, file)
    upload = inbox.put(name, body, place.uploads)
    place.remember(upload, source)
    return {"upload": upload, "source": source}


@either
def use(place: Place, where: str, file: str, inside: str | None = None) -> dict:
    path = inbox.locate(where, file, place.downloads, place.added)
    source = inbox.describe(path, where) or {}
    upload = inbox.bring_in(path, inside, place.uploads)
    place.remember(upload, source)
    return {"upload": upload, "source": place.source(upload)}


def add(place: Place, name: str, body: bytes) -> dict:
    """A file sent from this phone or computer. Zips are fine."""
    if not inbox._wanted(name):
        raise ValueError("That isn't a model file. Use an STL, 3MF, OBJ, PLY, GLB or a zip of them.")
    path = os.path.join(place.added, inbox.put(name, body, place.added))
    card = inbox.describe(path, "added")
    if not card:
        os.remove(path)
        raise ValueError("There is no model in that file.")
    return card


def run(action: str, d: dict, out: str) -> dict:
    """For agents. It has no way to save a token."""
    place = Place(out, d.get("downloads"))
    if action == "search":
        if sites.looks_like_link(d.get("query") or ""):
            return show(d["query"])
        r = search(d.get("query", ""), int(d.get("page") or 1), d.get("sort") or "relevant")
        if r["results"]:
            lic = thingiverse.licences_for([x["id"] for x in r["results"]])
            for x in r["results"]:
                x["licence"] = lic.get(x["id"])
        return {**r, "downloads": inbox.recent(place.downloads)}
    if action == "show":
        return show(d["link"])
    if action == "downloads":
        return inbox.recent(place.downloads)
    if action == "import":
        r = fetch(place, d["model"], d["file"]) if d.get("model") else use(place, "downloads", d["download"], d.get("inside"))
        return {**r, "path": os.path.abspath(os.path.join(place.uploads, r["upload"]))}
    raise ValueError("choose search, show, downloads or import")
