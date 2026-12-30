"""Service keys, typed by the person into the app. Values never leave this module except to
the service they belong to: `status()` is what the page and the agent see."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import time
import urllib.error
import urllib.request

from ..profiles import config_dir

# the chat always uses the newest Opus. This one is for when Claude's list can't be read; chat.server.ts has the same
KNOWN = {"id": "claude-opus-5-6", "name": "Claude Opus 5.6"}
_newest: dict[str, tuple[float, dict]] = {}          # by key hash
BLENDER_MCP = "mcp-for-blender@2.7.1"
SERVICES = {"claude": "ANTHROPIC_API_KEY", "meshy": "MESHY_API_KEY", "thingiverse": "THINGIVERSE_TOKEN"}
PREFIX = {"claude": "sk-ant-", "meshy": "msy_", "thingiverse": ""}


def _path() -> str:
    return os.path.join(config_dir(), "maker.json")


def _load() -> dict:
    try:
        with open(_path(), encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return {}


def _save(cfg: dict) -> None:
    fd = os.open(_path(), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(cfg, f, indent=2)
    os.chmod(_path(), 0o600)


class Refused(ValueError):
    """The service answered, and it doesn't want this key."""


def _ask(url: str, headers: dict) -> dict:
    with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=10) as r:
        return json.loads(r.read())


def _models(key: str) -> list[dict]:
    return _ask(os.environ.get("ANTHROPIC_BASE_URL", "https://api.anthropic.com") + "/v1/models?limit=1000",
                {"x-api-key": key, "anthropic-version": "2023-06-01"}).get("data") or []


def _pick(models: list[dict]) -> dict | None:
    """The newest Opus this key can use. The list says which line a model is in; don't guess it from the id."""
    opus = [m for m in models if m.get("line") == "opus" and m.get("lifecycle", "active") == "active"]
    m = max(opus, key=lambda m: m.get("created_at") or "", default=None)
    return m and {"id": m["id"], "name": m.get("display_name") or m["id"]}


def model(key: str) -> dict:
    """-> {id, name}. Looked up once an hour; a failed look-up keeps the last answer."""
    who = hashlib.sha256(key.encode()).hexdigest()
    at, had = _newest.get(who, (0, None))
    if had and time.time() - at < 3600:
        return had
    try:
        new = _pick(_models(key)) or had or KNOWN
    except (OSError, ValueError):
        return had or KNOWN
    _newest[who] = (time.time(), new)
    return new


def test(service: str, key: str | None = None) -> dict:
    """Use the service for real, in a way that costs nothing. -> {ok, text}. Raises Refused for a key it rejects."""
    if service == "blender":
        from . import extras
        return extras.test_blender()
    if service not in ("claude", "meshy"):
        raise ValueError("choose claude, meshy or blender")
    name, key = service.title(), key or get(service)
    if not key:
        return {"ok": False, "text": "No key yet"}
    try:
        if service == "claude":
            m = _pick(_models(key))
            if not m:
                return {"ok": False, "text": "The key works, but this account can't use Claude Opus"}
            _newest[hashlib.sha256(key.encode()).hexdigest()] = (time.time(), m)
            return {"ok": True, "text": f"Connected, using {m['name']}", "model": m["name"]}
        n = _ask(os.environ.get("STUDIO3D_MESHY_URL", "https://api.meshy.ai") + "/openapi/v2/balance",
                 {"Authorization": f"Bearer {key}"}).get("balance")
        return {"ok": True, "text": f"Connected, {n:,} credits left" if isinstance(n, int) else "Connected"}
    except urllib.error.HTTPError as e:
        if e.code == 401:
            raise Refused(f"{name} didn't accept that key. Copy it again, or make a new one") from None
        why = {("claude", 403): "Claude says this key isn't allowed to do that. Make a new key",
               ("meshy", 402): "The key works, but the Meshy plan has no API access",
               ("meshy", 403): "Meshy refused this key. Check the limits set on it"}.get((service, e.code))
        return {"ok": False, "text": why or f"{name} isn't answering properly right now ({e.code})"}
    except (OSError, ValueError):
        return {"ok": False, "text": f"Can't reach {name}. Check the internet connection"}


def save(service: str, key: str) -> dict:
    """Store a key, or remove it when `key` is empty."""
    if service not in SERVICES:
        raise ValueError(f"choose one of {sorted(SERVICES)}")
    key, cfg = (key or "").strip(), _load()
    if key and (not key.startswith(PREFIX[service]) or not key.isascii() or any(c.isspace() for c in key)):
        raise ValueError(f"that doesn't look like a {service.title()} key; it should start with {PREFIX[service]}")
    if key:
        cfg[service] = key
    else:
        cfg.pop(service, None)
    _save(cfg)
    return status()


def set_blender(on: bool) -> dict:
    """Work in the person's open Blender window too. Switching it on puts the add-on in by itself. -> status, with `said`"""
    from . import extras
    said = None
    if on and os.environ.get("BLENDER_HOST", "localhost") in ("localhost", "127.0.0.1", "::1") and not os.environ.get("STUDIO3D_BLENDER_MCP"):
        said = extras.test_blender()
        if not said["ok"]:
            said = extras.add_on()
            on = said["ok"]
    cfg = _load()
    cfg["blender"] = bool(on)
    _save(cfg)
    return {**status(), **({"said": said} if said else {})}


def get(service: str) -> str | None:
    return _load().get(service) or os.environ.get(SERVICES[service]) or None


def blender_command() -> list[str] | None:
    raw = os.environ.get("STUDIO3D_BLENDER_MCP")
    if raw:
        return json.loads(raw)
    if shutil.which("mcp-for-blender"):
        return ["mcp-for-blender"]
    from . import engines
    tool = engines.uv()
    return [tool, "tool", "run", BLENDER_MCP] if tool else None


def status() -> dict:
    from . import engines, extras
    return {
        "claude": {"connected": bool(get("claude")),
                   "needs": "a Claude API key from platform.claude.com (paid per use)"},
        "meshy": {"connected": bool(get("meshy")), "optional": True,
                  "needs": "a Meshy API key, which needs their Pro plan. Best for faces, animals and characters"},
        "blender": {"connected": bool(_load().get("blender")) and bool(blender_command()), "optional": True,
                    "needs": "the person's own Blender, open, and its switch on in Settings", "engine": engines.status(),
                    "app": bool(extras.blender_app()) or os.environ.get("BLENDER_HOST", "localhost") not in ("localhost", "127.0.0.1", "::1")},
    }
