"""Reports an agent prepared, which wait for their person. docs/APP.md, "Reports and ideas".

An agent only ever adds one. Reading, changing, deleting and opening them on GitHub is for the person at the page. They are in the person's own folder,
so they stay after a restart, go with the account, and no one else has them."""
from __future__ import annotations

import contextlib
import json
import os
import re
import secrets
import threading
import time
from itertools import groupby
from unicodedata import category

from .. import keep

FORMS = {"problem": (("title", "happened", "expected"), ("steps",)), "idea": (("title", "want", "why"), ("how",))}      # what must be there, and what may
WAITING, A_DAY, DAYS = 5, 10, 30        # for each person, for each key, and how long one is kept
SHORT, LONG = 200, 4500                 # what the boxes on the page hold
FIRST = LONG - 50                       # the page adds a line to the first long box, and it must still have room to change something
_lock = threading.Lock()
# seen as nothing or as a space, though Unicode counts them as letters or marks. Selectors can carry a hidden text
_STACKED = re.compile("([\u0300-\u036f\u1ab0-\u1aff\u1dc0-\u1dff\u20d0-\u20ff\ufe20-\ufe2f]{4})[\u0300-\u036f\u1ab0-\u1aff\u1dc0-\u1dff\u20d0-\u20ff\ufe20-\ufe2f]+")      # accents piled up over other lines
_UNSEEN = re.compile("[\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2800\u3164\ufe00-\ufe0f\uffa0\U000e0000-\U000e0fff]")


# What GitHub would turn into a call to someone, a link, a picture, or nothing at all. A space in the right place, and it stays plain text
_MARKUP = [(re.compile(p), r) for p, r in (
    (r"([`~])\1{2,}", r"\1"),                                                 # a code block hides the words behind its first mark
    (r"<(?=[!?/A-Za-z])", "< "),                                            # comments and tags
    (r"&(?=#?\w{1,40};)", "& "),                                            # characters written as numbers or names
    (r"\](?=[(\[:])", "] "), (r"\[(?=\^)", "[ "),                           # links, pictures, footnotes and what they point to
    (r"(?<![A-Za-z0-9])@(?=\w)", "@ "),                                     # people, but not an email address
    (r"(?m)^([ >*+-]*)#(?=\d)", r"\1\\# "),                                 # "#1" at the start of a line, which would become a heading
    (r"@(?=[0-9a-f]{7,40}(?![\w.]))", "@ "),                                 # a commit of another project
    (r"#(?=\d)", "# "), (r"(?i)\b(GH-)(?=\d)", r"\1 "),                     # issues, which "closes #1" would close
    (r"(?i)(/(?:issues|pulls?|discussions|commits?)/)(?=\w)", r"\1 "),      # and their addresses
    (r"\$(?=\S)", "$ "),                                                    # formulas can be written in white
)]


def clean(text: str) -> str:
    """Only what a person sees when they read it, both here and on GitHub. The text may come from anywhere, whatever the agent was told."""
    text = re.sub("\r\n?|[\x0b\x0c\x85\u2028\u2029]", "\n", text)
    # C is everything without a shape: control and zero-width characters, and those that turn the direction of the text around
    text = "".join(" " if c == "\t" or category(c) == "Zs" else c for c in text if c in "\n\t" or category(c)[0] != "C")
    text = _STACKED.sub(r"\1", _UNSEEN.sub("", text))
    for p, r in _MARKUP:
        text = p.sub(r, text)
    lines = []
    for wordless, some in groupby((line.rstrip() for line in re.sub(r" {9,}", " " * 8, text).split("\n")), lambda line: not any(c.isalnum() for c in line)):
        some = [_no_table(line) for line in some]
        lines += [""] if wordless and (len(some) > 2 or not any(some)) else some        # nothing is pushed out of sight
    return "\n".join(lines).strip()


def _no_table(line: str) -> str:
    """GitHub leaves out what is in a row beyond the columns of a table. Without the line under its head there is no table."""
    return line.replace("-", "—") if ("|" in line or ":" in line) and not line.strip(" >|:*+-") else line


