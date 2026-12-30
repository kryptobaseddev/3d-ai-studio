"""Printers announce themselves every few seconds; listen for a moment."""
from __future__ import annotations

import socket
import struct
import time

MODELS = {"N10": "h3c", "N10-V2": "h3c", "N2S": "a1"}
PORTS = (2021, 1990)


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


def discover(seconds: float = 6.0, ports: tuple = PORTS) -> list[dict]:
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
