"""Shapes described as data. A template from a stranger is read here, never run.

A recipe is JSON: a tree of shapes whose numbers may be small sums such as "width + 2 * wall".
The sums are checked piece by piece against a short list of allowed parts, every shape is on a
list too, and there are limits on steps, triangles and time. GUIDE.md explains it.
"""
from __future__ import annotations

import ast
import json
import logging
import math
import operator
import os
import re
import time

from .. import native, rust
from ..tools import shapes as S
from ..tools.shapes import M, ext, join

MAX_STEPS, MAX_TRIANGLES, MAX_SECONDS, MAX_DEPTH, MAX_MM = 3000, 400_000, 20, 24, 2000


class RecipeError(ValueError):
    pass


# ---------------------------------------------------------------- sums

_BIN = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul, ast.Div: operator.truediv, ast.Mod: operator.mod}
_CMP = {ast.Lt: operator.lt, ast.LtE: operator.le, ast.Gt: operator.gt, ast.GtE: operator.ge, ast.Eq: operator.eq, ast.NotEq: operator.ne}
_FN = {"min": min, "max": max, "abs": abs, "round": lambda x: float(round(x)), "floor": math.floor, "ceil": math.ceil, "sqrt": math.sqrt,
       "sin": lambda a: math.sin(math.radians(a)), "cos": lambda a: math.cos(math.radians(a)), "tan": lambda a: math.tan(math.radians(a))}


def parse(text: str) -> ast.expr:
    if len(text) > 200:
        raise RecipeError("a sum in this template is too long")
    try:
        return ast.parse(text.strip(), mode="eval").body
    except (SyntaxError, ValueError, RecursionError, MemoryError):
        raise RecipeError(f"this template has a sum that makes no sense: {text[:60]!r}") from None


def work_out(text, names: dict):
    """The value of a sum. ``names`` are the settings and the counters of repeats."""
    if isinstance(text, bool) or isinstance(text, (int, float)):
        return text
    if not isinstance(text, str):
        raise RecipeError("a number in this template is not a number")

    def go(n):
        if isinstance(n, ast.Constant) and isinstance(n.value, (int, float, str)):
            return n.value
        if isinstance(n, ast.Name):
            if n.id not in names:
                raise RecipeError(f"this template uses {n.id!r}, which is not one of its settings")
            return names[n.id]
        if isinstance(n, ast.BinOp) and type(n.op) in _BIN:
            a, b = go(n.left), go(n.right)
            if isinstance(a, str) or isinstance(b, str):
                raise RecipeError(f"{text[:60]!r} does sums with words")
            return _BIN[type(n.op)](a, b)
        if isinstance(n, ast.UnaryOp) and isinstance(n.op, (ast.USub, ast.UAdd, ast.Not)):
            v = go(n.operand)
            if isinstance(v, str) and not isinstance(n.op, ast.Not):
                raise RecipeError(f"{text[:60]!r} does sums with words")
            return (not v) if isinstance(n.op, ast.Not) else -v if isinstance(n.op, ast.USub) else v
        if isinstance(n, ast.BoolOp):
            vs = [go(v) for v in n.values]
            return all(vs) if isinstance(n.op, ast.And) else any(vs)
        if isinstance(n, ast.Compare) and len(n.ops) == 1 and type(n.ops[0]) in _CMP:
            return _CMP[type(n.ops[0])](go(n.left), go(n.comparators[0]))
        if isinstance(n, ast.IfExp):
            return go(n.body) if go(n.test) else go(n.orelse)
        if isinstance(n, ast.Call) and isinstance(n.func, ast.Name) and n.func.id in _FN and not n.keywords and 0 < len(n.args) <= 8:
            return _FN[n.func.id](*[go(a) for a in n.args])
        raise RecipeError(f"a template can't use this in a sum: {text[:60]!r}")
    try:
        return go(parse(text))
    except (ZeroDivisionError, OverflowError, TypeError):
        raise RecipeError(f"these settings break a sum in this template: {text[:60]!r}") from None
    except ValueError as e:
        if isinstance(e, RecipeError):
            raise
        raise RecipeError(f"these settings break a sum in this template: {text[:60]!r}") from None


def fill_in(text: str, names: dict) -> str:
    """Words with {setting} in them."""
    def one(m):
        if m[1] not in names:
            raise RecipeError(f"this template uses {m[1]!r}, which is not one of its settings")
        v = names[m[1]]
        return f"{v:g}" if isinstance(v, float) else str(v)
    return re.sub(r"\{(\w+)\}", one, str(text))[:300]


