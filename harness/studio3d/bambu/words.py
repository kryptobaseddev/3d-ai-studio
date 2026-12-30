"""What a printer's problem codes mean, in Bambu's own words. Read from the Bambu Studio on this computer, which has a list for each
printer model, named after the start of its serial number. Without it, only the code is shown."""
from __future__ import annotations

import functools
import json
import os
import re


def _folder() -> str | None:
    base = os.environ.get("STUDIO3D_BBL_PROFILES") or "/Applications/BambuStudio.app/Contents/Resources/profiles/BBL"
    d = os.path.join(os.path.dirname(os.path.dirname(base)), "hms")
    return d if os.path.isdir(d) else None


@functools.lru_cache(8)
def _all(folder: str, model: str) -> dict[str, str]:
    try:
        with open(os.path.join(folder, f"hms_en_{model}.json"), encoding="utf-8") as f:
            data = json.load(f)["data"]
        return {str(x["ecode"]).upper(): x["intro"] for part in ("device_hms", "device_error") for x in (data.get(part) or {}).get("en") or [] if x.get("intro")}
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return {}


def explain(code: str, serial: str | None) -> str | None:
    folder = _folder()
    if not folder or not re.fullmatch(r"[0-9A-Z]{3}", (serial or "")[:3]):
        return None
    said = _all(folder, serial[:3]).get(re.sub(r"[^0-9A-F]", "", code.upper()))
    if not said:
        return None
    said = re.sub(r"\s*(For details, )?(please )?scan the QR code[^.]*\.", "", said, flags=re.I)      # that code is on the printer's screen
    return " ".join(said.split()) or None
