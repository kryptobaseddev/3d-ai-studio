"""Video from printers that send RTSP (the H family): our own small client over the checked connection.

ffmpeg only turns the video into pictures. It never sees the access code or talks to the printer, because it can't check the
printer's certificate, and some versions follow the printer's own address around our check.
"""
from __future__ import annotations

import base64
import hashlib
import re
import shutil
import socket
import subprocess
import threading

MAX_JPEG = 10 * 1024 * 1024
START = b"\0\0\0\1"


class VideoError(RuntimeError):
    pass


class Rtsp:
    """One H.264 stream, carried inside the RTSP connection itself."""

    def __init__(self, connect, host: str, port: int, user: str, code: str, path: str = "/streaming/live/1"):
        self._connect, self._user, self._code = connect, user, code
        self.base, self.path = f"rtsps://{host}:{port}", path
        self.s: socket.socket | None = None
        self.params: list[bytes] = []            # what a decoder must know before the first picture

    def _fill(self, n: int) -> None:
        while len(self.buf) < n:
            data = self.s.recv(65536)
            if not data:
                raise VideoError("the camera closed the connection")
            self.buf += data

    def _take(self, n: int) -> bytes:
        self._fill(n)
        out = bytes(self.buf[:n])
        del self.buf[:n]
        return out

    def _auth(self, method: str, url: str) -> str:
        if not self.ask:
            return ""
        kind, d = self.ask
        if kind == "basic":
            return "Authorization: Basic " + base64.b64encode(f"{self._user}:{self._code}".encode()).decode() + "\r\n"
        md5 = lambda s: hashlib.md5(s.encode()).hexdigest()   # noqa: E731  (the RTSP standard's choice, inside TLS)
        ha1, ha2 = md5(f"{self._user}:{d['realm']}:{self._code}"), md5(f"{method}:{url}")
        extra, mid = "", d["nonce"]
        if "auth" in d.get("qop", ""):
            self.count += 1
            extra, mid = f', qop=auth, nc={self.count:08x}, cnonce="studio3d"', f"{d['nonce']}:{self.count:08x}:studio3d:auth"
        if "opaque" in d:
            extra += f', opaque="{d["opaque"]}"'
        return (f'Authorization: Digest username="{self._user}", realm="{d["realm"]}", nonce="{d["nonce"]}", uri="{url}", '
                f'response="{md5(f"{ha1}:{mid}:{ha2}")}"{extra}\r\n')

    def _ask(self, method: str, url: str, extra: str = "", again: bool = True) -> tuple[int, dict, bytes]:
        self.seq += 1
        self.s.sendall(f"{method} {url} RTSP/1.0\r\nCSeq: {self.seq}\r\nUser-Agent: studio3d\r\n{self._auth(method, url)}{extra}\r\n".encode())
        while True:                               # video may already be arriving between the answers
            self._fill(4)
            if self.buf[0] != 0x24:
                break
            self._take(4 + int.from_bytes(self.buf[2:4], "big"))
        while (end := self.buf.find(b"\r\n\r\n")) < 0:
            if len(self.buf) > 65536:
                raise VideoError("the camera sent something unexpected")
            self._fill(len(self.buf) + 1)
        first, *lines = self._take(end + 4).decode("latin1").strip().split("\r\n")
        if not (m := re.match(r"RTSP/\d\.\d (\d{3})", first)):
            raise VideoError("the camera sent something unexpected")
        head: dict[str, str] = {}
        asks = []
        for k, _, v in (x.partition(":") for x in lines):
            if k.strip().lower() == "www-authenticate":
                asks.append(v.strip())
            head[k.strip().lower()] = v.strip()
        size = int(head.get("content-length") or 0)
        if not 0 <= size <= 1_000_000:
            raise VideoError("the camera sent something unexpected")
        body, status = self._take(size), int(m[1])
        if status == 401 and again and asks:
            best = next((a for a in asks if a.lower().startswith("digest")), asks[0])
            self.ask = (best.split()[0].lower(), {k.lower(): a or b for k, a, b in re.findall(r'(\w+)=(?:"([^"]*)"|([^\s,]+))', best)})
            return self._ask(method, url, extra, False)
        if status == 401:
            raise VideoError("the camera refused the access code. Check it on the printer's screen")
        return status, head, body

    def open(self) -> None:
        for _ in range(3):
            self.close()
            self.s = self._connect()
            self.buf, self.seq, self.ask, self.count = bytearray(), 0, None, 0
            url = self.base + self.path
            status, head, body = self._ask("DESCRIBE", url, "Accept: application/sdp\r\n")
            if status not in (301, 302, 303, 307, 308):
                break
            # only the path is taken over: the connection stays with the printer whose certificate we checked
            self.path = "/" + re.sub(r"^\w+://[^/]*/?", "", head.get("location", "")).lstrip("/")
        if status != 200:
            raise VideoError(f"the camera answered with error {status}")
        media = next((m for m in re.split(r"\r?\n(?=m=)", body.decode("latin1")) if m.startswith("m=video")), "")
        if "H264/" not in media.upper():
            raise VideoError("the camera uses a video format we don't know yet")
        if p := re.search(r"sprop-parameter-sets=([^;\s]+)", media):
            self.params = [base64.b64decode(x + "=" * (-len(x) % 4)) for x in p[1].split(",") if x]
        track = re.search(r"a=control:(\S+)", media)
        track = re.sub(r"^\w+://[^/]*", "", track[1]) if track else ""
        where = self.base + track if track.startswith("/") else url.rstrip("/") + (f"/{track}" if track and track != "*" else "")
        status, head, _ = self._ask("SETUP", where, "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n")
        if status != 200 or not head.get("session"):
            raise VideoError(f"the camera did not start (error {status})")
        ch = re.search(r"interleaved=(\d+)", head.get("transport", ""))
        self.channel = int(ch[1]) if ch else 0
        status, _, _ = self._ask("PLAY", url, f"Session: {head['session'].split(';')[0]}\r\nRange: npt=0.000-\r\n")
        if status != 200:
            raise VideoError(f"the camera did not start (error {status})")

    def video(self):
        """Raw H.264, piece by piece."""
        for p in self.params:
            yield START + p
        part = bytearray()
        while True:
            self._fill(4)
            if self.buf[0] != 0x24:               # an answer to an earlier request; skip to the next packet
                at = self.buf.find(b"\x24")
                del self.buf[:at if at >= 0 else len(self.buf)]
                continue
            _, channel, hi, lo = self._take(4)
            rtp = self._take(hi << 8 | lo)
            if channel != self.channel or len(rtp) < 14:
                continue
            at = 12 + 4 * (rtp[0] & 15)
            if rtp[0] & 16:
                at += 4 + 4 * int.from_bytes(rtp[at + 2:at + 4], "big")
            data = rtp[at:len(rtp) - rtp[-1]] if rtp[0] & 32 else rtp[at:]
            if len(data) < 2:
                continue
            kind = data[0] & 31
            if kind < 24:
                yield START + data
            elif kind == 24:                      # several small ones in one packet
                at = 1
                while at + 2 <= len(data):
                    n = int.from_bytes(data[at:at + 2], "big")
                    yield START + data[at + 2:at + 2 + n]
                    at += 2 + n
            elif kind == 28:                      # one large one over several packets
                if data[1] & 128:
                    part = bytearray(START + bytes([data[0] & 0xE0 | data[1] & 31]))
                if part:
                    part += data[2:]
                    if data[1] & 64:
                        yield bytes(part)
                        part = bytearray()

    def close(self) -> None:
        if self.s:
            try:
                self.s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            self.s.close()


