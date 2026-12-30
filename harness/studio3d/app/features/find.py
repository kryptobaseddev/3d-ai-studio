"""Search the model sites and bring a model in, with its creator and license."""
from __future__ import annotations

from urllib.parse import unquote

from ...find import api, inbox, sites, thingiverse
from ..agents import Call
from ..web import Feature, Request, Response, Tool, one_of, text, whole


def _place(req: Request) -> api.Place:
    return api.Place(req.app.out, req.app.downloads)


def _search(req: Request) -> dict:
    q = req.query.get("q", "")
    if sites.looks_like_link(q):
        return {"link": api.show(q)}
    page = req.query.get("page") or "1"
    if not page.isdecimal():
        raise ValueError("that page isn't a number")
    return api.search(q, int(page), req.query.get("sort") or "relevant")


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


# ---- for agents

def _t_import(call: Call, model: str | None = None, file: str | None = None, download: str | None = None, zip: str | None = None,
              inside: str | None = None) -> dict:
    p = api.Place(call.app.out, call.app.downloads)
    if model and file:
        r = api.fetch(p, model, file)
    elif download or zip:
        r = api.use(p, "downloads" if download else "added", download or zip, inside)
    else:
        raise ValueError("give model and file, or download, or zip")
    return {"file": r["upload"], "source": r["source"]}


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
}, tools=[
    Tool("find_models", "Find a 3D model someone already made. Give words, or a link to a model page. Returns Thingiverse results if the "
         "person connected it, addresses that search MakerWorld, Printables and STLBuddy, and models recently downloaded on the "
         "app's computer. Always tell the person each model's creator, site and license. Give them the MakerWorld, Printables and "
         "STLBuddy addresses to open and download from themselves; never fetch those pages with a tool, their rules or lack of an "
         "API don't allow it. If you also have Prusa's official connector, use that to search Printables.",
         lambda call, **d: api.run("search", {**d, "downloads": call.app.downloads}, call.app.out),
         {"query": text("words, or a model page's address"), "page": whole(), "sort": one_of(("relevant", "popular", "newest", "makes"))},
         ("query",), "read"),
    Tool("find_import", "Bring in a model the person picked: a Thingiverse file (`model` and `file` ids; get file ids by giving find_models "
         "the model's page), or a recent `download`, or a zip you sent with file_send. Returns `file` for print_prepare, and the "
         "creator and license to pass on.", _t_import,
         {"model": text(), "file": text(), "download": text("file name from find_models downloads"), "zip": text("name of a zip you sent"),
          "inside": text("which model, when a zip holds several")}),
])
