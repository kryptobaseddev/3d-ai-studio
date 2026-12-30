"""Links, labels and NFC tag contents for a spool.

A tag or label holds a plain web link to the spool's page. An iPhone XS or later opens such a
tag with no app; so does Android. The optional second record follows the simple OpenSpool
format, so other people's readers can use the tag too.

Bambu's own tags are signed by Bambu. Nobody else can make one the printer accepts, so our
tags are for people and phones: they never make the AMS recognize a spool by itself.
"""
from __future__ import annotations

import json
import re
from urllib.parse import urlparse

from . import store
from ..rust import either


@either
def link_base(value: str | None = None) -> str | None:
    """The address phones use for this app. Saved, because it ends up on every tag."""
    if value is None:
        return store.meta("link_base")
    value = str(value).strip().rstrip("/")
    u = urlparse(value)
    if u.scheme not in ("http", "https") or not u.hostname or u.path or u.query or u.fragment or u.username or len(value) > 120:
        raise ValueError("the address must look like http://my-mac.local:8765")
    if u.hostname in ("localhost", "127.0.0.1", "::1"):
        raise ValueError("phones cannot open localhost; use this computer's name on your network, like http://my-mac.local:8765")
    return store.meta("link_base", value)


def link(spool: dict, base: str | None = None) -> str:
    base = base or link_base()
    if not base:
        raise ValueError("first set the address phones should open, so tags and labels point somewhere")
    return f"{base}/s/{spool['key']}"


def key_in(text: str) -> str | None:
    """The spool key in one of our own links, as a scan of a label gives it."""
    m = re.search(r"^https?://[^/?#]+/s/([0-9a-f]{10}k)$", text)
    return m[1] if m else None


def openspool(spool: dict) -> dict:
    return {"protocol": "openspool", "version": "1.0", "type": spool["material"],
            "color_hex": spool["color"].lstrip("#"), "brand": spool["brand"] or "Generic"}


def _record(first: bool, last: bool, tnf: int, kind: bytes, payload: bytes) -> bytes:
    short = len(payload) < 256
    head = (0x80 if first else 0) | (0x40 if last else 0) | (0x10 if short else 0) | tnf
    size = bytes([len(payload)]) if short else len(payload).to_bytes(4, "big")
    return bytes([head, len(kind)]) + size + kind + payload


def ndef(url: str, extra: dict | None = None) -> bytes:
    """The NDEF message for a tag. The link comes first: iPhones open the first link they find."""
    code, rest = (4, url[8:]) if url.startswith("https://") else (3, url[7:]) if url.startswith("http://") else (0, url)
    out = _record(True, extra is None, 1, b"U", bytes([code]) + rest.encode())
    if extra is not None:
        out += _record(False, True, 2, b"application/json", json.dumps(extra, separators=(",", ":")).encode())
    return out


# room for user data in the common sticker types, less 2-4 bytes of wrapping and an end marker
ROOM = {"NTAG213": 144, "NTAG215": 504, "NTAG216": 888}


@either
def tag(ref, base: str | None = None) -> dict:
    s = store.get(ref)
    url = link(s, base)
    full = ndef(url, openspool(s))
    need = len(full) + (3 if len(full) < 255 else 5)
    return {"spool": s["id"], "url": url, "json": openspool(s), "ndef_hex": full.hex(), "bytes": need,
            "fits": [k for k, room in ROOM.items() if need <= room],
            "link_only_fits": [k for k, room in ROOM.items() if len(ndef(url)) + 3 <= room]}
