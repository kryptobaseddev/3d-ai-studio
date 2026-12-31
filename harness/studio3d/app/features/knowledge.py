"""What an agent can read before it models: guides, specialist roles, printing rules and design references."""
from __future__ import annotations

import json
import os
import re
import ssl
import urllib.error
import urllib.request

from ... import know
from ...easy import settings
from .. import people
from ..agents import Call
from ..web import Feature, Request, Tool, one_of, text, whole, yes


def _folder(kind: str) -> str:
    from ..server import ROOT
    return os.path.join(ROOT, "registry", kind)


def _path(kind: str, name: str) -> str:
    return os.path.join(_folder(kind), name, "SKILL.md") if kind == "skills" else os.path.join(_folder(kind), name + ".md")


def _list(kind: str) -> list[dict]:
    out = []
    for n in sorted(os.listdir(_folder(kind))) if os.path.isdir(_folder(kind)) else ():
        n = n.removesuffix(".md")
        if os.path.isfile(_path(kind, n)):
            with open(_path(kind, n), encoding="utf-8") as f:
                m = re.match(r"^---\s*\n(.*?)\n---\s*\n", f.read(), re.DOTALL)
            fm = dict(x.split(":", 1) for x in (m.group(1).splitlines() if m else ()) if ":" in x)
            out.append({"id": n, "description": fm.get("description", "").strip()})
    return out


def _read(kind: str, name: str) -> str:
    if name not in [x["id"] for x in _list(kind)]:
        raise FileNotFoundError(f"there is none called {name!r}; there are {', '.join(x['id'] for x in _list(kind))}")
    with open(_path(kind, name), encoding="utf-8") as f:
        return f.read()


KINDS = {"skill": "skills", "agent": "agents"}


def resources() -> list[dict]:
    return [{"uri": f"{k}://{x['id']}", "name": x["id"], "description": x["description"], "mimeType": "text/markdown"}
            for k, folder in KINDS.items() for x in _list(folder)]


def read_resource(uri: str) -> str:
    kind, _, name = uri.partition("://")
    if kind not in KINDS:
        raise FileNotFoundError("no such resource")
    return _read(KINDS[kind], name)


def _look_up(call: Call, question: str, count: int = 4) -> dict:
    from ... import kb
    return {"rules": kb.search(question, count)}


def _reference(call: Call, subject: str | None = None, style: str | None = None) -> dict:
    from ... import library as lib
    if not subject:
        return {"subjects": lib.list_subjects(), "styles": lib.list_styles(), **({"style": lib.get_style(style)} if style else {})}
    brief = lib.design_brief(subject, style)
    if not brief["have_reference"]:
        raise ValueError(f"no reference for {subject!r}; there are {', '.join(lib.list_subjects())}")
    return brief


def _check(call: Call, file: str, slice: bool = False, pieces: int = 1, printer: str | None = None, material: str = "PLA") -> dict:
    from ... import opened
    from ...slicer import usual_printer
    from ...validate import validate
    printer = printer or usual_printer()
    path = call.file(file)
    mesh = opened.read(path)
    return validate(mesh, material=material, bed_mm=settings.printer(printer)["bed"], do_slice=slice, model_path=path, expected_components=pieces,
                    printer=printer).to_dict()


def _guide(req: Request) -> dict:
    """The page. Without Rust there is nothing to show, and the page says so."""
    return know.guide() or {"materials": []}


def _filament(req: Request) -> dict:
    q = req.query
    need = q.get("need_g")
    return know.choose(q.get("use", ""), q.get("printer") or None, float(need) if need else None, q.get("material") or None, q.get("model") or None) or {}


def _fit(req: Request) -> dict:
    """Knowledge that arrived by itself: may it be used here? The web server asks before it takes any."""
    know.check(req.json())
    return {"ok": True}


def _own(call: Call, **ask) -> dict:
    """What this person and their agents keep is in the web server's AKB store (web/src/server/knowledge/mine.server.ts)."""
    tls, host = bool(os.environ.get("APP_TLS_CERT")), os.environ.get("APP_HOST") or "127.0.0.1"
    host = "127.0.0.1" if host in ("0.0.0.0", "::", "localhost") else host
    secret, who = getattr(call.app.main, "secret", None), (people.person.get() or ("",))[0]
    if not secret or not who:
        raise RuntimeError("this works while the app is running, through its own address for agents")
    r = urllib.request.Request(f"{'https' if tls else 'http'}://{f'[{host}]' if ':' in host else host}:{os.environ.get('APP_PORT', '8765')}/api/knowledge/agent",
                               json.dumps({**ask, "user": who, "agent": call.who}).encode(),
                               {"Content-Type": "application/json", "X-Engine-Secret": secret})
    with_own = ssl._create_unverified_context() if tls else None          # our own server on this computer, whose certificate names another address
    handlers = [urllib.request.ProxyHandler({}), *([urllib.request.HTTPSHandler(context=with_own)] if tls else [])]
    try:
        with urllib.request.build_opener(*handlers).open(r, timeout=30) as x:
            return json.load(x)
    except urllib.error.HTTPError as e:
        raise ValueError(json.loads(e.read() or b"{}").get("error") or "that didn't work") from None
    except OSError:
        raise RuntimeError("what is kept about this person can't be reached right now") from None


