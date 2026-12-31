"""What a problem report may say about this app, and a last look at what the person typed. docs/APP.md, "Reports and ideas".

details() is put together from an allow-list: numbers, fixed words and strict patterns. It never cuts things out of raw text. look() only answers which
box seems to hold something private. Neither keeps, logs or sends anything: the person's own browser opens GitHub, after they have read every word."""
from __future__ import annotations

import ipaddress
import os
import re
import time

from ... import journal
from ...easy import printer, settings
from ..server import in_container
from ..web import Feature, Request

MOST = 20                           # errors and alerts in one report
MOST_TEXT = 200_000
CPU = {"x86_64": "x86-64", "amd64": "x86-64", "aarch64": "ARM64", "arm64": "ARM64"}


# ---- what the app adds

def details(home: str, may) -> dict[str, str]:
    """The boxes of the form that the app can fill in, as far as this person may see. The names are the ids in .github/ISSUE_TEMPLATE/problem.yml."""
    number, commit = journal._here()
    return {"version": number or commit or "",
            "where": f"{'Docker' if in_container() else 'Without Docker'}, {CPU.get(os.uname().machine.lower(), 'another processor')}",
            "printer": "; ".join(_printer(p) for p in printer.facts()) if "prints" in may else "",
            "details": _log(home, may)}


def _model(m: str | None) -> str:
    return settings.PRINTERS[m]["tag"] if m in settings.PRINTERS else "another printer"


def _printer(p: dict) -> str:
    return ", ".join([_model(p["model"]), *([f"firmware {p['firmware']}"] if p["firmware"] else []), p["state"]])


def _log(home: str, may) -> str:
    try:
        found = [e for kind in ("error", "alert") for e in journal.read(home, may, kind, limit=MOST, named=False)["entries"]]
    except RuntimeError:
        return "The activity log could not be read."
    lines = [_line(e) for e in sorted(found, key=lambda e: -e["last"])[:MOST]]
    return "\n".join(["Newest errors and alerts, times in UTC:", *lines]) if lines else ""


def _line(e: dict) -> str:
    said = lambda v: {True: "yes", False: "no"}[v] if isinstance(v, bool) else v  # noqa: E731
    return "- " + ", ".join([e["code"], f"{e['count']}x", time.strftime("%Y-%m-%d %H:%M", time.gmtime(e["last"])), *([e["version"]] if e["version"] else []),
                             *([_model(e["printer"]["model"])] if e["printer"] else []), *(f"{k}={said(v)}" for k, v in e["fields"].items())])


# ---- what the person typed

_BYTE = r"(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)"               # never 01, so firmware 01.04.00.00 is no address
_EIGHT = r"(?<![\w.-])\d{4} ?\d{4}(?![\w-]|\.\d)"
_NEAR = r"\b(?:code|password|passcode|pin|access|lan|key)\b"
LOOKS = [(says, re.compile(p)) for says, p in (
    ("an IP address", rf"(?<![\w.]){_BYTE}(?:\.{_BYTE}){{3}}(?!\w|\.\d)"),
    ("a network name", r"(?i)\b[\w-]+\.(?:local|lan|internal|ts\.net)\b"),
    ("a network device's address", r"(?i)(?<![\w:-])[0-9a-f]{2}([:-])[0-9a-f]{2}(?:\1[0-9a-f]{2}){4}(?![\w:-])"),
    ("an email address", r"[^\s@]{1,64}@[^\s@]{1,190}\.[A-Za-z]{2,}"),
    ("a key or password", r"\b(?:msy_|sk-|gh[opsu]_|github_pat_|xox[abp]-|AKIA|AIza|eyJ)[\w-]{4,}|\bagent_[\w-]{20,}|\bBearer\s+\S{8,}|PRIVATE KEY-----"
                          r"|(?i:\b(?:password|passcode|secret|token|api[ _-]?key|access[ _-]?code)\s*[:=]\s*\S{4,})"
                          r"|(?<![\w-])(?=[\w-]*\d)(?=[\w-]*[a-z])(?=[\w-]*[A-Z])[\w-]{32,}"),
    ("a serial number", r"(?<![A-Za-z0-9])(?:(?=(?:[A-Za-z]*\d){4})(?=\d*[A-Za-z])[A-Za-z0-9]{12,31}|\d{12,31})(?![A-Za-z0-9])"),
    ("an access code", rf"(?is){_NEAR}.{{0,40}}?{_EIGHT}|{_EIGHT}.{{0,40}}?{_NEAR}"),
)]
_V6 = re.compile(r"(?<![\w:])[0-9A-Fa-f:]{6,39}(?![\w:])")


def look(text: str, admin: bool) -> list[str]:
    """What this seems to hold that shouldn't be public, in words. Never the thing itself."""
    found = [says for says, p in LOOKS if p.search(text)]
    if any(_is_v6(m[0]) for m in _V6.finditer(text)):
        found.append("an IP address")
    # Only an admin's text is compared with the saved codes and serial numbers. For anyone else the answer would let them guess a code, so they are
    # asked about every number that could be one.
    if not admin and re.search(_EIGHT, text):
        found.append("an access code")
    plain, tight = " ".join(text.split()).casefold(), re.sub(r"[\s:_-]", "", text).casefold()
    for name, p in printer.load_config()["printers"].items():
        for key, says in (("serial", "a serial number"), ("access_code", "an access code")) if admin else ():
            v = re.sub(r"[\s:_-]", "", str(p.get(key) or "")).casefold()
            if len(v) >= 4 and v in tight:
                found.append(says)
        if _whole(p.get("host"), plain):
            found.append("a printer's address")
        if _whole(name, plain) and not _only_a_model(name):
            found.append("a printer's name")
    return list(dict.fromkeys(found))


def _is_v6(s: str) -> bool:
    try:
        return ipaddress.ip_address(s).version == 6
    except ValueError:
        return False


def _whole(v, plain: str) -> bool:
    v = " ".join(str(v or "").split()).casefold()
    return bool(v) and re.search(rf"(?<!\w){re.escape(v)}(?!\w)", plain) is not None


def _only_a_model(name: str) -> bool:
    """Someone who calls their printer A1 gives nothing away."""
    return re.sub(r"^(bambu )?(lab )?", "", " ".join(name.split()).casefold()) in {p["tag"].casefold() for p in settings.PRINTERS.values()}


def _details(req: Request) -> dict:
    return details(req.app.home, req.app.may)


def _look(req: Request) -> dict:
    boxes = req.json().get("boxes")
    if not isinstance(boxes, dict) or not all(isinstance(v, str) for v in boxes.values()):
        raise ValueError("bad request")
    if sum(map(len, boxes.values())) > MOST_TEXT:
        raise ValueError("that is too much text")
    return {"found": [{"box": k, "looks": says} for k, v in boxes.items() for says in look(v, "admin" in req.app.may)]}


FEATURE = Feature("report", {"GET /api/report": _details, "POST /api/report/look": _look})
