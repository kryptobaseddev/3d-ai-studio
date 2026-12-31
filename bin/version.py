"""The version number of every commit on main: year.month.count, where the count starts again each month. docs/UPDATES.md.

It is worked out from git alone. So nobody picks it, two merges never get the same one, and the image and the website agree.
python3 bin/version.py prints what the image carries as version.json; with --labels, the same as labels on the image."""
from __future__ import annotations

import json
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NOTES = "bambuly.notes"          # the label. harness/studio3d/app/features/updates.py reads it
# These were written down afterwards, all in one merge. Every later entry belongs to the merge that brought it.
BEFORE = {
    "2026-12-30T21:53:00Z": "71187959934ae3b0189eed5156164ceb588b84a1", "2026-12-30T20:37:00Z": "0ad82b9c1a19e523787084b1ed06d740a6f415a4",
    "2026-12-30T18:21:00Z": "fb0673db3d6552396e59c69f2ec77cf8a232c93a", "2026-12-30T17:25:00Z": "1883c4e48d33539e755ee6ee5ffd33517309dab2",
    "2026-12-30T11:13:00Z": "bb9547cd458992ba4d5e6c39bff8b868f115314b", "2026-12-30T09:19:00Z": "8f0c2a38cff1d9cfa629263069985682004002da",
    "2026-12-30T08:11:00Z": "0ad6bd867e270fd129734949580f94177e00b919",
}


def _git(*a: str) -> str:
    return subprocess.run(["git", "-C", str(ROOT), "-c", "log.showSignature=false", *a], capture_output=True, text=True, check=True, encoding="utf-8").stdout


def number(commits: list[tuple[str, str]]) -> dict[str, dict]:
    """Oldest first: (commit, time) to its version. A commit with an earlier clock than the one before stays in that one's month."""
    out, month, n = {}, (0, 0), 0
    for sha, at in commits:
        t = datetime.fromisoformat(at).astimezone(timezone.utc)
        if (t.year, t.month) > month:
            month, n = (t.year, t.month), 0
        n += 1
        out[sha] = {"version": f"{month[0]}.{month[1]}.{n}", "at": f"{t:%Y-%m-%dT%H:%M:%SZ}"}
    return out


def versions() -> tuple[str, dict[str, dict], dict[str, dict]]:
    """This commit, the version of every one before it, and the version that brought each entry of CHANGELOG.md, newest first."""
    if _git("rev-parse", "--is-shallow-repository").strip() != "false":
        raise SystemExit("The version number needs the whole history: fetch-depth: 0")
    lines = _git("log", "--first-parent", "--reverse", "--format=%H %cI").split("\n")
    all_ = number([tuple(x.split(" ")) for x in lines if x])
    notes, sha = {}, ""
    for line in _git("log", "--first-parent", "--diff-merges=first-parent", "-p", "--reverse", "--no-color", "--no-ext-diff", "--format=commit %H", "--", "CHANGELOG.md").split("\n"):
        if m := re.fullmatch(r"commit ([0-9a-f]{40})", line):
            sha = m[1]
        elif m := re.match(r"\+## (\d{4}-\d\d-\d\d) (\d\d:\d\d) ", line):
            at = f"{m[1]}T{m[2]}:00Z"
            notes.setdefault(at, all_.get(BEFORE.get(at, sha), all_[sha]))
    return _git("rev-parse", "HEAD").strip(), all_, dict(sorted(notes.items(), reverse=True))


if __name__ == "__main__":
    head, every, brought = versions()
    if "--labels" in sys.argv:                  # no quotes or commas: the build takes those apart
        print(f"org.opencontainers.image.version={every[head]['version']}")
        print(f"{NOTES}=" + " ".join(f"{k}={v['version']}/{v['at']}" for k, v in list(brought.items())[:100]))
    else:
        print(json.dumps({"revision": head, "at": f"{datetime.now(timezone.utc):%Y-%m-%dT%H:%M:%SZ}", "version": every[head]["version"], "notes": brought}))
