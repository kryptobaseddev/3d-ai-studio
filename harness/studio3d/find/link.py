"""Fetch a model file from an address someone pasted.

The app often sits inside a home network, so an address may never lead it to another machine there: every name is looked up
first, only public addresses are used, and the connection goes to exactly the address that was checked. Each redirect is
checked again. Sites that only let people download are refused, their file servers included.
"""
from __future__ import annotations

import contextlib
import http.client
import ipaddress
import os
import re
import socket
import ssl
import time
from urllib.parse import quote, unquote, urljoin, urlsplit

from ..rust import either
from . import inbox

MOST = 200 * 1024 * 1024
SECONDS, HOPS = 300, 6
PEOPLE_ONLY = {"makerworld.com": "MakerWorld", "makerworld.com.cn": "MakerWorld", "bblmw.com": "MakerWorld", "bambulab.com": "MakerWorld",
               "printables.com": "Printables", "cults3d.com": "Cults", "myminifactory.com": "MyMiniFactory", "stlbuddy.com": "STLBuddy"}
# IPv6 ranges that carry an IPv4 address inside, which could be a private one
CARRIERS = [ipaddress.ip_network(n) for n in ("64:ff9b::/96", "64:ff9b:1::/48", "2002::/16", "2001::/32")]
NOT_A_FILE = "That address is a web page, not a file. Copy the address of the download itself, or download it and add it here."


@either
def _public(ip: str) -> bool:
    a = ipaddress.ip_address(ip.partition("%")[0])
    a = getattr(a, "ipv4_mapped", None) or a
    return a.is_global and not a.is_multicast and not any(a.version == n.version and a in n for n in CARRIERS)


def _addresses(host: str) -> list[str]:
    try:
        found = [str(x[4][0]) for x in socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)]
    except (OSError, UnicodeError):
        raise RuntimeError("Can't find that website. Check the address.") from None
    if not found or not all(_public(ip) for ip in found):
        raise ValueError("That address is inside a private network, so the app won't open it.")
    return found


class _Checked(http.client.HTTPSConnection):
    def connect(self):
        last: OSError | None = None
        for ip in _addresses(self.host):
            try:
                raw = socket.create_connection((ip, 443), self.timeout)
            except OSError as e:
                last = e
                continue
            self.sock = ssl.create_default_context().wrap_socket(raw, server_hostname=self.host)
            return
        raise last or OSError("no address")


@either
def _check(url: str) -> str:
    """The address, tidied, or why it can't be used."""
    try:
        u = urlsplit(url.strip())
        host, port = (u.hostname or "").rstrip(".").lower(), u.port
    except ValueError:
        raise ValueError("That isn't a web address.") from None
    if u.scheme != "https" or not host or u.username or u.password or port not in (None, 443):
        raise ValueError("Paste an address that starts with https://")
    for site, name in PEOPLE_ONLY.items():
        if host == site or host.endswith("." + site):
            raise ValueError(f"{name} only lets people download, not apps. Download it there and add the file here.")
    path = quote(u.path or "/", safe="/%:@!$&'()*+,;=~-._")
    if host == "github.com" and (m := re.fullmatch(r"(/[^/]+/[^/]+)/blob/(.+)", path)):
        path = f"{m[1]}/raw/{m[2]}"                        # the page that shows a file, to the file
    host = f"[{host}]" if ":" in host else host             # an address in numbers keeps its brackets
    return f"https://{host}{path}" + (f"?{quote(u.query, safe='/%:@!$&()*+,;=~-._?')}" if u.query else "")


@contextlib.contextmanager
def _get(url: str):
    u = urlsplit(url)
    c = _Checked(u.netloc, timeout=30)                    # with its brackets, or the end of ::1 is taken for a port
    try:
        c.request("GET", u.path + (f"?{u.query}" if u.query else ""), headers={"User-Agent": "studio3d", "Accept": "*/*"})
        yield c.getresponse()
    finally:
        c.close()


@either
def _name(url: str, said: str | None) -> str:
    """What the site calls the file, else the end of the address."""
    if said:
        if m := re.search(r"filename\*\s*=\s*utf-8''([^;]+)", said, re.I):
            return unquote(m[1])
        if m := re.search(r'filename\s*=\s*"?([^";]+)', said, re.I):
            return m[1].strip()
    return unquote(urlsplit(url).path.rstrip("/").rpartition("/")[2])


def fetch(address: str, folder: str) -> str:
    """Save the file in `folder` and return its name there."""
    url, end = _check(address), time.monotonic() + SECONDS
    try:
        for _ in range(HOPS):
            with _get(url) as r:
                if r.status in (301, 302, 303, 307, 308) and r.headers.get("Location"):
                    url = _check(urljoin(url, r.headers["Location"]))
                    continue
                if r.status in (401, 403):
                    raise RuntimeError("That website doesn't let the app have the file. Download it yourself and add it here.")
                if r.status != 200:
                    raise RuntimeError("There is no file at that address." if r.status in (404, 410) else f"That website had a problem ({r.status}). Try again in a minute.")
                if r.headers.get_content_type() in ("text/html", "application/xhtml+xml"):
                    raise ValueError(NOT_A_FILE)
                name = inbox.clean(_name(url, r.headers.get("Content-Disposition")))
                if not inbox._wanted(name):
                    raise ValueError("That isn't a model file. The app takes STL, 3MF, OBJ, PLY, GLB, or a zip of them.")
                return _save(r, name, folder, end)
    except (OSError, http.client.HTTPException):
        raise RuntimeError("Can't reach that website. Check the address and the internet connection.") from None
    raise RuntimeError("That address kept leading somewhere else, so the download was stopped.")


def _save(r, name: str, folder: str, end: float) -> str:
    os.makedirs(folder, exist_ok=True)
    tmp, size = os.path.join(folder, f".part-{os.getpid()}-{time.time_ns()}"), 0
    try:
        with open(tmp, "xb") as f:
            while piece := r.read(1 << 20):
                if not size and piece.lstrip()[:14].lower().startswith((b"<!doctype html", b"<html")):
                    raise ValueError(NOT_A_FILE)
                size += len(piece)
                if size > MOST:
                    raise ValueError("That file is too big. The most is 200 MB.")
                if time.monotonic() > end:
                    raise RuntimeError("That download took too long, so it was stopped.")
                f.write(piece)
        if not size:
            raise ValueError("That file is empty.")
        to = inbox._free_name(folder, inbox.clean(name), inbox._same_as(tmp))
        os.replace(tmp, to)
        return os.path.basename(to)
    finally:
        if os.path.exists(tmp):
            os.remove(tmp)
