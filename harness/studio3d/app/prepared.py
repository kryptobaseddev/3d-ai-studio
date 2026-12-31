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
from unicodedata import category

from .. import keep

FORMS = {"problem": (("title", "happened", "expected"), ("steps",)), "idea": (("title", "want", "why"), ("how",))}      # what must be there, and what may
WAITING, A_DAY, DAYS = 5, 10, 30        # for each person, for each key, and how long one is kept
SHORT, LONG = 200, 4500                 # what the boxes on the page hold
_lock = threading.Lock()
# seen as nothing or as a space, though Unicode counts them as letters or marks. Selectors can carry a hidden text
_UNSEEN = re.compile("[\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2800\u3164\ufe00-\ufe0f\uffa0\U000e0000-\U000e0fff]")


def clean(text: str) -> str:
    """Only what a person sees when they read it. The text may come from anywhere, whatever the agent was told."""
    text = re.sub("\r\n?|[\x0b\x0c\x85\u2028\u2029]", "\n", text)
    # C is everything without a shape: control and zero-width characters, and those that turn the direction of the text around
    text = "".join(" " if c == "\t" or category(c) == "Zs" else c for c in text if c in "\n\t" or category(c)[0] != "C")
    text = re.sub(r"<(?=[!?/A-Za-z])", "< ", _UNSEEN.sub("", text))         # GitHub hides comments and tags. This way it shows them
    text = re.sub(r" {0,8}\n", "\n", re.sub(r" {9,}", " " * 8, text))         # and nothing is pushed out of sight
    return re.sub(r"\n{3,}", "\n\n", text).strip()


@contextlib.contextmanager
def _open(out: str):
    path, was = os.path.join(out, "_reports.json"), ""
    with _lock:
        with contextlib.suppress(FileNotFoundError), open(path, encoding="utf-8") as f:
            was = f.read()
        d, now = json.loads(was or "{}"), time.time()
        d = {"waiting": [r for r in d.get("waiting", []) if now - r["at"] < DAYS * 86400],
             "made": {k: today for k, at in d.get("made", {}).items() if (today := [t for t in at if now - t < 86400])}}
        yield d
        new = json.dumps(d)
        if new != was and (was or d["waiting"]):
            keep.write(path, new, 0o600)


def waiting(out: str) -> list[dict]:
    """The newest first. For the person's own page only."""
    with _open(out) as d:
        return [{k: r[k] for k in ("id", "agent", "at", "kind", "add", "v")} for r in reversed(d["waiting"])]


def delete(out: str, rid: str) -> None:
    with _open(out) as d:
        d["waiting"] = [r for r in d["waiting"] if r["id"] != rid]


def add(out: str, key: str, agent: str, kind: str, given: dict, details: bool) -> dict:
    must, may = FORMS[kind]
    if wrong := set(given) - {*must, *may}:
        raise ValueError(f"{', '.join(sorted(wrong))} is not on the form for {'an idea' if kind == 'idea' else 'a problem'}. It has {', '.join((*must, *may))}")
    v = {}
    for name in (*must, *may):
        text, most = given.get(name) or "", SHORT if name == "title" else LONG
        if not isinstance(text, str):
            raise ValueError(f"{name} must be text")
        if len(text) <= most:
            text = clean(text)
        if len(text) > most:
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
