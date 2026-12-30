"""Thingiverse's official API (thingiverse.com/developers). Read only, with the person's own app token.

Its limit is 300 requests every 5 minutes. Search results carry no license, so that takes one request per
model; pages are small and answers are remembered for a while.
"""
from __future__ import annotations

import http.client
import json
import os
import re
import threading
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from urllib.parse import quote, urlencode, urlsplit

from ..easy.pipeline import EXTS
from ..maker import keys
from ..rust import either
from . import licences

PER_PAGE = 12
MAX_FILE = 200 * 1024 * 1024
MAX_PICTURE = 6 * 1024 * 1024
SORTS = ("relevant", "popular", "newest", "makes")
OFF = "Thingiverse isn't connected yet. Add your free app token in Settings."
UNREADABLE = "Thingiverse sent something unreadable. Try again in a minute."
_seen: dict[str, tuple[float, dict]] = {}
_lock = threading.Lock()


def _base() -> str:
    return os.environ.get("STUDIO3D_THINGIVERSE_URL", "https://api.thingiverse.com").rstrip("/")


def _allowed(url: str) -> bool:
    """Files and pictures come only from Thingiverse itself (or the stand-in used by tests)."""
    u, b = urlsplit(url), urlsplit(_base())
    if (u.scheme, u.netloc) == (b.scheme, b.netloc):
        return True
    return u.scheme == "https" and u.port in (None, 443) and not u.username and \
        ((u.hostname or "") == "thingiverse.com" or (u.hostname or "").endswith(".thingiverse.com"))


class _Stay(urllib.request.HTTPRedirectHandler):
    """Follow redirects inside Thingiverse only, and never pass the token on."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not _allowed(newurl):
            raise RuntimeError("Thingiverse sent us to another website, so the download was stopped.")
        new = super().redirect_request(req, fp, code, msg, headers, newurl)
        if new and urlsplit(newurl).netloc != urlsplit(req.full_url).netloc:
            new.remove_header("Authorization")
        return new


_open = urllib.request.build_opener(_Stay).open


@either
def connected() -> bool:
    return bool(keys.get("thingiverse"))


def _ask(url: str, token: str | None, limit: int) -> tuple[bytes, str]:
    head = {"User-Agent": "studio3d", **({"Authorization": f"Bearer {token}"} if token else {})}
    try:
        with _open(urllib.request.Request(url, headers=head), timeout=30) as r:
            body = r.read(limit + 1)
            kind = r.headers.get_content_type()
    except urllib.error.HTTPError as e:
        if e.headers.get("cf-mitigated"):                  # a robot check. It is theirs to make; never worked around
            raise RuntimeError("Thingiverse wants to check that a person is asking, which an app can't answer. "
                               "Open Thingiverse in your browser instead, or try again later.") from None
        plain = {401: "Thingiverse didn't accept the app token. Add it again in Settings.",
                 403: "Thingiverse doesn't share that one with other apps.", 404: "Thingiverse doesn't have that model any more.",
                 429: "That's a lot of searching. Thingiverse asks us to wait up to 5 minutes."}
        raise RuntimeError(plain.get(e.code) or f"Thingiverse had a problem ({e.code}). Try again in a minute.") from None
    except (urllib.error.URLError, OSError, http.client.HTTPException):
        raise RuntimeError("Can't reach Thingiverse. Check the internet connection.") from None
    if len(body) > limit:
        raise ValueError("that file is too big")
    return body, kind


def _get(path: str, token: str | None = None, **params):
    token = token or keys.get("thingiverse")
    if not token:
        raise RuntimeError(OFF)
    url = _base() + path + ("?" + urlencode(params) if params else "")
    try:
        return json.loads(_ask(url, token, 20 * 1024 * 1024)[0])
    except json.JSONDecodeError:
        raise RuntimeError(UNREADABLE) from None


def check(token: str) -> None:
    """Raises unless Thingiverse accepts the token."""
    try:
        _get("/search/hook", token, per_page=1, type="things")
    except RuntimeError as e:
        if "app token" in str(e):
            raise ValueError("Thingiverse didn't accept that token. Copy the one called App Token.") from None
        raise


def _number(value) -> str:
    if not re.fullmatch(r"\d{1,12}", str(value)):
        raise ValueError("that isn't a Thingiverse model number")
    return str(value)


def _picture(t: dict) -> str | None:
    for u in (t.get("preview_image"), t.get("thumbnail"), (t.get("default_image") or {}).get("url")):
        if isinstance(u, str) and u and _allowed(u):
            return u
    return None


def _card(t: dict) -> dict:
    c = t.get("creator") or {}
    page = t.get("public_url") or ""
    return {"site": "thingiverse", "id": str(t["id"]), "title": t.get("name") or "Untitled",
            "creator": c.get("name"), "creator_page": c.get("public_url") if _allowed(c.get("public_url") or "") else None,
            "page": page if _allowed(page) else f"https://www.thingiverse.com/thing:{t['id']}",
            "picture": _picture(t), "likes": t.get("like_count"), "makes": t.get("make_count", t.get("makecount")),
            "licence": licences.explain(t.get("license"))}


def search(query: str, page: int = 1, sort: str = "relevant") -> dict:
    q = query.strip()
    if not q:
        raise ValueError("type what you're looking for")
    page = max(1, min(int(page), 500))
    if sort not in SORTS:
        raise ValueError(f"sort by one of {', '.join(SORTS)}")
    d = _get("/search/" + quote(q[:200], safe=""), type="things", per_page=PER_PAGE, page=page, sort=sort)
    hits = d.get("hits", []) if isinstance(d, dict) else d
    total = d.get("total") if isinstance(d, dict) else None
    more = page * PER_PAGE < total if isinstance(total, int) else len(hits) == PER_PAGE
    return {"results": [_card(t) for t in hits if t.get("id") and not t.get("is_nsfw")], "total": total, "page": page, "more": more}


def _thing(tid: str) -> dict:
    with _lock:
        hit = _seen.get(tid)
    if hit and time.time() - hit[0] < 3600:
        return hit[1]
    d = _get("/things/" + tid)
    if not isinstance(d, dict) or not d.get("id"):
        raise RuntimeError(UNREADABLE)
    with _lock:
        if len(_seen) > 500:
            _seen.clear()
        _seen[tid] = (time.time(), d)
    return d


@either
def licences_for(ids: list[str]) -> dict:
    """{id: license or None}. One that can't be read is None, and the screen says to check the page."""
    def one(i):
        try:
            return licences.explain(_thing(i).get("license"))
        except RuntimeError:
            return None
    ids = [_number(i) for i in ids][:PER_PAGE]
    if not ids:
        return {}
    with ThreadPoolExecutor(4) as pool:
        return dict(zip(ids, pool.map(one, ids)))


