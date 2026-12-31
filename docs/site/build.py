"""Makes the website: python3 docs/site/build.py OUT. Needs nothing but Python. .github/workflows/site.yml puts it online."""
import importlib.util
import json
import shutil
import subprocess
import sys
from datetime import datetime
from html import escape
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
URL = "https://kryptobaseddev.github.io/bambuly/"
WORD = {"new": "New", "better": "Better", "fixed": "Fixed"}
FILES = {
    "docs/pictures": ("chat.webp", "templates.webp", "template.webp", "library.webp", "plate.webp", "filament.webp", "phone.webp"),
    "brand/identity": ("lockup-on-light.svg", "lockup-on-dark.svg"),
    "brand/fonts": ("outfit-latin-wght-normal.woff2", "Outfit-OFL.txt"),
    "web/public": ("icon.svg", "icon-180.png", "share.jpg"),
    "docs/site": ("site.css", "site.js"),
}


def load(path: str):
    spec = importlib.util.spec_from_file_location(Path(path).stem, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def releases() -> list[dict]:
    try:
        notes = load("bin/version.py").versions()[2]
    except (OSError, subprocess.CalledProcessError):          # a folder without git: no numbers
        notes = {}
    log = load("harness/studio3d/app/changelog.py")
    return log.numbered(log.releases((ROOT / "CHANGELOG.md").read_text(encoding="utf-8")), notes)


def when(at: str) -> str:
    t = datetime.fromisoformat(at)
    return f'<time datetime="{at}">{t:%B} {t.day}, {t.year}, {t:%H:%M} UTC</time>'


def stamp(r: dict) -> str:
    return f'<small>{"<b>" + r["version"] + "</b> " if r["version"] else ""}{when(r["out"])}</small>'


def one(r: dict, is_open: bool) -> str:
    items = "".join(f'<li data-kind="{i["kind"]}"><span class="change {i["kind"]}">{WORD[i["kind"]]}</span><p>'
                    f'{"<b>" + escape(i["name"]) + "</b> " if i["name"] else ""}{escape(i["text"])}</p></li>' for i in r["items"])
    return f'<details class="release"{" open" if is_open else ""}><summary><span>{stamp(r)}<strong>{escape(r["title"])}</strong></span></summary><ul>{items}</ul></details>'


def build(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for folder, names in FILES.items():
        for name in names:
            shutil.copy(ROOT / folder / name, out / name)
    brand, found = json.loads((ROOT / "harness/studio3d/app/brand.json").read_text(encoding="utf-8")), releases()
    fill = {
        "NAME": escape(brand["name"]), "TAGLINE": escape(brand["tagline"]).replace(" it", "&nbsp;it"), "URL": URL,
        "LATEST": "".join(f'<li><a href="changes.html">{escape(r["title"])}</a>{stamp(r)}</li>' for r in found[:3]),
        "CHANGES": "".join(one(r, n == 0) for n, r in enumerate(found)),
    }
    for page in ("index.html", "changes.html"):
        text = (HERE / page).read_text(encoding="utf-8")
        for part in ("head", "top", "foot"):
            text = text.replace(f"[[{part}]]", (HERE / f"{part}.part.html").read_text(encoding="utf-8"))
        for k, v in fill.items():
            text = text.replace(f"[[{k}]]", v)
        (out / page).write_text(text, encoding="utf-8")


if __name__ == "__main__":
    build(Path(sys.argv[1]))
