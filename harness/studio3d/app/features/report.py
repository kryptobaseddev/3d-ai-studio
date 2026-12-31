"""What a problem report may say about this app, and a last look at what the person typed. docs/APP.md, "Reports and ideas".

details() is put together from an allow-list: numbers, fixed words and strict patterns. It never cuts things out of raw text. look() only answers which
box seems to hold something private. Neither keeps, logs or sends anything: the person's own browser opens GitHub, after they have read every word."""
from __future__ import annotations

import ipaddress
import os
import re
import threading
import time
from collections import deque

from ... import journal
from ...easy import printer, settings
from ..server import in_container
from ..web import Feature, Request

MOST = 20                           # errors and alerts in one report
MOST_TEXT, MOST_BODY = 20_000, 150_000
LOOKS_A_MINUTE = 30                 # for each person
MOST_CODES = 10                     # numbers in one text that are compared with a saved access code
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
# Anyone signed in may ask, so no text may take long: repeats are bounded, and what looks at a whole word starts only where one starts.

_BYTE = r"(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)"               # never 01, so firmware 01.04.00.00 is no address
_IS_NOT = r"(?!(?:wrong|not|right|correct|incorrect|needed|required|refused|rejected|asked|empty|missing|invalid|accepted|changed|hidden|shown|set|too|the|an?|in|on|still|never|always|now)\b)"
_TOLD = rf"[ \t]{{0,5}}(?:[:=][ \t]{{0,5}}|(?:is|was)[ \t]{{1,5}}{_IS_NOT})[^\s:=]"
LOOKS = [(says, re.compile(p)) for says, p in (
    ("a network name", r"(?i)(?<![\w-])[\w-]{1,63}\.(?:local|localdomain|lan|internal|home\.arpa|ts\.net)\b(?!\()|\bfritz\.box\b"
                       r"|https?://(?!localhost\b)[a-z0-9-]{1,63}(?![\w-]|\.\w)"
                       rf"|\b(?:ssid|(?:wi-?fi|network)(?: network)? name){_TOLD}|\b(?:ssid|wi-?fi)(?: network)? (?:(?:called|named) \S|[\"“'])"),
    ("a network name", rf"(?i:\bssid)[ \t]{{1,5}}(?i:{_IS_NOT})(?!Bambu)(?=[^\sA-Z0-9]{{0,30}}[A-Z0-9])[^\s]{{3}}"),
    ("a network device's address", r"(?i)(?<![\w:-])[0-9a-f]{2}([:-])[0-9a-f]{2}(?:\1[0-9a-f]{2}){4}(?![\w:-])"),
    ("an email address", r"[\w.+-]@[\w-]{1,63}(?:\.[\w-]{1,63}){0,5}\.[A-Za-z]{2}"),
    ("a key or password", r"\b(?:msy_|sk-|gh[opsu]_|github_pat_|xox[abp]-|AKIA|AIza|eyJ|[sr]k_(?:live|test)_|hf_)[\w-]{4}|\bagent_[\w-]{20}|\bBearer\s{1,5}\S{8}|PRIVATE KEY-----"
                          r"|://[^\s/:@]{1,64}:[^\s/@]{1,64}@"
                          rf"|(?i:\b(?:password|passcode|passwd|pwd?|secret|token|api[ _-]?key){_TOLD})"
                          # said without "is": then it must look like one, with letters and digits
                          r"|(?i:\b(?:password|passcode|passwd|pwd?)[ \t]{1,5}(?!v?\d{1,4}\.)(?=[^\s\d]{0,30}\d)(?=[^\sa-z]{0,30}[a-z])[^\s]{6})"),
    ("an access code", rf"(?i)\baccess[ _-]?code(?:{_TOLD}|[ \t]{{1,5}}(?=[a-z]{{0,11}}\d)(?=\d{{0,11}}[a-z])[a-z0-9]{{6,16}}(?![a-z0-9]))"),
    ("a folder of your NAS", r"(?<!\w)/volume\d{1,2}/[^\s/]"),
    ("a folder with someone's name", r"(?<!\w)/(?:Users|home)/(?!Shared\b|(?:node|app|user|root|pi|runner)\b)[^\s/<]|(?i:\b[a-z]:\\Users\\(?!Public\b)[^\s\\<])"),
)]
_V4, _V6 = re.compile(rf"(?<![\w.]){_BYTE}(?:\.{_BYTE}){{3}}(?!\w|\.\d)"), re.compile(r"(?<![\w:])[0-9A-Fa-f:]{6,39}(?![\w:])")
_VERSION = r"(?:version|firmware|studio|slicer|release)"
_JUST_AFTER = re.compile(rf"(?i)(?:{_VERSION}(?: (?:is|was|number))?|\bver\.?)[ :=]{{0,3}}v?$")
_NAMED = re.compile(r"\b(?!(?:IP|Address|Host|Server|Open|Ping|At|From|To|Use|On|My|The|And|Printer|Router|Gateway|DNS)\b)[A-Z][A-Za-z]{2,30} v?$")
_UUID = re.compile(r"(?i)(?<![\w-])[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}(?![\w-])")
_DATE = r"20\d\d(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])"
_TIMES = re.compile(rf"{_DATE}(?:T?\d{{4}}(?:\d\d)?Z?)?")
_ERROR = re.compile(r"[01][0-9A-F]00[0-9A-F]{4}(?:[0-9A-F]{8})?")          # what a printer calls a problem, such as 0300 8000
_EIGHT = re.compile(r"(?<![\w.-])(?<!\d{4} )\d{4} ?\d{4}(?![\w-]|\.\d| \d{4}\b)")
_CODE = re.compile(r"(?i)\b(?:access|password|passcode|pin|lan)\b")
_MAYBE = re.compile(r"(?i)\b(?:code|key)\b")