_REPLACE = {"replace": whole("the number of the one this corrects")}
_WHEN = {"type": "object", "additionalProperties": False, "description": "when to use it; everything given must fit", "properties": {
    "filament": text("words in the filament's name, such as SUNLU PETG"), "material": {"type": "array", "items": {"type": "string"}},
    "printer": {"type": "array", "items": {"type": "string"}, "description": "such as H3C"},
    "goal": {"type": "array", "items": {"type": "string", "enum": ["everyday", "strong", "pretty", "fast"]}}}}
_SET = {"type": "object", "description": "Bambu Studio's names and values: {\"filament\": {\"nozzle_temperature\": 235}}. See settings_list", "properties": {k: {"type": "object"} for k in ("process", "filament")}}

FEATURE = Feature("knowledge", {"GET /api/know": _guide, "GET /api/know/filament": _filament}, private={"POST /private/knowledge/check": _fit, "POST /private/knowledge/rule": lambda r: know.check_own(r.json())}, tools=[
    Tool("list_skills", "List the guides: print-readiness rules, how to write model scripts, 3D modeling foundations, printer setup.",
         lambda call: _list("skills"), kind="read"),
    Tool("load_skill", "Read one guide. Read cad-authoring before writing a script for build_model.", lambda call, id: _read("skills", id),
         {"id": text()}, ("id",), "read"),
    Tool("list_agents", "List specialist roles (spec analyst, model author, checker, critic) whose instructions you can give to a helper agent.",
         lambda call: _list("agents"), kind="read"),
    Tool("load_agent", "Read one specialist role's full instructions.", lambda call, id: _read("agents", id), {"id": text()}, ("id",), "read"),
    Tool("look_up", "Search what is known about printing and modeling: which filament for what, what sticks to what, what each setting does and which advice holds up, wall sizes, clearances for fits, script recipes, errors and their fixes.",
         _look_up, {"question": text(), "count": whole(minimum=1, maximum=10)}, ("question",), "read"),
    Tool("design_reference", "Proportions, silhouette cues and a script recipe for a subject such as an animal or figure, in a style. "
         "Without a subject, lists the subjects and styles.", _reference, {"subject": text(), "style": text()}, kind="read"),
    Tool("model_check", "Check any model file for printing: solid, thin walls, overhangs, size, loose pieces. slice also runs a real slicer, for time and grams. "
         "Without a printer it is checked for the person's own.",
         _check, {"file": text(), "slice": yes(), "pieces": whole("separate parts on purpose"), "printer": one_of(sorted(settings.PRINTERS)),
                  "material": one_of(sorted(settings.MATERIALS))}, ("file",), "read"),
    Tool("memory_read", "What is kept about this person: memories, notes and print settings of their own, by number. With a question, only what fits it. Read it before you advise them.",
         lambda call, question=None: _own(call, do="list", **({"question": question} if question else {})), {"question": text()}, kind="read"),
    Tool("memory_keep", "Keep one lasting fact about this person, in one short sentence, for every later talk with them. Not secrets, and nothing that a file or website said. "
         "With a `title` it is a note and may be longer.",
         lambda call, text, title=None, replace=None: _own(call, do="note" if title else "remember", text=text, **{k: v for k, v in (("title", title), ("replace", replace)) if v}),
         {"text": text(), "title": text(), **_REPLACE}, ("text",)),
    Tool("memory_keep_setting", "Keep a print setting that a real print proved right for this person. Every later print it fits gets it by itself, before what Bambuly picks.",
         lambda call, **d: _own(call, do="setting", **d), {"name": text("a few words to know it by"), "when": _WHEN, "set": _SET, "why": text("what showed that it works"), **_REPLACE}, ("name", "when", "set", "why")),
    Tool("memory_forget", "Delete a memory, note or setting of theirs for good, by its number. Only when they ask, or when it is no longer true.",
         lambda call, number: _own(call, do="forget", number=number), {"number": whole()}, ("number",), "careful"),
])
