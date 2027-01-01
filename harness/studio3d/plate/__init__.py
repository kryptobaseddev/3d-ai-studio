"""The build plate: what stands on it, where, how big and in which colors. A person edits it on screen and the agent through `change`.

A plate is plain data in <out>/_plates/<id>/plate.json. Shapes and paint are separate files that never change, named in it:
  objects: [{id, name, at: [x, y] of its middle, turn: [x, y, z, w], size: [x, y, z], parts: [{name, shape, color, paint}]}]
  colors:  [{color, material, filament, slot}], numbered from 1 in `parts[].color` and in paint
Plate coordinates are mm from the front left corner. Every object stands on the plate; how high that lifts it is worked out.
The same in Rust (rust/plate) is what runs: change both."""
from __future__ import annotations

import copy
import functools
import json
import math
import os
import re
import secrets
import tempfile
import threading
import time

import numpy as np

from .. import keep, origin, rust
from ..easy import about, printer as printers, settings
from ..spec import slugify
from . import core, files

GAP = 5.0                       # mm between objects when the app places them
MOST = 200                      # objects on one plate
MOST_COLORS = 16
PLAIN = "#ff6b35"
SIDES = {"top": (0, 0, 1), "bottom": (0, 0, -1), "front": (0, -1, 0), "back": (0, 1, 0), "left": (-1, 0, 0), "right": (1, 0, 0)}
# What `change` takes, written for an agent to read. The outside tools and the chat both show it.
OPS = """Each change is {"do": ..., ...}. `object` is an id or name from plate_get; leave it out when there is only one.
add {source, count}: source is print:JOB, design:NAME or file:UPLOAD
move {object, x, y}: its middle, in mm from the plate's front left corner
turn {object, axis: x|y|z, degrees}; lay {object, side: best|top|bottom|front|back|left|right}: that side goes down; mirror {object, axis}
size {object, percent | longest_mm | mm: [x, y, z] with null to keep one}
copy {object, count}; fill {object}: as many as fit; remove {object}; rename {object, name}; arrange {gap, more_plates: true}: with more_plates, what doesn't fit goes to new plates
color {object, part, color}: a whole part. paint {object, part, color, where}: where is {"all": true}, {"side": "top"}, {"from_mm": 2, "to_mm": 4} above the plate, or {"at": [x, y, z], "radius": 5}; color "none" takes paint off. gaps {object, part, mm2}: painted or bare spots smaller than that take the color around them
supports {object, part, mark: here|avoid|none, where}: where the slicer's supports go or never go; seam takes the same. settings {object, process: {key: value, or null for the usual}}: print settings for this model only, such as wall_loops or sparse_infill_density. layers {object, how: even|smooth|quick|both}: layer heights that follow the shape, thin on slopes (smooth), thick on straight walls (quick)
cut {object, axis, at, keep: both|low|high, joint: none|pegs|snap|dovetail}: `at` is mm from its low, left or front side. pegs are loose, snap pins click in, a dovetail slides together
split {object}: loose pieces become objects; join {objects: [...]}: they become parts of one
plate {}: one more empty plate for the same thing. send {objects: [...], to: "new" or a plate's number}: models move to another plate; `plates` lists them, and each is printed on its own
A color is a loaded slot [unit, slot], "#rrggbb", or its number on the plate."""
_ID = re.compile(r"[a-z0-9][a-z0-9-]{0,80}")
_KEY = re.compile(r"[a-z0-9]{6,40}")
_lock = threading.RLock()


# ---------------------------------------------------------------- keeping it

def _root(out: str) -> str:
    return os.path.join(out, "_plates")


def _at(out: str, id: str) -> str:
    if not _ID.fullmatch(id or ""):
        raise ValueError("unknown plate")
    return os.path.join(_root(out), id, "plate.json")


def file_of(out: str, key: str, end: str) -> str:
    """A shape (`mesh`) or paint (`paint`) file. Names come from browsers, so only plain ones pass."""
    if not _KEY.fullmatch(key or "") or end not in ("mesh", "paint"):
        raise ValueError("unknown shape")
    return os.path.join(_root(out), "_shapes", f"{key}.{end}")