@either
def model(tid) -> dict:
    """One model with the files this app can print."""
    tid = _number(tid)
    t = _thing(tid)
    files = _get(f"/things/{tid}/files")
    return {**_card(t), "files": [
        {"id": str(f["id"]), "name": f.get("name") or "file", "size": f.get("size"),
         "picture": f["thumbnail"] if _allowed(f.get("thumbnail") or "") else None}
        for f in files if (f.get("name") or "").lower().endswith(EXTS)],
        "other_files": sum(not (f.get("name") or "").lower().endswith(EXTS) for f in files)}


def fetch(tid, file_id) -> tuple[str, bytes, dict]:
    """Download one file the person picked: (name, bytes, where it came from)."""
    m = model(tid)
    f = next((f for f in m["files"] if f["id"] == str(file_id)), None)
    if not f:
        raise ValueError("that file isn't part of this model")
    body, kind = _ask(f"{_base()}/files/{_number(file_id)}/download", keys.get("thingiverse"), MAX_FILE)
    if not body or kind in ("text/html", "application/json"):
        raise RuntimeError("Thingiverse didn't send the model. Open its page and download it there.")
    return f["name"], body, {k: m[k] for k in ("site", "title", "creator", "page", "licence")}


def picture(url: str) -> tuple[bytes, str]:
    if not _allowed(url):
        raise ValueError("that picture isn't from Thingiverse")
    body, kind = _ask(url, None, MAX_PICTURE)
    if kind not in ("image/jpeg", "image/png", "image/webp", "image/gif"):
        raise ValueError("that isn't a picture")
    return body, kind
