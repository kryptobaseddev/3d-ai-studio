"""Templates: ready-made designs people fill in, ship, make, share and tidy up.

Three kinds look the same to everyone who uses them:
- built in: the Python tools in studio3d/tools
- shipped: folders in templates/shipped, data only
- mine: folders in the config folder, made here or brought in from a file, data only. The first account's are shared with
  everyone; anyone else keeps their own beside their prints (app/people.py)

A data template is template.json, a picture and sometimes files. It is either saved choices for
another template (``base`` and ``values``) or a ``recipe`` of shapes. None of it is ever run as code.

The one exception stays on this computer: a model built in the chat here may be kept with its ``script``, which
runs in the sandbox like it did in the chat. Such a template is never put in a shared file and never accepted from one.
"""
from __future__ import annotations

import contextlib
import functools
import io
import json
import os
import re
import shutil
import tempfile
import threading
import time
import zipfile
from urllib.parse import urlparse

from ..profiles import config_dir
from ..spec import slugify

FORMAT = 1
END = ".template"                                   # a template file: a zip with one or more template folders
SHIPPED = os.path.join(os.path.dirname(__file__), "shipped")
MAX_FILE, MAX_ALL, MAX_IN_FILE = 60 << 20, 150 << 20, 200
_ID = re.compile(r"[a-z0-9]+(-[a-z0-9]+)*")
_FILE = re.compile(r"files/[a-z0-9][a-z0-9._-]{0,80}")
_write = threading.RLock()
SHAPE = "any_model"
WORDS = {"name": 60, "blurb": 160, "keywords": 300, "author": 60, "licence": 80}


def shared_dir() -> str:
    return os.path.join(config_dir(), "templates")


def mine_dir() -> str:
    from ..app.people import own_templates
    return own_templates.get() or shared_dir()


def _places() -> list[tuple[str, str]]:
    """Where templates are, the person's own first."""
    mine, shared = mine_dir(), shared_dir()
    return [(mine, "mine"), *([(shared, "shared")] if shared != mine else []), (SHIPPED, "shipped")]


def _reserved(tid: str) -> bool:
    from ..tools.core import TOOLS
    return tid in TOOLS or tid in ("manage", "new")


# ---------------------------------------------------------------- finding them

def folder(tid: str) -> tuple[str, str] | None:
    """(folder, "mine", "shared" or "shipped"), or None. The id can't lead anywhere else."""
    if not isinstance(tid, str) or not _ID.fullmatch(tid) or len(tid) > 60:
        return None
    for root, kind in _places():
        d = os.path.join(root, tid)
        if os.path.isfile(os.path.join(d, "template.json")):
            return d, kind
    return None


def tools() -> dict:
    """Every data template as a Tool, by id."""
    out = {}
    for root, _ in reversed(_places()):
        for tid in sorted(os.listdir(root)) if os.path.isdir(root) else ():
            if folder(tid) and (t := tool(tid)):
                out[tid] = t
    return out


def tool(tid: str):
    at = folder(tid)
    if not at:
        return None
    p = os.path.join(at[0], "template.json")
    try:
        return _tool(p, os.stat(p).st_mtime_ns)
    except (ValueError, OSError, KeyError, TypeError):   # a damaged one never takes the rest down
        return None


@functools.lru_cache(maxsize=2000)
def _tool(path: str, _changed: int):
    with open(path, encoding="utf-8") as f:
        return as_tool(json.load(f), os.path.dirname(path))


def as_tool(d: dict, where: str):
    """A template's data to the same Tool the built-in ones are."""
    from ..tools import core
    from . import recipe as R
    if "recipe" in d:
        params = [_param(p) for p in d.get("params", [])]
        fn, makes = lambda p: R.build(d["recipe"], dict(p)), "model"
        free = False
    elif "script" in d:
        params = [_param(p) for p in d.get("params", [])]
        fn, makes, free = lambda p: from_script(d["script"], dict(p)), "model", True
    else:
        base = core.get(d["base"])
        ask, values = d.get("ask"), d.get("values", {})
        params, saved = [], {}
        for q in base.params:
            v = values.get(q.name)
            new = {}
            if q.type in core.FILES and v:
                saved[q.name] = os.path.join(where, v)
                new = {"required": False, "help": "Leave empty to use the one saved in this template."}
            elif q.name in values:
                new = {"default": q.read(v), "required": q.required and v == ""}
            if ask is not None:
                new["advanced"] = q.name not in ask
            params.append(core.replace(q, **new, filled=True))

        def fn(p):
            return base.fn(core.Settings({**p, **{k: v for k, v in saved.items() if not p.get(k)}}))
        makes, free = base.makes, base.free
    return core.Tool(d["id"], d["name"], d["group"], d.get("blurb", ""), params, fn, d.get("keywords", ""), (), makes, free)


