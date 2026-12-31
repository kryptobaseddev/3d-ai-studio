"""The website in docs/site: it builds, says every change, and links to nothing that isn't there."""
import os
import re
import subprocess
import sys

import yaml

from studio3d.app.changelog import releases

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
    assert pages["changes.html"].count('class="release"') == len(want) and pages["changes.html"].count("<li ") == sum(len(r["items"]) for r in want)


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
