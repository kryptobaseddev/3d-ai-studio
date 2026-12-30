"""Meshy's v2 API: a photo or words -> an organic shape. Spends the person's Meshy credits.

v2 because Meshy switches v1 off on 2027-03-15. Shape only, no textures: colour can't be
printed from a texture, and it costs 10 credits more. https://docs.meshy.ai/en/api/v2/image-to-3d
"""
from __future__ import annotations

import base64
import json
import os
import time
import urllib.error
import urllib.request

from . import keys

BASE = "https://api.meshy.ai"
CREDITS = 20          # one mesh without textures on the current model


def _base() -> str:
    return os.environ.get("STUDIO3D_MESHY_URL", BASE)


def _http(method: str, path: str, payload: dict | None = None) -> dict:
    key = keys.get("meshy")
    if not key:
        raise RuntimeError("Meshy isn't connected. The person can add a Meshy key in settings.")
    req = urllib.request.Request(_base() + path, method=method,
                                 data=json.dumps(payload).encode() if payload is not None else None,
                                 headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            return json.loads(r.read())
    except urllib.error.HTTPError as e:
        plain = {401: "Meshy didn't accept the key.", 402: "Meshy says there aren't enough credits, or the plan has no API access.",
                 403: "Meshy's content rules blocked this picture or description.",
                 429: "Meshy is busy; try again in a minute."}
        detail = e.read()[:300].decode("utf-8", "replace").replace(key, "[key]")
        raise RuntimeError(plain.get(e.code) or f"Meshy refused the request ({e.code}): {detail}") from None


def balance() -> int | None:
    try:
        b = _http("GET", "/openapi/v2/balance")
        return b.get("balance")
    except (RuntimeError, OSError, ValueError):
        return None


def start(photo: str | None, words: str | None) -> str:
    """Spends credits. Never retried here: a lost reply may still have been charged."""
    body: dict = {"ai_model": "latest", "should_texture": False, "target_formats": ["glb"],
                  "should_remesh": True, "target_polycount": 200_000}
    if photo:
        with open(photo, "rb") as f:
            body["image_url"] = "data:image/jpeg;base64," + base64.b64encode(f.read()).decode()
        path = "/openapi/v2/image-to-3d"
    else:
        body["prompt"] = (words or "")[:800]
        path = "/openapi/v2/text-to-3d"
    try:
        r = _http("POST", path, body)
    except (OSError, ValueError) as e:
        raise RuntimeError("The connection to Meshy dropped while starting. It may have been charged: check "
                           f"meshy.ai before trying again ({type(e).__name__}).") from None
    task = r.get("id") or r.get("result")
    if not isinstance(task, str):
        raise RuntimeError("Meshy started something but gave no task number; check meshy.ai.")
    return task


def wait(task: str, save_to: str, progress=lambda pct: None, stopped=lambda: False,
         timeout: float = 900, every: float = 5) -> str:
    """Wait for a task and download its GLB. Free, and safe to call again."""
    if not task.replace("-", "").isalnum():
        raise ValueError("that isn't a Meshy task number")
    end, misses = time.monotonic() + timeout, 0
    while True:
        try:
            t = _http("GET", f"/openapi/v2/tasks/{task}")
            misses = 0
        except (OSError, ValueError):
            misses += 1
            if misses > 5:
                raise RuntimeError("Meshy stopped answering. Nothing is lost: continue the same task later.") from None
            t = {}
        st = t.get("status")
        if st == "SUCCEEDED":
            break
        if st in ("FAILED", "CANCELED", "EXPIRED"):
            why = (t.get("task_error") or {}).get("message") or st.lower()
            raise RuntimeError(f"Meshy couldn't make it: {why}")
        if stopped():
            raise RuntimeError("Stopped. The Meshy task carries on and can be picked up later.")
        if time.monotonic() > end:
            raise RuntimeError("Meshy is taking unusually long. Continue the same task later; it won't be charged twice.")
        progress(int(t.get("progress") or 0))
        time.sleep(every)
    url = ((t.get("output") or {}).get("model_urls") or {}).get("glb")
    if not url or not url.startswith(("https://", _base())):
        raise RuntimeError("Meshy finished but gave no model file.")
    with urllib.request.urlopen(url, timeout=120) as r, open(save_to, "wb") as f:   # signed link: no key sent
        while chunk := r.read(1 << 20):
            f.write(chunk)
    return save_to