def from_script(script: str, values: dict):
    """A chat's script, run in the sandbox, to a Build."""
    from ..sandbox import run_script_text
    from ..tools import core, shapes
    try:
        mesh = run_script_text(script, timeout=90, cpu_seconds=80, params=values)
    except RuntimeError as e:
        raise ValueError("those settings don't work together: " + str(e).strip().splitlines()[-1][:200]) from None
    pieces = [m for m in mesh.split(only_watertight=False)] or [mesh]
    return core.Build([core.Part("model", shapes.solid_from(mesh.vertices, mesh.faces))],
                      [f"Has {len(pieces)} separate pieces, laid out as they were designed."] if len(pieces) > 1 else [])


def _param(d: dict):
    from ..tools import core
    from .recipe import RecipeError
    if not isinstance(d, dict) or not re.fullmatch(r"[a-z][a-z0-9_]{0,30}", str(d.get("name"))):
        raise RecipeError("each setting needs a short lowercase name")
    allowed = {"name", "type", "label", "default", "min", "max", "step", "unit", "choices", "help", "required", "advanced", "show_if"}
    if set(d) - allowed:
        raise RecipeError(f"a setting has no {', '.join(sorted(set(d) - allowed))[:60]}")
    if d.get("type") not in ("number", "integer", "text", "bool", "choice", "color"):
        raise RecipeError("a setting is a number, integer, text, bool, choice or color")
    d = {"label": d["name"].replace("_", " ").capitalize(), **d}
    if not isinstance(d["label"], str) or any(not isinstance(d.get(k, ""), str) for k in ("unit", "help")):
        raise RecipeError(f"{d['name']}: labels are words")
    d["label"], num = d["label"][:60], lambda v: isinstance(v, (int, float)) and not isinstance(v, bool)
    if d["type"] in ("number", "integer") and not (num(d.get("min")) and num(d.get("max")) and num(d.get("default")) and d["min"] <= d["default"] <= d["max"]):
        raise RecipeError(f"{d['name']} needs min, max and a default between them")
    if d["type"] == "choice":
        c = d.get("choices")
        if not isinstance(c, list) or not 1 < len(c) <= 40:
            raise RecipeError(f"{d['name']} needs 2 to 40 choices")
        d["choices"] = [x if isinstance(x, dict) else {"value": str(x), "label": str(x).replace("_", " ").capitalize()} for x in c]
        if any(set(x) != {"value", "label"} or not all(isinstance(v, str) for v in x.values()) for x in d["choices"]):
            raise RecipeError(f"{d['name']}: a choice has a value and a label")
    show = d.get("show_if")
    if show is not None and not (isinstance(show, dict) and all(isinstance(v, list) for v in show.values())):
        raise RecipeError(f"{d['name']}: show_if names a setting and a list of values")
    if d["type"] == "text":
        d["max"] = min(int(d["max"]), 200) if num(d.get("max")) else 60
        d["default"] = str(d.get("default", ""))[:200]
    p = core.Param(**{k: v for k, v in d.items() if k != "min" or d["type"] != "text"}, filled=True)
    if p.default is not None and p.type != "text":
        p.default = p.read(p.default)
    return p


# ---------------------------------------------------------------- checking one