# ---------------------------------------------------------------- shapes

COMMON = {"op", "at", "turn", "size_by", "mirror", "repeat", "as", "if"}
OPS: dict[str, tuple[set, set, object]] = {}        # name: (needed, optional, function)


def op(name, needed="", optional=""):
    def deco(fn):
        OPS[name] = (set(needed.split()), set(optional.split()), fn)
        return fn
    return deco


class Run:
    """One reading of a recipe, with its limits."""

    def __init__(self, names: dict):
        self.names, self.steps, self.end = names, 0, time.monotonic() + MAX_SECONDS

    def num(self, v, what="a size", lo=-MAX_MM, hi=MAX_MM) -> float:
        x = work_out(v, self.names)
        if isinstance(x, str) or not math.isfinite(x) or not lo <= x <= hi:
            raise RecipeError(f"{what} came out as {x}, and must be from {lo:g} to {hi:g}")
        return float(x)

    def mm(self, v, what="a size") -> float:
        return self.num(v, what, .01)

    def three(self, v, what) -> tuple:
        if not isinstance(v, list) or len(v) != 3:
            raise RecipeError(f"{what} needs three numbers")
        return tuple(self.num(x, what, -36000, 36000) for x in v)

    def points(self, v) -> list:
        if not isinstance(v, list) or not 3 <= len(v) <= 400 or not all(isinstance(p, list) and len(p) == 2 for p in v):
            raise RecipeError("an outline needs 3 to 400 points, each with two numbers")
        return [(self.num(a), self.num(b)) for a, b in v]

    def many(self, v, depth) -> list:
        if not isinstance(v, list) or not 1 <= len(v) <= 200:
            raise RecipeError("a list of shapes needs 1 to 200 of them")
        return [self.shape(x, depth + 1) for x in v]

    def shape(self, n, depth=0) -> M:
        if not isinstance(n, dict) or n.get("op") not in OPS:
            raise RecipeError(f"unknown shape {str(n.get('op') if isinstance(n, dict) else n)[:40]!r}; there are {', '.join(OPS)}")
        if depth > MAX_DEPTH:
            raise RecipeError("this template nests shapes too deeply")
        needed, optional, _ = OPS[n["op"]]
        if missing := needed - set(n):
            raise RecipeError(f"{n['op']} needs {', '.join(sorted(missing))}")
        if extra := set(n) - needed - optional - COMMON:
            raise RecipeError(f"{n['op']} has no {', '.join(sorted(extra))[:60]}")
        if "repeat" not in n:
            return self.one(n, depth)
        count = int(self.num(n["repeat"], "a repeat", 0, 500))
        counter = n.get("as", "i")
        if not isinstance(counter, str) or not re.fullmatch(r"[a-z]{1,8}", counter):
            raise RecipeError("a repeat's counter must be a short word")
        before = self.names
        out = []
        for i in range(count):
            self.names = {**before, counter: i}
            out.append(self.one(n, depth))
        self.names = before
        return self.check(join(out)) if out else M()

    def one(self, n, depth) -> M:
        self.steps += 1
        if self.steps > MAX_STEPS or time.monotonic() > self.end:
            raise RecipeError("those settings make this template too much work; use fewer or bigger parts")
        if "if" in n and not work_out(n["if"], self.names):
            return M()
        s = OPS[n["op"]][2](self, n, depth)
        if "size_by" in n:
            k = self.num(n["size_by"], "a scale", .01, 100)
            s = s.scale((k, k, k))
        if "mirror" in n:
            if n["mirror"] not in ("x", "y", "z"):
                raise RecipeError("mirror must be x, y or z")
            s = s.mirror(tuple(float(a == n["mirror"]) for a in "xyz"))
        if "turn" in n:
            s = s.rotate(self.three(n["turn"], "a turn"))
        if "at" in n:
            s = s.translate(self.three(n["at"], "a position"))
        return self.check(s)

    def check(self, s: M) -> M:
        if s.num_tri() > MAX_TRIANGLES:
            raise RecipeError("those settings make this template too detailed; use fewer or bigger parts")
        return s

    def flat(self, n):
        kind = fill_in(n.get("kind", "rounded"), self.names)
        if kind not in S.SHAPES:
            raise RecipeError(f"unknown outline {kind!r}; there are {', '.join(S.SHAPES)}")
        return S.shape(kind, self.mm(n["width"], "a width"), self.mm(n["depth"], "a depth") if "depth" in n else None)

    def thick(self, c, n) -> M:
        h = self.mm(n["height"], "a height")
        edge = self.num(n.get("edge", 0), "a rounded edge", 0, 50)
        return S.soft(c, h, edge) if edge > .05 else ext(c, h)


