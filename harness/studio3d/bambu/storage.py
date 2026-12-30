"""The storage built into newer printers (H2, H3 and P3 series), over the printer's own file service.

It shares port 6000 with the older camera, inside the same pinned connection. Each message is 16 bytes (length, kind,
counter, zero) and then JSON; file data follows the JSON after an empty line. Facts about the format come from
https://github.com/vena/bambino/blob/main/reference/08_file_service.md; the code is our own.
A file sent here is printed with the address brtc://emmc/<name>. The printer keeps its last few files and drops the oldest itself.
"""
from __future__ import annotations

import hashlib
import json
import os
import secrets
import struct

from . import link as net

LOGIN, ASK = 0x0101013F, 0x0102013F
LIST, UPLOAD, ABILITY = 1, 5, 7
GO_ON, THERE = 1, 19                       # answers that mean "send it"; 19 replaces a file of the same name
WHY = {5: "the printer is busy with another file", 17: "the printer's built-in storage is not available",
       20: "the printer's built-in storage is full", 23: "the file arrived damaged"}
MOST = 4 << 20


class Store:
    """One visit to the printer's built-in storage. Use it in a `with`."""

    def __init__(self, link: "net.Link"):
        self._n, self._seq = secrets.randbelow(1 << 16), 0
        self._s = net._tls(link.host, link.ports[net.CAM], link.ident, net.CAM, timeout=30)
        try:
            self._send(LOGIN, struct.pack("<8s8s", net.USER.encode(), link._code.encode()))
            self._read()
            self._put({"sequence": 0, "mtype": 0x3003, "req": {"t_av": 1, "mtype": 0x3001, "peer_t": 3, "pid": secrets.token_hex(4), "ver": "02.03.00.00"}})
            if self._reply(0).get("result") != 0:
                raise net.PrinterError("the printer did not open its built-in storage")
        except BaseException:
            self._s.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self._s.close()

    def _send(self, kind: int, body: bytes) -> None:
        self._n += 1
        self._s.sendall(struct.pack("<4I", len(body), kind, self._n, 0) + body)

    def _put(self, msg: dict, data: bytes = b"") -> None:
        body = json.dumps(msg, separators=(",", ":")).encode()
        self._send(ASK, body + b"\n\n" + data if data else body)

    def _read(self) -> bytes:
        try:
            n, _, _, _ = struct.unpack("<4I", net._exactly(self._s, 16))
            if n > MOST:
                raise net.PrinterError("the printer's storage sent something unexpected")
            return net._exactly(self._s, n)
        except TimeoutError:
            raise net.PrinterError("the printer's built-in storage did not answer") from None

    def _reply(self, seq: int) -> dict:
        while True:
            try:
                d = json.loads(self._read().split(b"\n\n", 1)[0])
            except ValueError:
                raise net.PrinterError("the printer's storage sent something unexpected") from None
            if d.get("sequence") == seq and "result" in d:             # the rest are notices
                return d

    def ask(self, what: int, req: dict) -> dict:
        self._seq += 1
        self._put({"mtype": 0x3001, "cmdtype": what, "sequence": self._seq, "req": req})
        return self._reply(self._seq)

    def places(self) -> list[str]:
        r = self.ask(ABILITY, {"peer": "studio", "api_version": 2}).get("reply") or {}
        return list(r if isinstance(r, list) else r.get("storage") or [])

    def files(self) -> list[dict]:
        r = self.ask(LIST, {"type": "model", "storage": "emmc", "api_version": 2, "notify": "DETAIL"})
        _ok(r, (0,))
        return [{k: f.get(k) for k in ("name", "path", "size", "time")} for f in (r.get("reply") or {}).get("file_lists") or []]

    def upload(self, path: str, name: str) -> None:
        total = os.path.getsize(path)
        r = self.ask(UPLOAD, {"type": "model", "storage": "emmc", "path": name, "total": total})
        _ok(r, (GO_ON, THERE))
        said = r.get("reply") or {}
        if said.get("offset"):
            raise net.PrinterError("the printer kept part of an earlier file. Try again in a minute")
        step = int(said.get("chunk_size") or 0) * 1024
        if not 0 < step <= MOST:
            raise net.PrinterError("the printer's storage sent something unexpected")
        md5, at, part = hashlib.md5(), 0, 0
        with open(path, "rb") as f:                                     # no answers between parts: asking for one breaks it off
            while data := f.read(step):
                md5.update(data)
                req = {"frag_id": part, "offset": at, "size": len(data)}
                at, part = at + len(data), part + 1
                if at >= total:
                    req["file_md5"] = md5.hexdigest()
                self._put({"mtype": 0x3001, "cmdtype": UPLOAD, "sequence": self._seq, "req": req}, data)
        self._s.settimeout(200)
        _ok(self._reply(self._seq), (0,))


def _ok(r: dict, good: tuple) -> None:
    n = r.get("result")
    if n not in good:
        raise net.PrinterError(WHY.get(n, f"the printer's built-in storage refused the file (code {n})"))