def check(d: dict, where: str, own: bool = False) -> tuple[dict, object, object]:
    """Tidy a template and prove that it works: every word, sum and shape is read and one design is made.

    Returns the clean data, its Tool and the Build. Raises a sentence for the person if anything is off.
    Only ``own``, for models built here, may hold a script.
    """
    from ..tools import core
    from . import recipe as R
    if not isinstance(d, dict) or d.get("format") != FORMAT:
        raise ValueError("that template was made for a different version of this app")
    c = {"format": FORMAT, "id": d.get("id") if _ID.fullmatch(str(d.get("id"))) else slugify(str(d.get("name", "")))[:50]}
    for k, most in WORDS.items():
        v = d.get(k, "")
        if not isinstance(v, str):
            raise ValueError(f"the template's {k} must be words")
        if v := re.sub(r"\s+", " ", v).strip()[:most]:
            c[k] = v
    if not c.get("name"):
        raise ValueError("give the template a name")
    c["group"] = d.get("group") if d.get("group") in core.GROUPS else "home"
    link = d.get("source")
    if isinstance(link, str) and len(link) < 500 and urlparse(link).scheme == "https":
        c["source"] = link
    if "script" in d and not own:
        raise ValueError("that template runs a script, and this app never takes those from a file")
    if sum(k in d for k in ("recipe", "base", "script")) != 1:
        raise ValueError("a template needs either a recipe or a base")
    if "base" not in d:
        if not isinstance(d.get("params", []), list) or len(d.get("params", [])) > 40:
            raise ValueError("a template has at most 40 settings")
        key = "recipe" if "recipe" in d else "script"
        c.update(params=d.get("params", []), **{key: d[key]})
        names = [p.get("name") for p in c["params"] if isinstance(p, dict)]
        if len(set(names)) != len(names):
            raise ValueError("two settings have the same name")
    else:
        base = core.TOOLS.get(d["base"]) if isinstance(d["base"], str) else None
        if not base:
            raise ValueError("that template needs a design this app doesn't have; update the app and try again")
        known, values = {p.name: p for p in base.params}, d.get("values", {})
        if not isinstance(values, dict):
            raise ValueError("the template's values are damaged")
        c.update(base=base.id, values={})
        for k, v in values.items():
            if k not in known or v is None:
                continue
            if known[k].type in core.FILES:
                if not v:
                    continue
                if not isinstance(v, str) or not _FILE.fullmatch(v) or not v.endswith(core.FILES[known[k].type]) or not os.path.isfile(os.path.join(where, v)):
                    raise ValueError(f"a file is missing from the template ({known[k].label})")
                c["values"][k] = v
            else:
                known[k].read(v)
                c["values"][k] = v
        ask = d.get("ask")
        if isinstance(ask, list):
            c["ask"] = [k for k in known if k in ask]
    if len(json.dumps(c)) > 256_000:
        raise ValueError("that template is too long")
    try:
        t = as_tool(c, where)
        by = {p.name: p for p in t.params}
        for p in t.params:
            if set(p.show_if or {}) - set(by):
                raise R.RecipeError(f"{p.label} depends on a setting that isn't there")
        # an empty required box would stop the test design, so try it with a word in it
        need = {p.name: "Abc" for p in t.params if p.required and p.type == "text" and not p.default}
        vals = {p.name: p.read(need.get(p.name)) for p in t.params if not (p.type in core.FILES)}
        vals.update({p.name: None for p in t.params if p.type in core.FILES})
        if not any(p.required and p.type in core.FILES for p in t.params):
            b = t.fn(core.Settings(vals))
            if t.makes == "model":
                b.parts = [x for x in b.parts if not x.solid.is_empty()]
                if not b.parts:
                    raise ValueError("that template makes nothing with its usual settings")
                core.lay_out(b.parts)
        else:
            b = None
    except ValueError:
        raise
    except (TypeError, KeyError, AttributeError, IndexError, RecursionError, RuntimeError) as e:
        raise ValueError(f"that template is damaged ({type(e).__name__})") from None
    return c, t, b


# ---------------------------------------------------------------- keeping them

@contextlib.contextmanager
def _draft():
    os.makedirs(mine_dir(), exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".new-", dir=mine_dir()) as d:
        yield d


def _free_id(want: str) -> str:
    want = (want if _ID.fullmatch(want or "") else slugify(want or "")[:50].strip("-")) or "template"
    want = re.sub(r"[^a-z0-9]+", "-", want).strip("-") or "template"
    tid, n = want, 2
    while _reserved(tid) or folder(tid) or os.path.exists(os.path.join(mine_dir(), tid)):
        tid, n = f"{want}-{n}", n + 1
    return tid