@op("box", "size", "corner edge")
def _box(r, n, d):
    if not isinstance(n["size"], list) or len(n["size"]) != 3:
        raise RecipeError("a box needs three sizes")
    w, dep, h = (r.mm(x) for x in n["size"])
    corner = min(r.num(n.get("corner", 0), "a corner", 0), min(w, dep) / 2 - .01)
    return r.thick(S.rect(w, dep, corner), {**n, "height": h})


@op("cylinder", "width height", "top")
def _cylinder(r, n, d):
    return S.cyl(r.mm(n["width"]), r.mm(n["height"]), r.num(n["top"], "a top width", 0) if "top" in n else None)


@op("ball", "width")
def _ball(r, n, d):
    return S.ball(r.mm(n["width"]))


@op("tube", "width hole height")
def _tube(r, n, d):
    w, hole = r.mm(n["width"]), r.mm(n["hole"])
    if hole >= w:
        raise RecipeError("a hole came out wider than the part round it; make the part bigger or the hole smaller")
    return S.ring(w, hole, r.mm(n["height"]))


@op("prism", "sides width height")
def _prism(r, n, d):
    return S.prism(int(r.num(n["sides"], "a number of sides", 3, 64)), r.mm(n["width"]), r.mm(n["height"]))


@op("plate", "width height", "kind depth edge")
def _plate(r, n, d):
    return r.thick(r.flat(n), n)


@op("text", "text size height", "font max_width max_height")
def _text(r, n, d):
    words = fill_in(n["text"], r.names)
    if not words.strip():
        return M()
    font = fill_in(n.get("font", "bold"), r.names)
    if font not in S.FONTS:
        raise RecipeError(f"unknown lettering {font!r}")
    c = S.text(words, r.mm(n["size"]), font, max_w=r.mm(n["max_width"]) if "max_width" in n else None, max_h=r.mm(n["max_height"]) if "max_height" in n else None)
    return ext(c, r.mm(n["height"]))


@op("outline", "points height", "round edge")
def _outline(r, n, d):
    c = S.poly(r.points(n["points"]))
    k = r.num(n.get("round", 0), "a rounding", 0, 200)
    if k:
        c = S.grow(S.grow(S.grow(c, -k), 2 * k), -k)
    if c.is_empty():
        raise RecipeError("an outline is too thin for these settings")
    return r.thick(c, n)


@op("turned", "points")
def _turned(r, n, d):
    pts = r.points(n["points"])
    if any(x < 0 for x, _ in pts):
        raise RecipeError("a turned shape can't cross its own middle")
    return S.poly(pts).revolve(96)


@op("thread", "width pitch height")
def _thread(r, n, d):
    w, p, h = r.mm(n["width"]), r.num(n["pitch"], "a thread", .7, 20), r.mm(n["height"])
    if p > w / 3 or h / p > 80:
        raise RecipeError("that thread is too coarse or too long")
    return S.thread(w, p, h)


@op("join", "of")
def _join(r, n, d):
    return join(r.many(n["of"], d))


@op("cut", "from take")
def _cut(r, n, d):
    take = r.many(n["take"], d)
    return r.shape(n["from"], d + 1) - join(take)


@op("overlap", "of")
def _overlap(r, n, d):
    a, *rest = r.many(n["of"], d)
    for b in rest:
        a = a ^ b
    return a


@op("hull", "of")
def _hull(r, n, d):
    full = [s for s in r.many(n["of"], d) if not s.is_empty()]
    return M.batch_hull(full) if full else M()


# ---------------------------------------------------------------- the whole recipe

FINE = 0.01                                        # mm between the triangles and the true shape
EXACT_ONLY = {"round", "bevel", "hollow"}


