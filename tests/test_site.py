"""The website in docs/site: it builds, says every change, and links to nothing that isn't there."""
import os
import re
import subprocess
import sys

from studio3d.app.changelog import releases

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def test_the_website(tmp_path):
    subprocess.run([sys.executable, "-I", os.path.join(ROOT, "docs/site/build.py"), str(tmp_path)], check=True)
    pages = {p: (tmp_path / p).read_text(encoding="utf-8") for p in ("index.html", "changes.html")}
    for page, text in pages.items():
        assert "[[" not in text and "\u2014" not in text
        for link in re.findall(r'(?:src|href|srcset)="([^"]+)"', text):
            if link.startswith("https://"):
                continue
            name, _, part = link.removeprefix("./").partition("#")
            assert not name or (tmp_path / name).is_file(), link
            assert not part or f'id="{part}"' in pages[name or ("index.html" if link.startswith("./") else page)], link
    with open(os.path.join(ROOT, "CHANGELOG.md"), encoding="utf-8") as f:
        want = releases(f.read())
    assert pages["changes.html"].count('class="release"') == len(want) and pages["changes.html"].count("<li ") == sum(len(r["items"]) for r in want)