def _raw(out: str, id: str) -> dict:
    try:
        with open(_at(out, id), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        raise FileNotFoundError("that plate is gone") from None


def _save(out: str, p: dict) -> dict:
    p["rev"] = p.get("rev", 0) + 1
    p["changed"] = time.time()
    path = _at(out, p["id"])
    os.makedirs(os.path.dirname(path), exist_ok=True)
    keep.write_json(path, p)
    return p


def _keep(out: str, key: str, end: str, write) -> str:
    path = file_of(out, key, end)
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        new = f"{path}.{secrets.token_hex(4)}"
        write(new)
        os.replace(new, path)
    return key


def _shape(out: str, v, f) -> str:
    import hashlib
    v, f = np.asarray(v, "<f4"), np.asarray(f, "<u4")
    key = hashlib.sha256(v.tobytes() + f.tobytes()).hexdigest()[:24]
    return _keep(out, key, "mesh", lambda p: core.write_mesh(p, v, f))


def keep_paint(out: str, text: str) -> str | None:
    import hashlib
    if not text:
        return None
    if not re.fullmatch(r"[0-9A-F*,]+", text):
        raise ValueError("that isn't paint")

    def write(p):
        with open(p, "w", encoding="ascii") as f:
            f.write(text)
    return _keep(out, hashlib.sha256(text.encode()).hexdigest()[:24], "paint", write)


def _paint(out: str, part: dict) -> str:
    if not part.get("paint"):
        return ""
    with open(file_of(out, part["paint"], "paint"), encoding="ascii") as f:
        return f.read()


@functools.lru_cache(maxsize=24)
def _load(path: str):
    v, f = core.read_mesh(path)
    v.setflags(write=False)
    return v, f


def _mesh(out: str, part: dict):
    return _load(file_of(out, part["shape"], "mesh"))


def every(out: str) -> list[dict]:
    found = []
    if os.path.isdir(_root(out)):
        for id in os.listdir(_root(out)):
            if _ID.fullmatch(id):
                try:
                    p = _raw(out, id)
                    found.append({"id": id, "name": p["name"], "printer": p["printer"]["model"], "objects": len(p["objects"]), "changed": p["changed"], "job": p.get("job")})
                except (OSError, ValueError, KeyError):
                    continue
    return sorted(found, key=lambda p: -p["changed"])


# ---------------------------------------------------------------- where things are

def _turn(q) -> np.ndarray:
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                     [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


def _quat(m: np.ndarray) -> list[float]:
    from scipy.spatial.transform import Rotation
    q = Rotation.from_matrix(m).as_quat()
    return [round(float(x), 9) for x in q]


def _corners(out: str, o: dict) -> np.ndarray:
    """All corners, sized and turned, before it is set down."""
    v = np.vstack([_mesh(out, p)[0] for p in o["parts"]])
    return (v * o["size"]) @ _turn(o["turn"]).T


def matrix(out: str, o: dict) -> np.ndarray:
    """3 rows of 4: plate from part, standing on the plate."""
    return np.column_stack([_turn(o["turn"]) * np.array(o["size"]), [*o["at"], -float(_corners(out, o)[:, 2].min())]])


def _box(out: str, o: dict):
    c = _corners(out, o)
    lo, hi = c.min(0), c.max(0)
    at = np.array([*o["at"], -lo[2]])
    return lo + at, hi + at


def _clashes(out: str, p: dict) -> list:
    if not p["objects"]:
        return []
    return core.ask("clashes", bed=p["printer"]["bed"][:2], items=_items(out, p["objects"]))


def _items(out: str, objects: list, free=()) -> list:
    """For arranging: the ones in `free` are described around their own middle, so equal ones are drawn once."""
    items = []
    for o in objects:
        loose = o["id"] in free
        m = matrix(out, {**o, "at": [0, 0]} if loose else o)
        items.append({"parts": [file_of(out, q["shape"], "mesh") for q in o["parts"]], "m": [float(x) for x in m.ravel()], "fixed": not loose})
    return items


def read(out: str, id: str) -> dict:
    """The plate for an agent: sizes and problems worked out."""
    p = _raw(out, id)
    objects = []
    for o in p["objects"]:
        lo, hi = _box(out, o)
        objects.append({"id": o["id"], "name": o["name"], "middle": [round(x, 1) for x in o["at"]], "size_mm": [round(float(x), 1) for x in hi - lo],
                        "from_mm": [round(float(x), 1) for x in lo], "to_mm": [round(float(x), 1) for x in hi],
                        "parts": [{"name": q["name"], "color": q["color"], "painted": bool(q.get("paint"))} for q in o["parts"]]})
    return {"id": id, "name": p["name"], "printer": p["printer"], "colors": [{"number": i + 1, **c} for i, c in enumerate(p["colors"])],
            "objects": objects, "problems": problems(out, p), "job": p.get("job"), "rev": p["rev"]}


def problems(out: str, p: dict) -> list[str]:
    name = lambda i: p["objects"][i]["name"]
    said = [f"{name(a)} hangs over the edge of the plate." if a == b else f"{name(a)} and {name(b)} are in each other's way." for a, b in _clashes(out, p)]
    high = p["printer"]["bed"][2]
    for o in p["objects"]:
        lo, hi = _box(out, o)
        if hi[2] > high:
            said.append(f"{o['name']} is {hi[2]:.0f} mm high, and the printer can do {high:.0f}.")
    return said


# ---------------------------------------------------------------- colors

def loaded(name: str | None) -> list[dict]:
    """The filament in the printer now, or nothing when it doesn't answer."""
    if not name:
        return []
    try:
        return [s for s in printers.summary(name)["filaments"] if s.get("loaded") and s.get("color")]
    except (RuntimeError, OSError, KeyError, ValueError):
        return []


def _rgb(c: str) -> np.ndarray:
    return np.array([int(c[i:i + 2], 16) for i in (1, 3, 5)], float)


def _hex(c) -> str | None:
    return str(c)[:7].lower() if re.match(r"#[0-9a-fA-F]{6}", str(c or "")) else None


def _from_slot(s: dict) -> dict:
    return {"color": _hex(s["color"]) or PLAIN, "material": (s.get("material") or "PLA").upper(), "filament": s.get("filament") or s.get("name"),
            "slot": [s["unit"], s["slot"]], "label": s.get("label")}


def _color(p: dict, want, have: list[dict], near: bool = False) -> int:
    """The number of a color on this plate, added if it is new. `want` is a number, a slot [unit, slot] or "#rrggbb".
    `near` takes a loaded filament that looks alike instead of a color nobody has."""
    if isinstance(want, int) and not isinstance(want, bool):
        if not 1 <= want <= len(p["colors"]):
            raise ValueError(f"there is no color {want} on this plate")
        return want
    if isinstance(want, (list, tuple)) and len(want) == 2:
        s = next((s for s in have if [s["unit"], s["slot"]] == list(want)), None)
        if not s:
            raise ValueError(f"nothing is loaded in slot {list(want)}")
        new = _from_slot(s)
    else:
        c = _hex(want)
        if not c:
            raise ValueError('a color is "#rrggbb", a loaded slot [unit, slot], or its number on the plate')
        same = next((i for i, x in enumerate(p["colors"]) if x["color"] == c), None)
        if same is not None:
            return same + 1
        away = lambda s: float(np.linalg.norm(_rgb(_hex(s["color"]) or "#000000") - _rgb(c)))
        best = min(have, key=away, default=None)
        if best and away(best) < (70 if near else 12):
            new = _from_slot(best)
        else:
            first = p["colors"][0] if p["colors"] else {}
            new = {"color": c, "material": first.get("material") or "PLA", "filament": None, "slot": None, "label": None}
    for i, x in enumerate(p["colors"]):
        if x["color"] == new["color"] and x["slot"] == new["slot"]:
            return i + 1
    if len(p["colors"]) >= MOST_COLORS:
        raise ValueError(f"a plate can have {MOST_COLORS} colors")
    p["colors"].append(new)
    return len(p["colors"])


# ---------------------------------------------------------------- starting and adding

def start(out: str, source: str | None = None, printer: str = "h3c", name: str | None = None) -> dict:
    """A new plate, with a model on it. A print that was made from a plate, or opened on one before, opens that plate again."""
    if source and source.startswith("print:"):
        was = _of_job(out, source[6:]) or _before(out, source)
        if was:
            return was
    saved = next((s for s in printers.list_printers() if printer in (s["name"], s["model"], s["model"].lower())), None)
    kind = settings.printer((saved or {}).get("model") or printer)
    p = {"id": "", "name": name or "", "printer": {"model": kind["tag"], "name": (saved or {}).get("name"), "bed": list(kind["bed"])}, "colors": [], "objects": [], "job": None, "from": source}
    with _lock:
        if source:
            _add(out, p, source, loaded(p["printer"]["name"]))
            if len(p["objects"]) > 1:                    # several pieces: call it after the whole, not after the first
                name = name or origin.locate(out, source)[2]
        p["name"] = files.tidy_name(name or (p["objects"][0]["name"] if p["objects"] else "")) or "New plate"
        p["id"] = f"{slugify(p['name'])[:50] or 'plate'}-{secrets.token_hex(3)}"
        return _save(out, p)


def _of_job(out: str, job: str) -> dict | None:
    try:
        with open(os.path.join(out, os.path.basename(job), "from-plate.json"), encoding="utf-8") as f:
            return _raw(out, json.load(f)["plate"])
    except (OSError, ValueError, KeyError):
        return None


def _before(out: str, source: str) -> dict | None:
    """The newest plate started from this print, unless the print was made again since."""
    try:
        made = os.path.getmtime(os.path.join(out, os.path.basename(source[6:]), "print.stl"))
    except OSError:
        return None
    for p in every(out):
        if p["changed"] > made and _raw(out, p["id"]).get("from") == source:
            return _raw(out, p["id"])
    return None


def shown(out: str, id: str) -> dict:
    """The plate for the page. A print that was deleted is no longer its print."""
    p = _raw(out, id)
    if p.get("job") and not os.path.isdir(os.path.join(out, p["job"])):
        p["job"] = None
    return p


def _objects(out: str, source: str) -> tuple[list[dict], str]:
    """What a source holds, in the colors it was made in when those are known."""
    made, path, name = origin.locate(out, source)
    beside = [os.path.join(os.path.dirname(path), n) for n in ("model.3mf", "color.3mf")] if os.path.basename(path) == "model.stl" else []
    job = os.path.join(out, source[6:]) if source.startswith("print:") else None
    if job:
        beside.append(os.path.join(job, "plate.3mf"))
        name = _job_name(job) or name
    colored = next((b for b in beside if os.path.isfile(b)), None)
    got = (files.read_3mf(colored, _job_colors(job)) if job and colored.endswith("plate.3mf") else files.read(colored)) if colored else files.of_design(made) or files.read(path)
    return got, name


def _job_colors(job: str) -> list[str] | None:
    """A print keeps its colors beside the file, not in it."""
    try:
        with open(os.path.join(job, "plan.json"), encoding="utf-8") as f:
            return [x["color"] for x in json.load(f)["asked"]["filaments"]]
    except (OSError, ValueError, KeyError, TypeError):
        return None


def _job_name(job: str) -> str | None:
    try:
        with open(os.path.join(job, "plan.json"), encoding="utf-8") as f:
            return about.read(job, json.load(f))["name"]
    except (OSError, ValueError, KeyError):
        return None


def _object(out: str, name: str, parts: list[dict], size=(1, 1, 1)) -> dict:
    """An object around its own middle. `parts` hold v, f, a color number, and paint text."""
    lo = np.min([q["v"].min(0) for q in parts], 0)
    hi = np.max([q["v"].max(0) for q in parts], 0)
    mid = (lo + hi) / 2
    return {"id": secrets.token_hex(4), "name": name, "at": [round(float(mid[0]), 3), round(float(mid[1]), 3)], "turn": [0, 0, 0, 1], "size": list(size),
            "parts": [{"name": q["name"], "shape": _shape(out, q["v"] - mid, q["f"]), "color": q["color"], "paint": keep_paint(out, q["paint"])} for q in parts]}


def _add(out: str, p: dict, source: str, have: list[dict]) -> list[dict]:
    got, name = _objects(out, source)
    if len(p["objects"]) + len(got) > MOST:
        raise ValueError(f"a plate can hold {MOST} objects")
    new = []
    for i, g in enumerate(got):
        parts = []
        for q in g["parts"]:
            if q["color"]:
                number = _color(p, q["color"], have, near=True)
            elif p["colors"]:
                number = 1
            else:
                number = _color(p, [have[0]["unit"], have[0]["slot"]] if have else PLAIN, have)
            paint = q["paint"]
            if paint:                                 # numbered by that file's filaments; here by this plate's
                pal = g.get("palette") or []
                used = [n for n, a in enumerate(core.ask("paint", mesh=_temp_mesh(q), paint=paint, scale=[1, 1, 1], steps=[])["areas"]) if n and a > 0]
                to = list(range(256))
                for n in used:
                    to[n] = _color(p, pal[n - 1], have, near=True) if n <= len(pal) and _hex(pal[n - 1]) else number
                paint = core.ask("paint", mesh=_temp_mesh(q), paint=paint, scale=[1, 1, 1], steps=[["swap", to]])["paint"]
            elif any(q.get("shown") or ()):           # one color for each triangle, the way other programs write it
                nums = [(_color(p, c, have, near=True) if c and _hex(c) != _hex(q["color"]) else 0) for c in q["shown"]]
                paint = core.short([_code(n) for n in nums])
            parts.append({**q, "color": number, "paint": paint})
        n = files.tidy_name(g["name"]) or files.tidy_name(name) or "Model"
        new.append(_object(out, n if len(got) == 1 or g["name"] else f"{n} {i + 1}", parts))
    lo, hi = np.min([_box(out, o)[0] for o in new], 0), np.max([_box(out, o)[1] for o in new], 0)
    move = np.array(p["printer"]["bed"][:2]) / 2 - (lo[:2] + hi[:2]) / 2
    for o in new:
        o["at"] = [round(o["at"][k] + float(move[k]), 3) for k in (0, 1)]
    before = len(p["objects"])
    p["objects"] += new
    if _clashes(out, p):                              # laid out for another plate, or something stands there
        _arrange(out, p, {o["id"] for o in (p["objects"] if not before else new)})
    return new


def _code(n: int) -> str:
    return "" if not n else "48"[n - 1] if n < 3 else f"{n - 3:X}C"


_tmp = tempfile.TemporaryDirectory(prefix="plate-")


def _temp_mesh(q: dict, v=None) -> str:
    path = os.path.join(_tmp.name, secrets.token_hex(6) + ".mesh")
    core.write_mesh(path, q["v"] if v is None else v, q["f"])
    return path


# ---------------------------------------------------------------- changing it

def change(out: str, id: str, ops: list[dict], rev: int | None = None) -> dict:
    """Do all of these, or none. Returns the whole plate."""
    if not isinstance(ops, list) or not 0 < len(ops) <= 100:
        raise ValueError("give from 1 to 100 changes")
    with _lock:
        p = _raw(out, id)
        if rev is not None and rev != p["rev"]:
            raise ValueError("the plate changed somewhere else in the meantime. Try that again")
        p = copy.deepcopy(p)
        have = None
        for op in ops:
            op = dict(op)
            do = _DO.get(op.pop("do", None))
            if not do:
                raise ValueError(f"a change needs \"do\", one of: {', '.join(_DO)}")
            if have is None:
                have = loaded(p["printer"]["name"])
            try:
                do(out, p, op, have)
            except KeyError as e:
                raise ValueError(f"that change needs {e.args[0]!r}") from None
            except TypeError:
                raise ValueError("a value in that change has the wrong form") from None
            if op:
                raise ValueError(f"that change doesn't take {', '.join(op)}")
        if len(p["objects"]) > MOST:
            raise ValueError(f"a plate can hold {MOST} objects")
        for name in os.listdir(_tmp.name):
            if name.endswith(".mesh"):
                os.remove(os.path.join(_tmp.name, name))
        return _save(out, p)


def put(out: str, id: str, rev: int, new: dict) -> dict:
    """What a person did on screen. The browser sends the whole plate back, so everything in it is checked."""
    with _lock:
        p = _raw(out, id)
        if rev != p["rev"]:
            raise ValueError("the plate changed somewhere else in the meantime")
        num = lambda v, lo, hi: _between(v, lo, hi)
        colors = []
        for c in new["colors"]:
            slot = c.get("slot")
            if not _hex(c["color"]):
                raise ValueError("unknown color")
            colors.append({"color": _hex(c["color"]), "material": str(c.get("material") or "PLA")[:20].upper(), "filament": (str(c["filament"])[:80] if c.get("filament") else None),
                           "slot": [int(slot[0]), int(slot[1])] if slot else None, "label": str(c["label"])[:40] if c.get("label") else None})
        if not colors and new["objects"] or len(colors) > MOST_COLORS or len(new["objects"]) > MOST:
            raise ValueError("too much for one plate")
        objects, ids = [], set()
        for o in new["objects"]:
            if not re.fullmatch(r"[a-z0-9]{4,20}", o["id"]) or o["id"] in ids:
                raise ValueError("unknown object")
            ids.add(o["id"])
            q = [num(x, -1, 1) for x in o["turn"]]
            if len(q) != 4 or abs(math.hypot(*q) - 1) > 1e-3 or len(o["at"]) != 2 or len(o["size"]) != 3 or not o["parts"]:
                raise ValueError("unknown place")
            size = [num(x, -1000, 1000) for x in o["size"]]
            if min(map(abs, size)) < 1e-4:
                raise ValueError("that is too small to print")
            parts = []
            for x in o["parts"]:
                if not os.path.isfile(file_of(out, x["shape"], "mesh")) or x.get("paint") and not os.path.isfile(file_of(out, x["paint"], "paint")):
                    raise ValueError("unknown shape")
                if type(x["color"]) is not int or not 1 <= x["color"] <= len(colors):
                    raise ValueError("unknown color")
                parts.append({"name": str(x.get("name") or "")[:60], "shape": x["shape"], "color": x["color"], "paint": x.get("paint") or None})
            upload = o.get("upload")
            objects.append({"id": o["id"], "name": str(o["name"])[:60] or "Model", "at": [num(x, -2000, 2000) for x in o["at"]], "turn": q, "size": size, "parts": parts,
                            **({"upload": os.path.basename(str(upload))} if upload else {}), **({"locked": True} if o.get("locked") else {})})
        p.update(colors=colors, objects=objects, name=files.tidy_name(str(new.get("name") or "")) or p["name"])
        return _save(out, p)


def _between(v, lo, hi) -> float:
    if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or not lo <= v <= hi:
        raise ValueError("a number is out of range")
    return float(v)


def _pick(p: dict, op: dict) -> dict:
    want = str(op.pop("object")) if "object" in op or len(p["objects"]) != 1 else p["objects"][0]["id"]
    hits = [o for o in p["objects"] if o["id"] == want] or [o for o in p["objects"] if o["name"].lower() == want.lower()]
    if not hits:
        raise ValueError(f"there is no object {want!r} on the plate")
    return hits[0]


def _parts(o: dict, op: dict) -> list[dict]:
    want = op.pop("part", None)
    if want is None:
        return o["parts"]
    if isinstance(want, int) and 1 <= want <= len(o["parts"]):
        return [o["parts"][want - 1]]
    hits = [q for q in o["parts"] if q["name"].lower() == str(want).lower()]
    if not hits:
        raise ValueError(f"{o['name']} has no part {want!r}; its parts are {', '.join(q['name'] or str(i + 1) for i, q in enumerate(o['parts']))}")
    return hits


def _do_add(out, p, op, have):
    for _ in range(int(_between(op.pop("count", 1), 1, 50))) if (src := op.pop("source")) else ():
        _add(out, p, src, have)


def _do_move(out, p, op, have):
    o = _pick(p, op)
    o["at"] = [_between(op.pop("x", o["at"][0]), -2000, 2000), _between(op.pop("y", o["at"][1]), -2000, 2000)]


def _do_turn(out, p, op, have):
    o, a = _pick(p, op), math.radians(_between(op.pop("degrees"), -360, 360))
    way = {"x": (1, 0, 0), "y": (0, 1, 0), "z": (0, 0, 1)}.get(op.pop("axis", "z"))
    if not way:
        raise ValueError("axis is x, y or z")
    o["turn"] = _quat(_about(way, a) @ _turn(o["turn"]))


def _about(way, a: float) -> np.ndarray:
    return _turn([*(np.array(way, float) * math.sin(a / 2)), math.cos(a / 2)])


def _face_down(way) -> np.ndarray:
    """The shortest turn that points `way` at the plate."""
    n = np.array(way, float) / np.linalg.norm(way)
    c = np.cross(n, (0, 0, -1))
    s, d = np.linalg.norm(c), -n[2]
    return _about(c / s, math.atan2(s, d)) if s > 1e-9 else np.eye(3) if d > 0 else _about((1, 0, 0), math.pi)


def _do_lay(out, p, op, have):
    o, side = _pick(p, op), op.pop("side", "best")
    if side == "best":
        import trimesh

        from ..easy import strength
        vs, fs, n = [], [], 0
        for q in o["parts"]:
            v, f = _mesh(out, q)
            vs.append((v * o["size"]) @ _turn(o["turn"]).T)
            fs.append((f if np.prod(o["size"]) > 0 else f[:, ::-1]) + n)
            n += len(v)
        best = strength.choose(trimesh.Trimesh(np.vstack(vs), np.vstack(fs), process=False), bed=p["printer"]["bed"])
        o["turn"] = _quat(best["transform"][:3, :3] @ _turn(o["turn"]))
        return
    if side not in SIDES:
        raise ValueError(f"side is best, {', '.join(SIDES)}: the side that goes down")
    o["turn"] = _quat(_face_down(SIDES[side]) @ _turn(o["turn"]))


def _along(o: dict) -> list[int]:
    """Which of its own axes runs along each axis of the plate."""
    m, left, out = np.abs(_turn(o["turn"])), [0, 1, 2], []
    for k in range(3):
        best = max(left, key=lambda i: m[k, i])
        left.remove(best)
        out.append(best)
    return out


def _do_size(out, p, op, have):
    o = _pick(p, op)
    lo, hi = _box(out, o)
    now = hi - lo
    if "percent" in op:                               # of the size it came in
        k = _between(op.pop("percent"), .1, 10000) / 100
        o["size"] = [math.copysign(k, s) for s in o["size"]]
    elif "longest_mm" in op:
        k = _between(op.pop("longest_mm"), .1, 2000) / float(max(now))
        o["size"] = [s * k for s in o["size"]]
    else:
        mm = op.pop("mm")
        if not isinstance(mm, (list, tuple)) or len(mm) != 3:
            raise ValueError("mm is [x, y, z]; use null to keep one")
        for k, axis in enumerate(_along(o)):
            if mm[k] is not None:
                o["size"][axis] *= _between(mm[k], .1, 2000) / float(now[k])


def _do_mirror(out, p, op, have):
    o, axis = _pick(p, op), op.pop("axis", "x")
    if axis not in ("x", "y", "z"):
        raise ValueError("axis is x, y or z")
    # seen on the plate: turn the other way and flip its own axis
    k = "xyz".index(axis)
    flip = np.diag([-1.0 if i == k else 1.0 for i in range(3)])
    own = _along(o)[k]
    back = np.diag([-1.0 if i == own else 1.0 for i in range(3)])
    o["turn"] = _quat(flip @ _turn(o["turn"]) @ back)
    o["size"][own] *= -1


def _copy(o: dict) -> dict:
    return {**copy.deepcopy(o), "id": secrets.token_hex(4)}


def _do_copy(out, p, op, have):
    o, n = _pick(p, op), int(_between(op.pop("count", 1), 1, MOST))
    new = [_copy(o) for _ in range(n)]
    p["objects"] += new
    lost = _arrange(out, p, {x["id"] for x in new})
    if lost:
        raise ValueError(f"only {n - len(lost)} more fit on the plate")


def _do_fill(out, p, op, have):
    o = _pick(p, op)
    lo, hi = _box(out, o)
    bed = p["printer"]["bed"]
    n = min(MOST - len(p["objects"]), int(3 * bed[0] * bed[1] / max(1.0, float((hi[0] - lo[0]) * (hi[1] - lo[1])))) + 1)
    new = [_copy(o) for _ in range(max(0, n))]
    p["objects"] += new
    lost = _arrange(out, p, {x["id"] for x in new})
    p["objects"] = [x for x in p["objects"] if x["id"] not in lost]


def _do_remove(out, p, op, have):
    o = _pick(p, op)
    p["objects"].remove(o)


def _do_rename(out, p, op, have):
    o = _pick(p, op)
    o["name"] = files.tidy_name(str(op.pop("name"))) or o["name"]


def _do_arrange(out, p, op, have):
    if _arrange(out, p, {o["id"] for o in p["objects"] if not o.get("locked")}, _between(op.pop("gap", GAP), 0, 100)):
        raise ValueError("not everything fits on this plate")


def _arrange(out: str, p: dict, free: set, gap: float = GAP) -> set:
    """Find places for these, around the others. Returns the ones that found none; those stay where they were."""
    objects = p["objects"]
    if not free:
        return set()
    todo = {"bed": p["printer"]["bed"][:2], "gap": gap, "items": _items(out, objects, free)}
    got = core.ask("arrange", turn=False, **todo)
    if None in got:                                   # a quarter turn only when it helps
        got = max(got, core.ask("arrange", turn=True, **todo), key=lambda g: sum(m is not None for m in g))
    lost = set()
    for o, m in zip(objects, got):
        if o["id"] not in free:
            continue
        if m is None:
            lost.add(o["id"])
            continue
        if m["quarter"]:
            o["turn"] = _quat(_about((0, 0, 1), math.pi / 2) @ _turn(o["turn"]))
        o["at"] = [m["x"], m["y"]]
    return lost


def _do_color(out, p, op, have):
    """The whole part in one color; paint on it goes."""
    o = _pick(p, op)
    parts, number = _parts(o, op), _color(p, op.pop("color"), have)
    for q in parts:
        q["color"], q["paint"] = number, None


def _do_paint(out, p, op, have):
    o = _pick(p, op)
    parts, where = _parts(o, op), dict(op.pop("where"))
    number = 0 if (c := op.pop("color")) in (None, "none") else _color(p, c, have)
    back, up = _turn(o["turn"]).T, matrix(out, o)[2, 3]
    if where.get("all"):
        steps = [["all", number]]
    elif "side" in where:
        if where["side"] not in SIDES:
            raise ValueError(f"side is one of {', '.join(SIDES)}")
        steps = [["facing", list(back @ np.array(SIDES[where["side"]], float)), _between(where.get("degrees", 30), 1, 180), number]]
    elif "to_mm" in where or "from_mm" in where:
        a, b = _between(where.get("from_mm", 0), -1, 3000), _between(where.get("to_mm", 3000), 0, 3000)
        steps = [["band", list(back @ np.array([0, 0, 1.0])), (a if a > 0 else -1) - up, b - up, number]]
    elif "at" in where:
        if not isinstance(where["at"], (list, tuple)) or len(where["at"]) != 3:
            raise TypeError
        at = np.array([_between(x, -2000, 3000) for x in where["at"]]) - [*o["at"], up]
        steps = [["dab", 0, list(back @ at), _between(where.get("radius", 5), .2, 500), number, True]]
    else:
        raise ValueError('where is {"all": true}, {"side": "top"}, {"from_mm": 2, "to_mm": 4} or {"at": [x, y, z], "radius": 5}')
    for q in parts:
        got = core.ask("paint", mesh=file_of(out, q["shape"], "mesh"), paint=_paint(out, q), scale=o["size"], steps=steps)
        q["paint"] = keep_paint(out, got["paint"])


def _world(out: str, o: dict) -> list[dict]:
    """Its parts as they stand on the plate, for work on the shape itself. Mirrored ones are proper shapes again."""
    m, made = matrix(out, o), []
    for q in o["parts"]:
        (v, f), paint = _mesh(out, q), _paint(out, q)
        v = v @ m[:, :3].T + m[:, 3]
        if np.prod(o["size"]) < 0:
            f, paint = core.turned_over(v, f, paint)
        made.append({**q, "v": v, "f": f, "paint": paint})
    return made


def _solid(q: dict):
    from ..tools import shapes
    import trimesh
    m = trimesh.Trimesh(q["v"], q["f"], process=True)
    try:
        return shapes.solid_from(m.vertices, m.faces)
    except ValueError:
        raise ValueError("this model is not a closed shape, so it can't be cut. Repair it first") from None


def _again(out: str, name: str, new: list[dict], old: list[dict]) -> dict:
    """An object from changed shapes, with the old paint where that surface is still there."""
    for q in new:
        q["paint"] = ""
        painted = [w for w in old if w["paint"] and w["color"] == q["color"]]
        if painted:
            q["paint"] = core.ask("take", mesh=_temp_mesh(q), scale=[1, 1, 1], paint="",
                                  **{"from": [{"mesh": _temp_mesh(w), "scale": [1, 1, 1], "paint": w["paint"]} for w in painted]})["paint"]
    return _object(out, name, new)


def _do_cut(out, p, op, have):
    from ..tools import change as tools
    from ..tools import shapes as S
    o, axis = _pick(p, op), op.pop("axis", "z")
    if axis not in ("x", "y", "z"):
        raise ValueError("axis is x, y or z: z cuts level with the plate")
    k = "xyz".index(axis)
    lo, hi = _box(out, o)
    room = float(hi[k] - lo[k])
    at = float(lo[k]) + _between(op.pop("at"), 0, room)
    keep, pegs = op.pop("keep", "both"), bool(op.pop("pegs", False))
    if keep not in ("both", "low", "high"):
        raise ValueError("keep is both, low or high")
    if min(at - lo[k], hi[k] - at) < .2:
        raise ValueError("cut at least 0.2 mm from the edge")
    old = _world(out, o)
    solids = [_solid(w) for w in old]
    spots, d = [], 5.0
    if pegs:
        face = S.join([tools._slice_at(s, k, at) for s in solids]) if len(solids) > 1 else tools._slice_at(solids[0], k, at)
        spots = tools._peg_spots(face, d)
        if not spots:
            raise ValueError("the cut face is too thin for pegs. Cut without them")
        rest = [j for j in range(3) if j != k]
        holes = []
        for s in spots:
            c = np.zeros(3)
            c[k], c[rest[0]], c[rest[1]] = at, s[0], s[1]
            holes.append(S.M.cylinder(d * 2.4 + 1, (d + .25) / 2, (d + .25) / 2, 40, True).rotate([(0, 90, 0), (90, 0, 0), (0, 0, 0)][k]).translate(c))
        solids = [s - S.join(holes) for s in solids]
    n = [0.0, 0.0, 0.0]
    n[k] = 1.0
    halves = {"high": [s.trim_by_plane(n, at) for s in solids], "low": [s.trim_by_plane([-x for x in n], -at) for s in solids]}
    words = {"z": ("bottom", "top"), "x": ("left", "right"), "y": ("front", "back")}[axis]
    new = []
    for which, word in (("low", words[0]), ("high", words[1])):
        if keep not in ("both", which):
            continue
        parts = []
        for s, w in zip(halves[which], old):
            if not s.is_empty():
                m = S.to_trimesh(s)
                parts.append({"name": w["name"], "color": w["color"], "v": np.asarray(m.vertices), "f": np.asarray(m.faces)})
        if parts:
            new.append(_again(out, f"{o['name']}, {word}"[:60], parts, old))
    for i in range(len(spots)):
        m = S.to_trimesh(S.soft(S.circle(d), d * 2.4, .6, True))
        new.append(_object(out, f"Peg {i + 1}", [{"name": "", "color": o["parts"][0]["color"], "v": np.asarray(m.vertices), "f": np.asarray(m.faces), "paint": ""}]))
    i = p["objects"].index(o)
    p["objects"][i:i + 1] = new
    _arrange(out, p, {x["id"] for x in new[1:]} or set())


def _do_split(out, p, op, have):
    """Loose pieces of one model become objects of their own."""
    import trimesh
    o = _pick(p, op)
    pieces = []
    for q in _world(out, o):
        codes = np.array(core.codes(q["paint"], len(q["f"])), dtype=object)
        _, same = np.unique(np.round(q["v"], 4), axis=0, return_inverse=True)
        edges = trimesh.geometry.faces_to_edges(same.reshape(-1)[q["f"]])
        label = trimesh.graph.connected_component_labels(edges, node_count=int(same.max()) + 1)[same.reshape(-1)[q["f"][:, 0]]]
        for c in np.unique(label):
            f = q["f"][label == c]
            used, f = np.unique(f, return_inverse=True)
            pieces.append({"name": q["name"], "color": q["color"], "v": q["v"][used], "f": f.reshape(-1, 3), "paint": core.short(codes[label == c])})
    if len(pieces) < 2:
        raise ValueError(f"{o['name']} is one piece")
    if len(pieces) > 60:
        raise ValueError(f"{o['name']} has {len(pieces)} loose pieces, too many to split")
    new = [_object(out, f"{o['name']} {i + 1}"[:60], [q]) for i, q in enumerate(pieces)]
    i = p["objects"].index(o)
    p["objects"][i:i + 1] = new
    if _clashes(out, p):
        _arrange(out, p, {x["id"] for x in new})


def _do_join(out, p, op, have):
    """Several objects become parts of one, where they stand."""
    want = op.pop("objects")
    if not isinstance(want, list) or len(want) < 2:
        raise ValueError("give two or more objects to join")
    chosen = [_pick(p, {"object": w}) for w in want]
    parts = []
    for o in chosen:
        for q in _world(out, o):
            parts.append({**q, "name": q["name"] or o["name"]})
    new = _object(out, chosen[0]["name"], parts)
    p["objects"] = [new if o is chosen[0] else o for o in p["objects"] if o is chosen[0] or o not in chosen]


def _do_swap(out, p, op, have):
    """The model came back from the text and picture screen: put it in the same place, with its colors."""
    o = _pick(p, op)
    upload, made = os.path.basename(str(op.pop("upload"))), op.pop("made", None)
    folder = os.path.join(out, "_tools", os.path.basename(str(made or "")))
    rich = os.path.join(folder, "model.3mf")
    got = files.read(rich) if made and os.path.isfile(rich) else files.read(os.path.join(out, "_uploads", upload))
    new = [q for g in got for q in g["parts"]]
    old = [{**q, "v": _mesh(out, q)[0] * o["size"], "f": _mesh(out, q)[1], "paint": _paint(out, q)} for q in o["parts"]]
    if np.prod(o["size"]) < 0:
        for q in old:
            q["f"], q["paint"] = core.turned_over(q["v"], q["f"], q["paint"])
    olo, ohi = np.min([q["v"].min(0) for q in old], 0), np.max([q["v"].max(0) for q in old], 0)
    nlo, nhi = new[0]["v"].min(0), new[0]["v"].max(0)
    same = np.abs((nhi - nlo) - (ohi - olo)).max() < .05
    shift = (olo + ohi) / 2 - (nlo + nhi) / 2
    for i, q in enumerate(new):
        q["v"] = q["v"] + shift
        q["color"] = o["parts"][0]["color"] if i == 0 else _color(p, q["color"] or PLAIN, have, near=True)
        q["paint"] = ""
    if same and (len(old) > 1 or old[0]["paint"]):    # colors and paint it had, as paint on the joined shape
        base = new[0]["color"]
        new[0]["paint"] = core.ask("take", mesh=_temp_mesh(new[0]), scale=[1, 1, 1], paint="", **{"from": [
            {"mesh": _temp_mesh(q), "scale": [1, 1, 1], "paint": q["paint"], **({"color": q["color"]} if q["color"] != base else {})} for q in old]})["paint"]
    mid = np.array(o["at"])
    n = _object(out, o["name"], new)
    n.update(id=o["id"], turn=o["turn"], upload=upload)
    # its middle can be elsewhere now; the old part should not move
    lo, hi = np.min([q["v"].min(0) for q in new], 0), np.max([q["v"].max(0) for q in new], 0)
    off = _turn(o["turn"]) @ ((lo + hi) / 2 - (olo + ohi) / 2)
    n["at"] = [round(float(mid[k] + off[k]), 3) for k in (0, 1)]
    p["objects"][p["objects"].index(o)] = n


_DO = {"add": _do_add, "move": _do_move, "turn": _do_turn, "lay": _do_lay, "size": _do_size, "mirror": _do_mirror, "copy": _do_copy, "fill": _do_fill,
       "remove": _do_remove, "rename": _do_rename, "arrange": _do_arrange, "color": _do_color, "paint": _do_paint, "cut": _do_cut, "split": _do_split,
       "join": _do_join, "swap": _do_swap}


# ---------------------------------------------------------------- leaving it

def as_upload(out: str, id: str, object: str) -> str:
    """One object as a file for another screen, at its size and the way it was made."""
    p = _raw(out, id)
    o = _pick(p, {"object": object})
    if o.get("upload") and os.path.isfile(os.path.join(out, "_uploads", o["upload"])) and o["size"] == [1, 1, 1]:
        return o["upload"]
    import trimesh
    flip = np.prod(o["size"]) < 0
    m = trimesh.util.concatenate([trimesh.Trimesh(_mesh(out, q)[0] * o["size"], _mesh(out, q)[1][:, ::-1] if flip else _mesh(out, q)[1], process=False) for q in o["parts"]])
    base, n = slugify(o["name"]) or "model", 1
    while os.path.exists(os.path.join(out, "_uploads", name := f"{base}{f'-{n}' if n > 1 else ''}.stl")):
        n += 1
    os.makedirs(os.path.join(out, "_uploads"), exist_ok=True)
    m.export(os.path.join(out, "_uploads", name))
    return name


def write_3mf(out: str, p: dict, path: str) -> list[dict]:
    """The plate as Bambu Studio's kind of 3MF, painted triangles and all. Returns its filaments, in order."""
    import zipfile

    from .. import native
    from ..exporters import _xml_escape
    if not p["objects"]:
        raise ValueError("there is nothing on the plate")
    used, texts = set(), {}
    for o in p["objects"]:
        for q in o["parts"]:
            key = (q["shape"], q.get("paint"))
            if q.get("paint") and key not in texts:
                got = core.ask("paint", mesh=file_of(out, q["shape"], "mesh"), paint=_paint(out, q), scale=[1, 1, 1], steps=[])
                texts[key] = got
            areas = texts[key]["areas"] if q.get("paint") else [1]
            used |= {q["color"] if n == 0 else n for n, a in enumerate(areas) if a > 0}
    order = sorted(used)
    if order[-1] > len(p["colors"]):
        raise ValueError("the paint uses a color that is not on this plate")
    number = {c: i + 1 for i, c in enumerate(order)}
    if order != list(range(1, len(order) + 1)):
        to = [number.get(i, 0) for i in range(max(order) + 1)]
        for (shape, _), got in texts.items():
            got["paint"] = core.ask("paint", mesh=file_of(out, shape, "mesh"), paint=got["paint"], scale=[1, 1, 1], steps=[["swap", to]])["paint"]
    blocks, items, cfg, oid = [], [], [], 0
    for o in p["objects"]:
        ids, parts = [], []
        for q in o["parts"]:
            v, f = _mesh(out, q)
            oid += 1
            ids.append(oid)
            vs = "".join(f'<vertex x="{a:.5f}" y="{b:.5f}" z="{c:.5f}"/>' for a, b, c in v.tolist())
            paint = texts[(q["shape"], q["paint"])]["paint"] if q.get("paint") else ""
            if paint:
                ts = "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}" paint_color="{k}"/>' if k else f'<triangle v1="{a}" v2="{b}" v3="{c}"/>'
                             for (a, b, c), k in zip(f.tolist(), core.codes(paint, len(f))))
            else:
                ts = "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in f.tolist())
            blocks.append(f'<object id="{oid}" type="model"><mesh><vertices>{vs}</vertices><triangles>{ts}</triangles></mesh></object>')
            parts.append(f'<part id="{oid}" subtype="normal_part"><metadata key="name" value="{_xml_escape(q["name"] or o["name"])}"/>'
                         f'<metadata key="extruder" value="{number.get(q["color"], 1)}"/></part>')
        oid += 1
        blocks.append(f'<object id="{oid}" type="model"><components>' + "".join(f'<component objectid="{i}"/>' for i in ids) + "</components></object>")
        move = " ".join(f"{x:.7g}" for x in matrix(out, o).T.ravel())
        items.append(f'<item objectid="{oid}" transform="{move}" printable="1"/>')
        cfg.append(f'<object id="{oid}"><metadata key="name" value="{_xml_escape(o["name"])}"/><metadata key="extruder" value="{number.get(o["parts"][0]["color"], 1)}"/>{"".join(parts)}</object>')
    head = '<?xml version="1.0" encoding="UTF-8"?>\n'
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", head + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                   '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                   '<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>')
        z.writestr("_rels/.rels", head + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   '<Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
        z.writestr("3D/3dmodel.model", head + '<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources>'
                   + "".join(blocks) + "</resources><build>" + "".join(items) + "</build></model>")
        z.writestr("Metadata/model_settings.config", head + "<config>" + "".join(cfg) + "</config>")
        z.writestr("Metadata/project_settings.config", json.dumps({"filament_colour": [p["colors"][c - 1]["color"] for c in order]}))
    return [{k: p["colors"][c - 1].get(k) for k in ("color", "material", "filament", "slot")} for c in order]


def ready(app, id: str, goal: str = "everyday", changes: dict | None = None) -> dict:
    """Slice the plate and put it in My prints. Never prints."""
    from ..easy import pipeline
    s = _to_slice(app.out, id, changes)
    p = s["plate"]
    with app.lock:
        plan = pipeline.prepare_plate(s["path"], s["filaments"], p["printer"]["model"].lower(), goal, out=app.out, name=p["name"], into=s["into"], changes=s["changes"])
    _sliced(app.out, p, plan["job"])
    return plan


def _to_slice(out: str, id: str, changes: dict | None = None) -> dict:
    """The plate as a file, and what is needed to slice it."""
    from ..easy import pipeline
    with _lock:
        p = _raw(out, id)
        said = problems(out, p)
    if said:
        raise ValueError(" ".join(said))
    path = os.path.join(_root(out), id, "plate.3mf")
    filaments = write_3mf(out, p, path)
    into = p.get("job")
    if into and not os.path.isfile(os.path.join(out, into, "plan.json")):
        into = None
    if not into and p.get("from"):
        try:
            changes = pipeline.designed_for(origin.locate(out, p["from"])[0], changes)
        except (OSError, ValueError):                    # what it was started from is gone
            pass
    return {"plate": p, "path": path, "filaments": filaments, "into": into or None, "changes": changes or None}


def _sliced(out: str, p: dict, job: str) -> None:
    """The print that came of it: its picture and colored model show the paint exactly, and it knows its plate."""
    _show_paint(out, p, os.path.join(out, job))
    keep.write_json(os.path.join(out, job, "from-plate.json"), {"plate": p["id"], "rev": p["rev"]})
    with _lock:
        now = _raw(out, p["id"])
        now["job"] = job
        _save(out, now)


def _show_paint(out: str, p: dict, job: str) -> None:
    """The print's picture and colored model, with paint that crosses triangles drawn exactly."""
    import trimesh

    from ..easy import colors
    from ..tools import export
    if not any(q.get("paint") for o in p["objects"] for q in o["parts"]):
        return
    by: dict = {}
    for m, part in _colored(out, p):
        by.setdefault(part.color, []).append(m)
    shown = [(trimesh.util.concatenate(ms), _Part(c, f"Color {i + 1}")) for i, (c, ms) in enumerate(by.items())]
    colors.write_glb(shown, os.path.join(job, "print.glb"))
    export.picture(shown, os.path.join(job, "preview.png"), 720)


def _Part(color: str, name: str = ""):
    from types import SimpleNamespace
    return SimpleNamespace(color=color, name=name, piece="")


def picture(out: str, id: str, view=(-62, 38), close: bool = False) -> str:
    """The plate as an agent sees it. `close` shows only the part of it that has something on it, so paint can be judged."""
    import trimesh

    from ..tools import export
    p = _raw(out, id)
    w, d = p["printer"]["bed"][:2]
    lo, hi = (0, 0), (w, d)
    if close and p["objects"]:
        ends = [_box(out, o) for o in p["objects"]]
        lo, hi = np.min([a[:2] for a, _ in ends], axis=0) - 12, np.max([b[:2] for _, b in ends], axis=0) + 12
    ground = trimesh.creation.box((hi[0] - lo[0], hi[1] - lo[1], 1))
    ground.apply_translation(((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, -.55))
    path = os.path.join(_root(out), id, "close.png" if close else "view.png")
    export.picture([(ground, _Part("#c9cdd4")), *_colored(out, p)], path, width=1000, view=view)
    return path


def _colored(out: str, p: dict) -> list:
    import trimesh
    layers = []
    for o in p["objects"]:
        m, flip = matrix(out, o), np.prod(o["size"]) < 0
        for q in o["parts"]:
            to = os.path.join(_tmp.name, secrets.token_hex(6))
            n = core.ask("leaves", mesh=file_of(out, q["shape"], "mesh"), paint=_paint(out, q), scale=[1, 1, 1], to=to)["count"]
            with open(to, "rb") as f:
                b = f.read()
            os.remove(to)
            v = np.frombuffer(b, "<f4", n * 9).reshape(-1, 3).astype(float) @ m[:, :3].T + m[:, 3]
            c = np.frombuffer(b, np.uint8, n, n * 36)
            f = np.arange(n * 3).reshape(-1, 3)
            for number in np.unique(c):
                g = f[c == number]
                layers.append((trimesh.Trimesh(v, g[:, ::-1] if flip else g, process=False), _Part(p["colors"][(number or q["color"]) - 1]["color"])))
    return layers


def delete(out: str, id: str) -> None:
    import shutil
    with _lock:
        _raw(out, id)
        shutil.rmtree(os.path.dirname(_at(out, id)))


# Rust does all of this when it is there (rust/plate).
start, change = (rust.mine(f) for f in (start, change))
every, read, shown, put, as_upload, picture, _to_slice, _sliced, delete = (rust.either(f) for f in (every, read, shown, put, as_upload, picture, _to_slice, _sliced, delete))
