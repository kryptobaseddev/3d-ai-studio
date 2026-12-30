"""Find printers without typing.

Two ways at once. Printers announce themselves every few seconds, with their name. They also show a certificate
holding their serial number to anyone who connects, before any password, so asking each address on the home
network finds them where announcements do not arrive, such as inside Docker.
"""
from __future__ import annotations

import ipaddress
import os
import re
import socket
import ssl
import struct
import threading
import time
from concurrent.futures import ThreadPoolExecutor

from ..rust import either

MODELS = {"N10": "h3c", "N10-V2": "h3c", "N2S": "a1"}
PORTS = (2021, 1990)
PREFIXES = {"32X": "h3c", "039": "a1"}          # how each model's serial number starts
MQTT = 8883


def _serial(der: bytes) -> str | None:
    """The certificate's own name. The issuer's comes first, so the last one that looks like a serial wins."""
    names = []
    for m in re.finditer(rb"\x06\x03\x55\x04\x03[\x0c\x13]", der):
        n = der[m.end()]
        names.append(der[m.end() + 1:m.end() + 1 + n].decode("ascii", "replace"))
    # 15 characters on the A1, 18 on the H3C
    fits = [n for n in names if re.fullmatch(r"[0-9A-Z]{15,18}", n)]
    return fits[-1] if fits else None


@either
def identify(host: str, port: int = MQTT, timeout: float = 6, reach: float = 3) -> dict | None:
    """Ask one address what it is. Sends no password. None when it is not a Bambu printer.

    `reach` is how long to wait for anything to answer; `timeout` how long the printer then has to introduce itself.
    An A1 needs a second or two for that, more when busy.
    """
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.check_hostname, ctx.verify_mode = False, ssl.CERT_NONE       # reading the certificate is the point
    try:
        with socket.create_connection((host, port), timeout=reach) as raw:
            raw.settimeout(timeout)
            with ctx.wrap_socket(raw) as s:
                serial = _serial(s.getpeercert(True) or b"")
    except OSError:
        return None
    if not serial:
        return None
    model = PREFIXES.get(serial[:3])
    return {"name": model.upper() if model else "Bambu printer", "serial": serial, "host": host, "model": model,
            "model_code": serial[:3], "network_mode": None}


@either
def at(host: str) -> dict:
    """Identify the printer at an address a person typed."""
    try:
        ip = ipaddress.ip_address(host.strip())
    except ValueError:
        raise ValueError("an IP address looks like 192.168.1.50") from None
    if not ip.is_private:
        raise ValueError("that is not an address on your home network")
    p = identify(str(ip))
    if not p:
        raise ValueError(f"no Bambu printer answered at {ip}. Check that it is on, and that the address on its screen is the same")
    return p


def _home_networks(hints: tuple) -> set:
    nets = set()
    own = None
    if not os.path.exists("/.dockerenv"):        # inside a container our own address is not on the home network
        try:
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
                s.connect(("192.0.2.1", 9))      # picks a route; sends nothing
                own = s.getsockname()[0]
        except OSError:
            pass
    for h in (own, os.environ.get("STUDIO3D_LAN_IP"), *hints):
        try:
            ip = ipaddress.IPv4Address(h or "")
        except ValueError:
            continue
        if ip.is_private and not ip.is_loopback:
            nets.add(ipaddress.ip_network(f"{ip}/24", strict=False))
    return nets


def sweep(hints: tuple = (), port: int = MQTT) -> list[dict]:
    hosts = [str(h) for n in _home_networks(hints) for h in n.hosts()]
    with ThreadPoolExecutor(64) as pool:
        return [p for p in pool.map(lambda h: identify(h, port, reach=1.0), hosts) if p]


def parse(data: bytes, sender: str) -> dict | None:
    h = {}
    for line in data.decode("utf-8", "replace").splitlines():
        k, sep, v = line.partition(":")
        if sep:
            h[k.strip().lower()] = v.strip()
    if "bambulab" not in h.get("nt", h.get("st", "")).lower() or not h.get("usn"):
        return None
    code = h.get("devmodel.bambu.com", "")
    return {"name": h.get("devname.bambu.com") or "Bambu printer", "serial": h["usn"], "host": sender,
            "model": MODELS.get(code), "model_code": code, "network_mode": h.get("devconnect.bambu.com")}


@either
def find(hints: tuple = ()) -> list[dict]:
    """Both ways together. An announcement wins, because it carries the name the person chose."""
    swept: list[dict] = []
    t = threading.Thread(target=lambda: swept.extend(sweep(hints)), daemon=True)
    t.start()
    try:
        heard = listen()
    except RuntimeError:
        heard = []                              # another program holds the ports; the sweep still works
    t.join(20)
    by = {p["serial"]: p for p in swept}
    for p in heard:
        by[p["serial"]] = {**p, "model": p["model"] or PREFIXES.get(p["serial"][:3])}
    return sorted(by.values(), key=lambda p: p["name"])


def listen(seconds: float = 6.0, ports: tuple = PORTS) -> list[dict]:
    socks = []
    for port in ports:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        if hasattr(socket, "SO_REUSEPORT"):     # Bambu Studio may be listening too
            s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
        try:
            s.bind(("", port))
        except OSError:
            s.close()
            continue
        try:
            s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP,
                         struct.pack("4s4s", socket.inet_aton("239.255.255.250"), socket.inet_aton("0.0.0.0")))
        except OSError:
            pass                                # broadcasts still arrive
        s.settimeout(0.2)
        socks.append(s)
    if not socks:
        raise RuntimeError("could not listen for printers; close other printer programs and try again")
    found, end = {}, time.monotonic() + seconds
    try:
        while time.monotonic() < end:
            for s in socks:
                try:
                    data, addr = s.recvfrom(4096)
                except (TimeoutError, OSError):
                    continue
                p = parse(data, addr[0])
                if p:
                    found[p["serial"]] = p
    finally:
        for s in socks:
            s.close()
    return sorted(found.values(), key=lambda p: p["name"])
