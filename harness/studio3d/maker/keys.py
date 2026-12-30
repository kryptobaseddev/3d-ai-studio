"""Service keys, typed by the person into the app. Values never leave this module except to
the service they belong to: `status()` is what the page and the agent see."""
from __future__ import annotations

import json
import os
import shutil
import urllib.error
import urllib.request

from ..profiles import config_dir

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


def check(service: str, key: str) -> None:
    """Ask the service whether it knows this key, so a typing mistake shows at once and not at the first design.
    Free on both. If the service can't be reached, the key is kept and any problem shows when it is used."""
    ask = {"claude": (os.environ.get("ANTHROPIC_BASE_URL", "https://api.anthropic.com") + "/v1/models?limit=1",
                      {"x-api-key": key, "anthropic-version": "2023-06-01"}),
           "meshy": (os.environ.get("STUDIO3D_MESHY_URL", "https://api.meshy.ai") + "/openapi/v2/balance",
                     {"Authorization": f"Bearer {key}"})}.get(service)
    if not ask or not key:
        return
    try:
        urllib.request.urlopen(urllib.request.Request(ask[0], headers=ask[1]), timeout=10).close()
    except urllib.error.HTTPError as e:
        if e.code == 401:
            raise ValueError(f"{service.title()} didn't accept that key. Copy it again, or make a new one") from None
    except OSError:
        pass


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
    cfg = _load()
    cfg["blender"] = bool(on)
    _save(cfg)
    return status()


def get(service: str) -> str | None:
    return _load().get(service) or os.environ.get(SERVICES[service]) or None


def blender_command() -> list[str] | None:
    raw = os.environ.get("STUDIO3D_BLENDER_MCP")
    if raw:
        return json.loads(raw)
    if shutil.which("mcp-for-blender"):
        return ["mcp-for-blender"]
    return ["uvx", "mcp-for-blender@2.7.1"] if shutil.which("uvx") else None


def status() -> dict:
    return {
        "claude": {"connected": bool(get("claude")),
                   "needs": "a Claude API key from platform.claude.com (paid per use)"},
        "meshy": {"connected": bool(get("meshy")), "optional": True,
                  "needs": "a Meshy API key, which needs their Pro plan. Best for faces, animals and characters"},
        "blender": {"connected": bool(_load().get("blender")) and bool(blender_command()), "optional": True,
                    "needs": "Blender with the MCP for Blender add-on running, plus uv on this computer"},
    }