def build(recipe: dict, values: dict):
    """A recipe and its settings to a Build of parts, by the exact engine (harness/engine). What it can't make, and every
    recipe where the Rust part is not installed, is made by the older triangle engine below."""
    from ..tools.core import Build, Part
    new = _uses(recipe, EXACT_ONLY)
    if native.on() and native.has("recipe"):
        words = json.dumps(recipe), json.dumps(values)
        fonts = os.path.dirname(S.font_file("bold"))
        problem, got = native.call("recipe", *words, fonts, FINE, float(MAX_SECONDS), MAX_TRIANGLES) or ("the exact engine stopped", None)
        if not problem:
            parts, notes, warnings = got
            try:
                parts = [Part(n[:80], S.solid_from(v, f), c.lower(), p[:80]) for n, c, p, v, f in parts]
            except ValueError as e:
                problem = str(e)
            else:
                def step(moves: list, name: str) -> str | None:
                    bad, text = native.call("recipe_step", *words, fonts, moves, name, float(MAX_SECONDS)) or ("it stopped", "")
                    return None if bad else text
                return Build(parts, notes, warnings, step)
        if new:
            raise RecipeError(problem)
        logging.getLogger(__name__).info("made by the older engine: %s", problem)
    elif new:
        raise RecipeError(f"{', '.join(sorted(new))} needs Bambuly's Rust part; run bin/build-native once")
    return by_triangles(recipe, values)


def _uses(x, ops: set) -> set:
    """Which of these shapes a recipe has anywhere in it."""
    found, todo = set(), [x]
    while todo:
        x = todo.pop()
        if isinstance(x, dict):
            if isinstance(x.get("op"), str):
                found |= {x["op"]} & ops
            todo.extend(x.values())
        elif isinstance(x, list):
            todo.extend(x)
    return found


def by_triangles(recipe: dict, values: dict):
    """The older engine: everything as triangles from the start."""
    from ..tools.core import Build, Part
    if rust.on() and native.has("recipe_older"):
        try:
            got = native.ask("recipe_older", json.dumps(recipe), json.dumps(values), os.path.dirname(S.font_file("bold")))
        except ValueError as e:
            raise RecipeError(str(e)) from None
        if got:
            return Build([Part(n, S.solid_from(v, f) if len(f) else M(), c, p) for n, c, p, v, f in got[0]], *got[1:])
    if not isinstance(recipe, dict) or set(recipe) - {"parts", "notes", "warnings", "checks", "sums"}:
        raise RecipeError("a recipe holds only parts, sums, checks, notes and warnings")
    names = {k: (v if v is not None else "") for k, v in values.items()}
    sums = recipe.get("sums", {})
    if not isinstance(sums, dict) or len(sums) > 60:
        raise RecipeError("a recipe has at most 60 sums")
    for k, v in sums.items():
        if not re.fullmatch(r"[a-z][a-z0-9_]{0,30}", k):
            raise RecipeError(f"{k[:30]!r} is not a good name for a sum")
        names[k] = work_out(v, names)
    for c in _list(recipe, "checks", 30):
        if not isinstance(c, dict) or set(c) != {"if", "say"}:
            raise RecipeError("a check needs if and say")
        if work_out(c["if"], names):
            raise ValueError(fill_in(c["say"], names))
    run = Run(names)
    parts = []
    for i, p in enumerate(_list(recipe, "parts", 60)):
        if not isinstance(p, dict) or "shape" not in p or set(p) - {"name", "color", "piece", "shape", "repeat"}:
            raise RecipeError("a part has a name, a color, a piece and a shape")
        for k in range(int(run.num(p.get("repeat", 1), "a repeat", 0, 60))):
            run.names = {**names, "part": k}
            color = fill_in(p.get("color", "#3a86ff"), names)
            if not re.fullmatch(r"#[0-9a-fA-F]{6}", color):
                raise RecipeError(f"{color[:20]!r} is not a color")
            more = f" {k + 1}" if "repeat" in p else ""
            parts.append(Part(fill_in(p.get("name", f"part {i + 1}"), run.names)[:60] + more, run.shape(p["shape"]), color.lower(),
                              fill_in(p.get("piece", "main"), run.names)[:60] + more))
    if not parts:
        raise RecipeError("a recipe needs at least one part")
    say = lambda key: [fill_in(x, names) for x in _list(recipe, key, 8)]
    return Build(parts, say("notes"), say("warnings"))


def _list(d: dict, key: str, most: int) -> list:
    v = d.get(key, [])
    if not isinstance(v, list) or len(v) > most:
        raise RecipeError(f"{key} must be a list of at most {most}")
    return v
