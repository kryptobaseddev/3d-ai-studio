"""What the screen, the command line and the MCP server all call."""
from __future__ import annotations

import json
import os

from ..maker import keys
from ..rust import either
from . import inbox, link, sites, thingiverse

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
def use(place: Place, where: str, file: str, inside: str | None = None, page: str | None = None) -> dict:
    """`page` is the model's page the person downloaded it from. It fills in what the file itself doesn't say."""
    path = inbox.locate(where, file, place.downloads, place.added)
    source = inbox.describe(path, where) or {}
    if page and not source.get("page"):
        there = sites.read_link(page)
        if there["id"]:
            source = {**source, "site": there["site"], "page": there["page"]}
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


def grab(place: Place, address: str) -> dict:
    """Fetch the file at a web address. -> {upload, source}, or {choose: card} when a zip holds several models."""
    name = link.fetch(address, place.added)
    path = os.path.join(place.added, name)
    card = inbox.describe(path, "added")
    if not card:
        os.remove(path)
        raise ValueError("There is no model in that file.")
    if len(card["inside"]) > 1:
        return {"choose": card}
    upload = inbox.bring_in(path, None, place.uploads)
    os.remove(path)
    place.remember(upload, {**card, "page": address.strip()})
    return {"upload": upload, "source": place.source(upload)}


def bring(place: Place, address: str) -> dict:
    """The same for any address an agent was given: a model's page on a site that allows it, or a file."""
    try:
        there = sites.read_link(address)
    except ValueError:
        return grab(place, address)
    if there["site"] != "thingiverse" or not there["id"]:
        raise ValueError(f"{there['name']} only lets people download, not apps. Give the person {there['page']} to open. "
                         f"{there['tip']} Then they add the file here.")
    files = thingiverse.model(there["id"])["files"]
    if not files:
        raise ValueError("That model has no file this app can print.")
    if len(files) > 1:
        return {"choose": {"model": there["id"], "files": files}}
    return fetch(place, there["id"], files[0]["id"])


def run(action: str, d: dict, out: str) -> dict:
    """For agents. It has no way to save a token.

    `import` takes one of: model and file, download, link. A link to several models answers {choose} instead of a file."""
    place = Place(out, d.get("downloads"))
    if action == "search":
        if sites.looks_like_link(d.get("query") or ""):
            return run("show", {"link": d["query"]}, out)
        r = search(d.get("query", ""), int(d.get("page") or 1), d.get("sort") or "relevant")
        if r["results"]:
            lic = thingiverse.licences_for([x["id"] for x in r["results"]])
            for x in r["results"]:
                x["licence"] = lic.get(x["id"])
        return {**r, "downloads": inbox.recent(place.downloads)}
    if action == "show":
        try:
            r = show(d["link"])
        except ValueError:
            return {"site": None, "page": d["link"], "model": None, "can_import": True, "next": "import it as a link; it must be the address of a file"}
        return {**r, "can_import": bool(r["model"])}
    if action == "downloads":
        return inbox.recent(place.downloads)
    if action == "import":
        if d.get("link"):
            r = bring(place, d["link"])
            if "choose" in r:
                return r
        else:
            r = fetch(place, d["model"], d["file"]) if d.get("model") else use(place, "downloads", d["download"], d.get("inside"))
        return {**r, "path": os.path.abspath(os.path.join(place.uploads, r["upload"]))}
    raise ValueError("choose search, show, downloads or import")
