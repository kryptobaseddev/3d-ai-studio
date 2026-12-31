"""The website in docs/site: it builds, says every change, and links to nothing that isn't there."""
import os
import re
import subprocess
import sys
from html import escape

import yaml

from studio3d.app.changelog import numbered, releases, together

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def test_the_website(tmp_path):
    subprocess.run([sys.executable, "-I", os.path.join(ROOT, "docs/site/build.py"), str(tmp_path)], check=True)
    pages = {p: (tmp_path / p).read_text(encoding="utf-8") for p in ("index.html", "changes.html")}
    for page, text in pages.items():
        assert "[[" not in text and "\u2014" not in text
        assert {"idea.yml", "problem.yml"} <= set(re.findall(r'/issues/new\?template=([\w.]+)"', text))
        for link in re.findall(r'(?:src|href|srcset)="([^"]+)"', text):
            if link.startswith("https://"):
                continue
            name, _, part = link.removeprefix("./").partition("#")
            assert not name or (tmp_path / name).is_file(), link
            assert not part or f'id="{part}"' in pages[name or ("index.html" if link.startswith("./") else page)], link
    with open(os.path.join(ROOT, "CHANGELOG.md"), encoding="utf-8") as f:
        want = releases(f.read())
    versions = re.findall(r'<details class="release"[^>]*><summary><span><small><b>([\d.]+)</b>', pages["changes.html"])        # none without git
    assert len(set(versions)) == len(versions) and versions == sorted(versions, key=lambda v: [int(n) for n in v.split(".")], reverse=True)
    assert all(pages["changes.html"].count(escape(r["title"])) for r in want) and pages["changes.html"].count("<li ") == sum(len(r["items"]) for r in want)


def test_the_forms_on_github():
    """Links fill the forms in by these ids: https://github.com/…/issues/new?template=problem.yml&version=…"""
    want = {"problem": ["happened", "expected", "steps", "version", "where", "printer", "browser", "details"], "idea": ["want", "why", "how"]}
    for name, ids in want.items():
        with open(os.path.join(ROOT, ".github/ISSUE_TEMPLATE", name + ".yml"), encoding="utf-8") as f:
            form = yaml.safe_load(f)
        fields = [b for b in form["body"] if b["type"] != "markdown"]
        assert [b["id"] for b in fields] == ids and form["name"] and form["description"]
        assert {b["type"] for b in fields} <= {"input", "textarea"}         # the kinds a link can fill in
        assert len({b["attributes"]["label"] for b in fields}) == len(ids)


def test_a_version_is_one_group_and_the_newest_is_first():
    """Two branches write their entries side by side and are merged in the other order; one merge brings several."""
    log = releases("## 2027-01-02 09:00 C\n- New: c\n## 2027-01-02 08:00 B\n- New: b\n## 2027-01-01 08:00 A\n- New: a\n## 2026-12-31 08:00 Old\n- New: o\n")
    first, second = {"version": "2027.1.1", "at": "2027-01-02T10:00:00Z"}, {"version": "2027.1.2", "at": "2027-01-02T11:00:00Z"}
    got = together(numbered(log, {"2027-01-02T09:00:00Z": first, "2027-01-02T08:00:00Z": second, "2027-01-01T08:00:00Z": second}))
    assert [[r["title"] for r in g] for g in got] == [["B", "A"], ["C"], ["Old"]]
    assert [len(g) for g in together(numbered(log, {}))] == [1, 1, 1, 1]
