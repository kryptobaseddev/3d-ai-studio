"""What a license lets someone do, in plain words. Never a guess: an unknown license says so."""
from __future__ import annotations

import re

from ..rust import either


@either
def explain(text: str | None) -> dict | None:
    """{name, sell, change, credit, plain}. True yes, False no, None unknown."""
    name = " ".join((text or "").split())[:200]
    if not name:
        return None
    t = re.sub(r"[^a-z0-9]+", " ", name.lower())
    words = set(t.split())

    def out(sell, change, credit):
        parts = ["You can print it for yourself."]
        parts.append("You can sell prints." if sell else "Don't sell prints of it.")
        if change is False:
            parts.append("Don't share changed versions.")
        elif change == "same":
            parts.append("Share changed versions under this same license.")
        if credit:
            parts.append("Name the creator when you share it.")
        return {"name": name, "sell": sell, "change": bool(change), "credit": credit, "plain": " ".join(parts)}

    if "public domain" in t or "cc0" in words:
        return out(True, True, False)
    if "creative commons" in t or "cc" in words or "attribution" in words or \
            "by" in words and words <= {"by", "nc", "nd", "sa", "1", "2", "3", "4", "0", "5", "intl", "international"}:
        nc = "noncommercial" in words or "non commercial" in t or "nc" in words
        nd = "noderivatives" in words or "noderivs" in words or "no derivatives" in t or "no derivs" in t or "nd" in words
        sa = "sharealike" in words or "share alike" in t or "sa" in words
        if "attribution" in words or "by" in words:
            return out(not nc, False if nd else "same" if sa else True, True)
    if "all rights reserved" in t or "standard digital file" in t:
        return {"name": name, "sell": False, "change": False, "credit": True,
                "share": False, "plain": "Print it for yourself only. Don't sell prints, and don't share the file or changed versions."}
    return {"name": name, "sell": None, "change": None, "credit": None,
            "plain": "Read this license on the model's page before you sell or share anything."}