def look(text: str, admin: bool) -> list[str]:
    """What this seems to hold that shouldn't be public, in words. Never the thing itself."""
    text = _UUID.sub(" ", text)
    found = ["an IP address"] if any(_is_v6(m[0]) for m in _V6.finditer(text)) or any(_is_v4(text, m) for m in _V4.finditer(text)) else []
    found += [says for says, p in LOOKS if p.search(text)]
    words = re.findall(r"[A-Za-z0-9]+", text)
    if any(_is_key(w) for w in words):
        found.append("a key or password")
    if any(_is_serial(w) for w in words):
        found.append("a serial number")
    if any(_is_code(text, m) for m in _EIGHT.finditer(text)):
        found.append("an access code")
    # for anyone but an admin the answer would tell what the printers are called and where they are
    return list(dict.fromkeys(found + (_saved(text, words) if admin else [])))


def _is_v4(text: str, m: re.Match) -> bool:
    """Programs have versions of four numbers too. Bambu Studio 2.4.0.70 is one."""
    before = text[max(0, m.start() - 60):m.start()].rpartition("\n")[2]
    if _JUST_AFTER.search(before):
        return False
    named = _NAMED.search(before) and int(m[0].partition(".")[0]) < 30
    return not ipaddress.ip_address(m[0]).is_global or not (named or re.search(rf"(?i){_VERSION}\b", before))


def _is_v6(s: str) -> bool:
    try:
        return ipaddress.ip_address(s).version == 6
    except ValueError:
        return False


def _is_key(w: str) -> bool:
    return len(w) >= 24 and any(c.isdigit() for c in w) and any(c.islower() for c in w) and any(c.isupper() for c in w)


def _is_serial(w: str) -> bool:
    if not 12 <= len(w) <= 31 or _TIMES.fullmatch(w) or _ERROR.fullmatch(w):
        return False
    return len(w) >= 14 if w.isdigit() else sum(c.isdigit() for c in w) >= 4


def _is_code(text: str, m: re.Match) -> bool:
    code, before, after = m[0].replace(" ", ""), text[max(0, m.start() - 40):m.start()], text[m.end():m.end() + 40]
    if _TIMES.fullmatch(code):
        return False
    if _ERROR.fullmatch(code):                     # still a code when that is what they call it
        return bool(_CODE.search(before)) and not re.search(r"(?i)\berror\b", before)
    return any(p.search(x) for p in (_CODE, _MAYBE) for x in (before, after))


def _saved(text: str, words: list[str]) -> list[str]:
    """Is one of this app's own values in it? With many numbers that could be a code the answer is always yes, so nobody can search for one this way."""
    found, plain = [], " ".join(text.split()).casefold()
    tried = {w.casefold() for w in words} | {m[0].replace(" ", "") for m in _EIGHT.finditer(text)}
    for name, p in printer.load_config()["printers"].items():
        serial, code = (re.sub(r"[\s:_-]", "", str(p.get(k) or "")).casefold() for k in ("serial", "access_code"))
        if len(serial) >= 4 and re.search(r"(?<![^\W_])" + r"[\s:_-]?".join(map(re.escape, serial)) + r"(?![^\W_])", plain):
            found.append("a serial number")
        if len(code) >= 4 and (code in tried or sum(len(w) == len(code) and not w.isalpha() for w in tried) > MOST_CODES):
            found.append("an access code")
        if _whole(p.get("host"), plain):
            found.append("a printer's address")
        if _whole(name, plain) and not _only_a_model(name):
            found.append("a printer's name")
    return found


def _whole(v, plain: str) -> bool:
    v = " ".join(str(v or "").split()).casefold()
    return bool(v) and re.search(rf"(?<!\w){re.escape(v)}(?!\w)", plain) is not None


def _only_a_model(name: str) -> bool:
    """Someone who calls their printer A1 gives nothing away."""
    return re.sub(r"^(bambu )?(lab )?", "", " ".join(name.split()).casefold()) in {p["tag"].casefold() for p in settings.PRINTERS.values()}


_looks: dict[str, deque] = {}                  # when each person asked, in the last minute
_counting = threading.Lock()


def _not_too_often(home: str) -> None:
    now = time.monotonic()
    with _counting:
        for who in [w for w, at in _looks.items() if now - at[-1] >= 60]:
            del _looks[who]
        mine = _looks.setdefault(home, deque(maxlen=LOOKS_A_MINUTE))
        if len(mine) == LOOKS_A_MINUTE and now - mine[0] < 60:
            raise ValueError("this was checked many times. Wait a minute")
        mine.append(now)


def _details(req: Request) -> dict:
    return details(req.app.home, req.app.may)


def _look(req: Request) -> dict:
    _not_too_often(req.app.home)
    if len(req.body) > MOST_BODY:
        raise ValueError("that is too much text")
    boxes = req.json().get("boxes")
    if not isinstance(boxes, dict) or not all(isinstance(v, str) for v in boxes.values()):
        raise ValueError("bad request")
    if sum(map(len, [*boxes, *boxes.values()])) > MOST_TEXT:
        raise ValueError("that is too much text")
    return {"found": [{"box": k, "looks": says} for k, v in boxes.items() for says in look(v, "admin" in req.app.may)]}


FEATURE = Feature("report", {"GET /api/report": _details, "POST /api/report/look": _look})