def pictures(stream: Rtsp, per_second: int = 8, wait: float = 20):
    """JPEG pictures, one after another, until the reader stops."""
    exe = shutil.which("ffmpeg")
    if not exe:
        raise VideoError("install ffmpeg to see this printer's camera")
    try:
        stream.open()
    except (OSError, ValueError, KeyError) as e:
        stream.close()
        raise VideoError(f"the camera stopped answering ({type(e).__name__})") from None
    except VideoError:
        stream.close()
        raise
    ff = subprocess.Popen([exe, "-loglevel", "error", "-probesize", "200000", "-fflags", "nobuffer", "-flags", "low_delay", "-f", "h264",
                           "-i", "-", "-vf", f"fps={per_second}", "-q:v", "4", "-f", "image2pipe", "-c:v", "mjpeg", "-"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    why: list[str] = []

    def feed():
        try:
            for piece in stream.video():
                ff.stdin.write(piece)
                ff.stdin.flush()
        except VideoError as e:
            why.append(str(e))
        except (OSError, ValueError) as e:
            why.append(f"the camera stopped answering ({type(e).__name__})")
        try:
            ff.stdin.close()
        except OSError:
            pass
    threading.Thread(target=feed, daemon=True).start()
    late = threading.Timer(wait, ff.kill)         # a camera that connects and then sends nothing
    late.start()
    buf, any_yet = bytearray(), False
    try:
        while data := ff.stdout.read1(65536):
            buf += data
            while (end := buf.find(b"\xff\xd9")) >= 0:
                img = bytes(buf[:end + 2])
                del buf[:end + 2]
                if img[:2] == b"\xff\xd8":
                    late.cancel()
                    any_yet = True
                    yield img
            if len(buf) > MAX_JPEG:
                break
        raise VideoError(why[0] if why else "the camera stopped" if any_yet else "the camera did not send a picture in time")
    finally:
        late.cancel()
        stream.close()
        ff.kill()
        ff.wait()
        ff.stdout.close()