def _settle(draft: str, d: dict, tool_, build, tid: str) -> str:
    """Move a checked draft into place in one step."""
    d["id"] = tid
    d.setdefault("made", int(time.time()))
    pic = os.path.join(draft, "picture.webp")
    if not os.path.isfile(pic) and build is not None and hasattr(build, "parts"):
        from ..tools import export, shapes
        try:
            shot = os.path.join(draft, "shot.png")
            export.picture([(shapes.to_trimesh(x.solid), x) for x in build.parts], shot, 640)
            small_picture(shot, pic)
            os.remove(shot)
        except (ValueError, OSError, MemoryError):
            pass
    with open(os.path.join(draft, "template.json"), "w", encoding="utf-8") as f:
        json.dump(d, f, indent=1, ensure_ascii=False)
    home = os.path.join(mine_dir(), tid)
    with _write:
        old = draft + "-old"
        if os.path.isdir(home):
            os.rename(home, old)
        shutil.copytree(draft, home)
        shutil.rmtree(old, ignore_errors=True)
    return tid


def small_picture(src, dst: str) -> None:
    """Any picture to the 320 x 240 one the screens show. Redrawn, so nothing but the picture survives."""
    import numpy as np
    from PIL import Image
    im = Image.open(src)
    if im.width * im.height > 40_000_000:
        raise ValueError("that picture is too big")
    im = im.convert("RGBA")
    a = np.asarray(im).astype(int)
    paper = (abs(a[..., :3] - 246).sum(2) <= 12) | (a[..., 3] < 8)      # the flat gray behind our own previews
    if paper[0, 0] and not paper.all():
        ys, xs = np.where(~paper)
        im.putalpha(Image.fromarray(np.where(paper, 0, a[..., 3]).astype("uint8")))
        im = im.crop((int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1))
    im.thumbnail((290, 210), Image.LANCZOS)
    o = Image.new("RGBA", (320, 240), (0, 0, 0, 0))
    o.paste(im, ((320 - im.width) // 2, (240 - im.height) // 2))
    o.save(dst, "WEBP", quality=80)


def picture(tid: str) -> str | None:
    at = folder(tid)
    p = os.path.join(at[0], "picture.webp") if at else ""
    return p if os.path.isfile(p) else None


def save(name: str, base: str | None = None, values: dict | None = None, ask: list | None = None, recipe: dict | None = None,
         params: list | None = None, group: str | None = None, blurb: str = "", keywords: str = "", change: str | None = None,
         source: str | None = None, script: str | None = None) -> dict:
    """Keep a design as a template of your own. ``values`` may hold file paths; the files are copied in.

    ``change`` is one of your own templates to replace.
    """
    from ..tools import core
    if change and (folder(change) or ("", ""))[1] != "mine":
        raise ValueError("only your own templates can be changed; save it as a new one")
    with _draft() as draft:
        d = {"format": FORMAT, "name": name, "blurb": blurb, "keywords": keywords, "source": source}
        if recipe is not None:
            d.update(params=params or [], recipe=recipe, group=group)
        elif script is not None:
            d.update(params=params or [], script=script, group=group)
        else:
            t = core.get(str(base))
            values = dict(values or {})
            if t.id not in core.TOOLS:                         # a template of a template: go back to the first one
                at = folder(t.id)
                with open(os.path.join(at[0], "template.json"), encoding="utf-8") as f:
                    first = json.load(f)
                if "base" not in first:
                    ps = [{**p, **({"default": values[p["name"]]} if values.get(p["name"]) is not None else {}),
                           **({"advanced": p["name"] not in ask} if ask is not None else {})} for p in first["params"]]
                    d.update({k: first[k] for k in ("recipe", "script") if k in first}, params=ps, group=group or t.group)
                else:
                    for k, v in first["values"].items():
                        p = next(q for q in t.params if q.name == k)
                        if not values.get(k) and p.type in core.FILES:
                            values[k] = os.path.join(at[0], v)
                    t = core.TOOLS[first["base"]]
            if "params" not in d:
                kept = {}
                for p in t.params:
                    v = values.get(p.name)
                    if p.type in core.FILES and v:
                        src = p.read(v)
                        end = os.path.splitext(src)[1].lower()
                        os.makedirs(os.path.join(draft, "files"), exist_ok=True)
                        kept[p.name] = f"files/{p.name}{end}"
                        shutil.copyfile(src, os.path.join(draft, kept[p.name]))
                    elif v is not None:
                        kept[p.name] = v
                d.update(base=t.id, values=kept, ask=ask, group=group or t.group)
        d, t, b = check(d, draft, own=True)
        tid = _settle(draft, d, t, b, change or _free_id(d["name"]))
    return details(tid)


def is_shape(tid: str) -> bool:
    """A finished 3D file kept as a template: it can be resized, but it has no settings of its own."""
    if tid == SHAPE:
        return True
    at = folder(tid)
    if not at:
        return False
    with open(os.path.join(at[0], "template.json"), encoding="utf-8") as f:
        return json.load(f).get("base") == SHAPE


def details(tid: str) -> dict:
    """What the manage screen and agents see."""
    at = folder(tid)
    if not at:
        raise ValueError(f"there is no template called {tid!r}")
    with open(os.path.join(at[0], "template.json"), encoding="utf-8") as f:
        d = json.load(f)
    return {"id": tid, "kind": at[1], "recipe": "recipe" in d, "shareable": "script" not in d,
            **{k: d.get(k, "") for k in ("name", "blurb", "group", "keywords", "author", "licence", "source")},
            "settings": len(d.get("params", [])) or len(d.get("ask") or [])}


def edit(tid: str, ask: list | None = None, **new) -> dict:
    """Change the words on one of your own, or (``ask``) which settings show at the top."""
    from ..tools.core import GROUPS
    at = folder(tid)
    if not at or at[1] != "mine":
        raise ValueError("only your own templates can be changed")
    p = os.path.join(at[0], "template.json")
    with _write:
        with open(p, encoding="utf-8") as f:
            d = json.load(f)
        for k in ("name", "blurb", "keywords"):
            if new.get(k) is not None:
                d[k] = re.sub(r"\s+", " ", str(new[k])).strip()[:WORDS[k]]
        if not d["name"]:
            raise ValueError("give the template a name")
        if new.get("group") in GROUPS:
            d["group"] = new["group"]
        if ask is not None and "base" in d:
            d["ask"] = [q.name for q in tool(tid).params if q.name in ask]
        elif ask is not None:
            d["params"] = [{**q, "advanced": q["name"] not in ask} for q in d.get("params", [])]
        with open(p + ".new", "w", encoding="utf-8") as f:
            json.dump(d, f, indent=1, ensure_ascii=False)
        os.replace(p + ".new", p)
    return details(tid)


def delete(tid: str) -> None:
    at = folder(tid)
    if not at or at[1] != "mine":
        raise ValueError("only your own templates can be deleted; hide this one instead")
    with _write:
        shutil.rmtree(at[0])
        mark(tid, star=False, hide=False)


# ---------------------------------------------------------------- stars and hidden ones

def marks() -> dict:
    try:
        with open(os.path.join(mine_dir(), "marks.json"), encoding="utf-8") as f:
            d = json.load(f)
        return {k: [x for x in d.get(k, []) if isinstance(x, str)] for k in ("star", "hide")}
    except (OSError, ValueError, AttributeError):
        return {"star": [], "hide": []}


def mark(tid: str, **want: bool) -> dict:
    with _write:
        m = marks()
        for k, on in want.items():
            if on is not None and k in m:
                m[k] = [x for x in m[k] if x != tid] + ([tid] if on else [])
        os.makedirs(mine_dir(), exist_ok=True)
        p = os.path.join(mine_dir(), "marks.json")
        with open(p + ".new", "w", encoding="utf-8") as f:
            json.dump(m, f)
        os.replace(p + ".new", p)
    return m


# ---------------------------------------------------------------- sharing

def share(ids: list[str], all_mine: bool = False) -> tuple[str, bytes]:
    """One file with one or more of the data templates in it. ``all_mine`` leaves out the ones that can't be shared."""
    from ..tools import core
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for tid in dict.fromkeys(ids):
            at = folder(tid)
            if not at:
                raise ValueError(f"there is no template called {tid!r}" if tid not in core.every() else "built-in templates come with every copy of the app; save one as your own to share it")
            if not details(tid)["shareable"]:
                if all_mine:
                    continue
                raise ValueError("a template made from a chat model only works in this app. Share its STL, or ask Bambuly to write it as a recipe")
            for base, dirs, names in os.walk(at[0]):
                for n in sorted(names):
                    p = os.path.join(base, n)
                    rel = os.path.relpath(p, at[0]).replace(os.sep, "/")
                    if rel in ("template.json", "picture.webp") or _FILE.fullmatch(rel):
                        z.write(p, f"{tid}/{rel}")
        if ids and not z.namelist():
            raise ValueError("none of your templates can be shared as a file: they were made from chat models, which only work in this app")
    if not ids:
        raise ValueError("pick a template to share")
    return (ids[0] if len(ids) == 1 else "templates") + END, buf.getvalue()


def bring_in(body: bytes) -> dict:
    """Take templates out of a file somebody made. Only known names, kinds and sizes get past."""
    from ..tools.core import FILES
    ends = tuple(e for v in FILES.values() for e in v)
    try:
        z = zipfile.ZipFile(io.BytesIO(body))
        entries = [i for i in z.infolist() if not i.is_dir()]
    except (zipfile.BadZipFile, ValueError, OSError):
        raise ValueError("that isn't a template file") from None
    if len(entries) > 2000:
        raise ValueError("that file holds too many things")
    found: dict[str, dict] = {}
    for i in entries:
        m = re.fullmatch(r"(?:([^/\\]{1,80})/)?(template\.json|picture\.(?:webp|png|jpe?g)|files/[a-z0-9][a-z0-9._-]{0,80})", i.filename)
        if m:                                       # everything else in the zip is ignored, whatever its name
            found.setdefault(m[1] or "", {})[m[2]] = i
    found = {k: v for k, v in found.items() if "template.json" in v}
    if not found:
        raise ValueError("there is no template in that file")
    if len(found) > MAX_IN_FILE:
        raise ValueError(f"that file has more than {MAX_IN_FILE} templates")
    left = [MAX_ALL]

    def read(i, most) -> bytes:
        most = min(most, left[0])
        try:
            with z.open(i) as f:
                data = f.read(most + 1)            # never trust the size the zip claims
        except (RuntimeError, NotImplementedError, zipfile.BadZipFile, OSError, EOFError, ValueError):
            raise ValueError("that template file is damaged") from None
        except Exception as e:                      # zlib.error and friends
            raise ValueError("that template file is damaged") from e
        if len(data) > most:
            raise ValueError("something in that template file is too big")
        left[0] -= len(data)
        return data

    added, failed = [], []
    for key, files in found.items():
        name = key or "template"
        try:
            with _draft() as draft:
                try:
                    d = json.loads(read(files["template.json"], 256_000))
                except (UnicodeDecodeError, json.JSONDecodeError, RecursionError):
                    raise ValueError("its template.json can't be read") from None
                if isinstance(d, dict) and isinstance(d.get("name"), str):
                    name = d["name"][:60]
                for n, i in files.items():
                    if n.startswith("files/") and n.endswith(ends):
                        os.makedirs(os.path.join(draft, "files"), exist_ok=True)
                        with open(os.path.join(draft, n), "wb") as f:
                            f.write(read(i, MAX_FILE))
                pic = next((i for n, i in files.items() if n.startswith("picture.")), None)
                if pic:
                    try:
                        small_picture(io.BytesIO(read(pic, 8 << 20)), os.path.join(draft, "picture.webp"))
                    except Exception:               # a bad picture is only a missing picture
                        pass
                d, t, b = check(d, draft)
                used = {v for v in d.get("values", {}).values() if isinstance(v, str)}
                for n in os.listdir(os.path.join(draft, "files")) if os.path.isdir(os.path.join(draft, "files")) else ():
                    if f"files/{n}" not in used:
                        os.remove(os.path.join(draft, "files", n))
                added.append(details(_settle(draft, d, t, b, _free_id(d["id"]))))
        except ValueError as e:
            failed.append({"name": name, "why": str(e)})
    if not added:
        raise ValueError(failed[0]["why"])
    return {"added": added, "failed": failed}


def from_model(path: str, name: str, source: str | None = None) -> dict:
    """An STL or 3MF as a template that asks only for the size and how many."""
    return save(name, base=SHAPE, values={"model": path}, ask=["tall", "copies"], source=source)
