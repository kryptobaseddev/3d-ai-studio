"""Meshy's v2 API: a photo or words -> an organic shape. Spends the person's Meshy credits.

v2 because Meshy switches v1 off on 2027-03-15. Shape only, no textures: color can't be
printed from a texture, and it costs 10 credits more. https://docs.meshy.ai/en/api/v2/image-to-3d
"""
from __future__ import annotations

import base64
import contextlib
import json
import os
import tempfile
import threading
import time
import urllib.error
import urllib.request

from .. import keep
from ..rust import either
from . import keys

BASE = "https://api.meshy.ai"
CREDITS = 20          # one mesh without textures on the current model
PICTURE_MODEL, PICTURE = "nano-banana-3", 4          # and its credits, from docs.meshy.ai/en/api/pricing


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
        with keys.ask(req, timeout=60) as r:
            return json.loads(r.read())
    except urllib.error.HTTPError as e:
        plain = {401: "Meshy didn't accept the key.", 402: "Meshy says there aren't enough credits, or the plan has no API access.",
                 403: "Meshy's content rules blocked this picture or description.",
                 429: "Meshy is busy; try again in a minute."}
        detail = e.read()[:300].decode("utf-8", "replace").replace(key, "[key]")
        raise RuntimeError(plain.get(e.code) or f"Meshy refused the request ({e.code}): {detail}") from None


@either
def balance() -> int | None:
    try:
        b = _http("GET", "/openapi/v2/balance")
        return b.get("balance")
    except (RuntimeError, OSError, ValueError):
        return None


# ---- the moment between paying and having the task's number written down. An update must not fall into it

_lock, _held, _paying, _paid = threading.Lock(), False, 0, float("-inf")


@either
def hold(on: bool) -> None:
    """While on, nothing new is paid for: the app is about to be replaced by a newer one."""
    global _held
    with _lock:
        _held = on


@either
def unfinished() -> bool:
    with _lock:
        return _paying > 0 or time.monotonic() - _paid < 3        # the answer is on its way to the chat's own files


@contextlib.contextmanager
def paying():
    """Around every call that spends credits, until what it gave back is kept."""
    global _paying, _paid
    with _lock:
        if _held:
            raise RuntimeError("The app is being updated, so nothing was sent to Meshy or charged. Try again in a minute.")
        _paying += 1
    try:
        yield
    finally:
        with _lock:
            _paying, _paid = _paying - 1, time.monotonic()


@either
def start(photo: str | None, words: str | None) -> str:
    """Spends credits: call it inside `paying`. Never retried here: a lost reply may still have been charged."""
    body: dict = {"ai_model": "latest", "should_texture": False, "target_formats": ["glb"],
                  "should_remesh": True, "target_polycount": 200_000}
    if photo:
        with open(photo, "rb") as f:
            body["image_url"] = "data:image/jpeg;base64," + base64.b64encode(f.read()).decode()
        path = "/openapi/v2/image-to-3d"
    else:
        body["prompt"] = (words or "")[:800]
        path = "/openapi/v2/text-to-3d"
    return _start(path, body)


@either
def start_picture(words: str, photo: str | None = None) -> str:
    """Spends credits, inside `paying`: a new picture, or a changed one."""
    body: dict = {"ai_model": PICTURE_MODEL, "prompt": words[:2000], "aspect_ratio": "1:1", "background": "opaque"}
    if photo:
        with open(photo, "rb") as f:
            body["reference_image_urls"] = ["data:image/jpeg;base64," + base64.b64encode(f.read()).decode()]
    return _start("/openapi/v2/image-to-image" if photo else "/openapi/v2/text-to-image", body)


def _start(path: str, body: dict) -> str:
    try:
        r = _http("POST", path, body)
    except (OSError, ValueError) as e:
        raise RuntimeError("The connection to Meshy dropped while starting. It may have been charged: check "
                           f"meshy.ai before trying again ({type(e).__name__}).") from None
    task = r.get("id") or r.get("result")
    if not task or not isinstance(task, str):
        raise RuntimeError("Meshy started something but gave no task number; check meshy.ai.")
    return task


def wait(task: str, save_to: str, progress=lambda pct: None, stopped=lambda: False,
         timeout: float = 900, every: float = 5) -> str:
    """Wait for a task and download its GLB. Free, and safe to call again."""
    url = ((_finished(task, progress, stopped, timeout, every).get("output") or {}).get("model_urls") or {}).get("glb")
    _download(url, "model file", save_to)
    return save_to


def wait_picture(task: str, stopped=lambda: False, timeout: float = 300, every: float = 3) -> bytes:
    urls = (_finished(task, lambda p: None, stopped, timeout, every).get("output") or {}).get("image_urls") or [None]
    with tempfile.TemporaryDirectory() as d:
        _download(urls[0], "picture", os.path.join(d, "picture"), 30 << 20)
        with open(os.path.join(d, "picture"), "rb") as f:
            return f.read()


@either
def _download(url: str | None, what: str, to: str, most: int = 400 << 20) -> None:
    if not isinstance(url, str) or not url.startswith(("https://", _base() + "/")):
        raise RuntimeError(f"Meshy finished but gave no {what}.")
    try:
        with urllib.request.urlopen(url, timeout=120) as r:                        # signed link: no key sent
            data = r.read(most + 1)
    except OSError:
        raise RuntimeError(f"The {what} is made, but downloading it failed. Continue the same task to try again for free.") from None
    if len(data) > most:
        raise RuntimeError(f"Meshy's {what} is too big.")
    keep.write(to, data)


@either
def _look(task: str) -> dict | None:
    """How a task is doing. None when Meshy couldn't be reached this time."""
    if not (task.isascii() and task.replace("-", "").isalnum()):
        raise ValueError("that isn't a Meshy task number")
    try:
        return _http("GET", f"/openapi/v2/tasks/{task}")
    except (OSError, ValueError):
        return None


def _finished(task: str, progress, stopped, timeout: float, every: float) -> dict:
    end, misses = time.monotonic() + timeout, 0
    while True:
        t = _look(task)
        misses = 0 if t else misses + 1
        if misses > 5:
            raise RuntimeError("Meshy stopped answering. Nothing is lost: continue the same task later.")
        t = t or {}
        st = t.get("status")
        if st == "SUCCEEDED":
            return t
        if st in ("FAILED", "CANCELED", "EXPIRED"):
            why = (t.get("task_error") or {}).get("message") or st.lower()
            raise RuntimeError(f"Meshy couldn't make it: {why}")
        if stopped():
            raise RuntimeError("Stopped. The Meshy task carries on and can be picked up later.")
        if time.monotonic() > end:
            raise RuntimeError("Meshy is taking unusually long. Continue the same task later; it won't be charged twice.")
        progress(int(t.get("progress") or 0))
        time.sleep(every)
