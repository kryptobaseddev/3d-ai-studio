"""Search the model sites and bring a model in, with its creator and licence."""
from __future__ import annotations

from urllib.parse import unquote

from ...find import api, inbox, sites, thingiverse
from ..web import Feature, Request, Response


def _place(req: Request) -> api.Place:
    return api.Place(req.app.out, req.app.downloads)


def _search(req: Request) -> dict:
    q = req.query.get("q", "")
    if sites.looks_like_link(q):
        return {"link": api.show(q)}
    return api.search(q, int(req.query.get("page") or 1), req.query.get("sort") or "relevant")


def _picture(req: Request) -> Response:
    """Pictures come through here, so the other site never sees who is looking."""
    if u := req.query.get("u"):
        body, kind = thingiverse.picture(u)
    else:
        p = _place(req)
        body, kind = inbox.picture(inbox.locate(req.query.get("where", ""), req.query.get("file", ""), p.downloads, p.added)), "image/png"
    return Response(body, kind, headers={"Cache-Control": "private, max-age=86400"})


def _use(req: Request) -> dict:
    d = req.json()
    return api.use(_place(req), d.get("where", ""), d.get("file", ""), d.get("inside"))


FEATURE = Feature("find", {
    "GET /api/find": lambda r: api.status(),
    "GET /api/find/search": _search,
    "GET /api/find/licences": lambda r: {"licences": thingiverse.licences_for([i for i in r.query.get("ids", "").split(",") if i])},
    "GET /api/find/model": lambda r: thingiverse.model(r.query.get("id", "")),
    "GET /api/find/downloads": lambda r: inbox.recent(r.app.downloads),
    "GET /api/find/picture": _picture,
    "GET /api/find/source": lambda r: {"source": _place(r).source(r.query.get("upload", ""))},
    "POST /api/find/add": lambda r: api.add(_place(r), unquote(r.headers.get("X-File-Name") or ""), r.body),
    "POST /api/find/use": _use,
    "POST /api/find/fetch": lambda r: api.fetch(_place(r), r.json()["model"], r.json()["file"]),
    "POST /api/find/connect": lambda r: api.connect(r.json().get("token", "")),
})
