"""The model sites: what each one allows, its search address, and how to read a link to it.

`inside` sites have a public API and show results in the app. The others publish none, and MakerWorld's
terms forbid automatic reading, so a person opens those and the app picks up what they download.
"""
from __future__ import annotations

import re
from urllib.parse import quote, quote_plus, urlsplit

from ..rust import either

SITES = {
    "makerworld": {"name": "MakerWorld", "home": "https://makerworld.com/en",
                   "search": "https://makerworld.com/en/search/models?keyword={q}",
                   "about": "Bambu Lab's own library. Most models come with settings for your printer.",
                   "tip": "On the model's page, sign in and download the 3MF or STL file. Don't choose Open in Bambu Studio, which skips this app."},
    "printables": {"name": "Printables", "home": "https://www.printables.com",
                   "search": "https://www.printables.com/search/models?q={q}",
                   "about": "Prusa's library. Lots of useful parts, well sorted.",
                   "tip": "On the model's page, open Files and press Download."},
    "thingiverse": {"name": "Thingiverse", "home": "https://www.thingiverse.com",
                    "search": "https://www.thingiverse.com/search?q={q}&type=things",
                    "about": "The oldest and biggest library.", "inside": True,
                    "tip": "On the model's page, press Download all files."},
    "stlbuddy": {"name": "STLBuddy", "home": "https://stlbuddy.com", "search": None,
                 "about": "Not a library: you type sizes or words and it makes the part. Some downloads cost money.",
                 "tip": "Set your sizes there, then download the STL or 3MF."},
}
_HOSTS = {"makerworld.com": "makerworld", "printables.com": "printables", "thingiverse.com": "thingiverse",
          "stlbuddy.com": "stlbuddy"}
_MODEL = {"makerworld": r"/(?:[a-z]{2}(?:-[a-z]{2})?/)?models/(\d+)", "printables": r"/(?:[a-z]{2}/)?model/(\d+)",
          "thingiverse": r"/thing:(\d+)"}


def site_of(url: str) -> str | None:
    """Which site an address belongs to. Exact hosts only, so makerworld.com.evil.example is nobody."""
    try:
        u = urlsplit(url.strip())
        host = (u.hostname or "").removeprefix("www.")
    except ValueError:
        return None
    return _HOSTS.get(host) if u.scheme in ("http", "https") else None


@either
def read_link(url: str) -> dict:
    """{site, name, id, page} for a pasted address. `id` is None when it isn't one model's page."""
    url = url.strip()
    if "://" not in url:
        url = "https://" + url
    site = site_of(url)
    if not site:
        raise ValueError("That link isn't from MakerWorld, Printables, Thingiverse or STLBuddy. "
                         "Download the file there and add it here.")
    path = urlsplit(url).path
    m = re.match(_MODEL[site], path) if site in _MODEL else None
    return {"site": site, "name": SITES[site]["name"], "id": m and m[1],
            "page": SITES[site]["home"].split("/en")[0] + quote(path, safe="/:-_.~%"), "tip": SITES[site]["tip"]}


@either
def looks_like_link(text: str) -> bool:
    t = text.strip()
    return bool(re.match(r"(https?://\S+|(www\.)?(makerworld|printables|thingiverse|stlbuddy)\.com\b\S*)$", t, re.I))


@either
def listing(query: str = "") -> list[dict]:
    q = quote_plus(query.strip())
    return [{"site": k, "name": s["name"], "about": s["about"], "tip": s["tip"], "inside": bool(s.get("inside")),
             "searches": bool(s["search"]), "url": s["search"].format(q=q) if q and s["search"] else s["home"]}
            for k, s in SITES.items()]