def _size(text: str) -> int:
    """As the browser counts for its boxes: an emoji is two."""
    return len(text.encode("utf-16-le")) // 2


def _entry(r: dict) -> dict:
    r = {k: r[k] for k in ("id", "agent", "at", "kind", "add", "v")}
    if r["kind"] not in FORMS or type(r["add"]) is not bool or not all(isinstance(x, str) for x in (r["id"], r["agent"], *r["v"].values())):
        raise ValueError("not a report")
    return r


def _read(path: str) -> tuple[bytes, dict]:
    """What is in the file, without what is too old. A damaged one is set aside, for as long as a report is kept, and a new one begins."""
    now, broken = time.time(), path.removesuffix(".json") + ".broken.json"
    with contextlib.suppress(OSError):
        if now - os.path.getmtime(broken) >= DAYS * 86400:
            os.remove(broken)
    try:
        with open(path, "rb") as f:
            was = f.read()
    except FileNotFoundError:
        return b"", {"waiting": [], "made": {}}
    except OSError:
        raise RuntimeError("the prepared reports can't be read right now") from None
    try:
        d = json.loads(was)
        return was, {"waiting": [_entry(r) for r in d["waiting"] if now - r["at"] < DAYS * 86400],
                     "made": {k: today for k, at in d["made"].items() if (today := [t for t in at if now - t < 86400])}}
    except (ValueError, TypeError, KeyError, AttributeError, RecursionError):
        with contextlib.suppress(OSError):
            os.replace(path, broken)
            os.utime(broken)
        return b"", {"waiting": [], "made": {}}


@contextlib.contextmanager
def _open(out: str, must: bool = True):
    """must: a change that can't be saved is an error. Someone who only reads need not hear that old ones could not be taken out."""
    path = os.path.join(out, "_reports.json")
    with _lock:
        was, d = _read(path)
        yield d
        new = json.dumps(d).encode()
        if new != was and (was or d["waiting"]):
            try:
                keep.write(path, new, 0o600)
            except OSError:
                if must:
                    raise RuntimeError("that could not be saved. The disk may be full") from None


def waiting(out: str) -> list[dict]:
    """The newest first. For the person's own page only."""
    with _open(out, must=False) as d:
        return d["waiting"][::-1]


def delete(out: str, rid: str) -> None:
    with _open(out) as d:
        d["waiting"] = [r for r in d["waiting"] if r["id"] != rid]


def add(out: str, key: str, agent: str, kind: str, given: dict, details: bool) -> dict:
    must, may = FORMS[kind]
    if wrong := set(given) - {*must, *may}:
        raise ValueError(f"{', '.join(sorted(wrong))} is not on the form for {'an idea' if kind == 'idea' else 'a problem'}. It has {', '.join((*must, *may))}")
    v = {}
    for name in (*must, *may):
        text, most = given.get(name) or "", SHORT if name == "title" else FIRST if name == must[1] else LONG
        if not isinstance(text, str):
            raise ValueError(f"{name} must be text")
        if len(text) <= most:                    # or cleaning could take long
            text = clean(text)
        if _size(text) > most:
            raise ValueError(f"{name} is too long: {most} characters at most")
        v[name] = " ".join(text.split()) if name == "title" else text
    if empty := [n for n in must if not v[n]]:
        raise ValueError(f"{', '.join(empty)} must say something")
    with _open(out) as d:
        if same := next((r for r in d["waiting"] if r["kind"] == kind and r["v"] == v), None):
            return same
        if len(d["waiting"]) >= WAITING:
            raise ValueError(f"{WAITING} reports wait for the person already. Ask them to open or delete one first")
        if len(d["made"].get(key, [])) >= A_DAY:
            raise ValueError(f"you prepared {A_DAY} reports in a day. That is the most; try again tomorrow")
        now = time.time()
        r = {"id": secrets.token_hex(8), "agent": agent, "at": now, "kind": kind, "add": details, "v": v}
        d["waiting"].append(r)
        d["made"].setdefault(key, []).append(now)
        return r
