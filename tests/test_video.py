"""The H3C camera, against a small simulated one: TLS, a redirect, a digest login, H.264 in RTP packets."""
import base64
import hashlib
import re
import shutil
import socket
import ssl
import subprocess
import threading
import time

import pytest

from studio3d import native, rust
from studio3d.bambu import video
from studio3d.bambu.link import RTSP, PrinterError
from studio3d.easy import printer
from test_bambu import FakePrinter, h3c_report, save

pytestmark = pytest.mark.skipif(not shutil.which("ffmpeg") or not shutil.which("openssl"), reason="needs ffmpeg and openssl")
CODE = "s3cretcode"
SERIAL = "32XTESTCAMERA01"


@pytest.fixture(scope="module")
def nals():
    r = subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25:duration=2", "-c:v", "libx264",
                        "-g", "25", "-bf", "0", "-x264-params", "slices=1", "-pix_fmt", "yuv420p", "-f", "h264", "-"], capture_output=True)
    if r.returncode:
        pytest.skip("this ffmpeg can't make H.264")
    return [n for n in re.split(rb"\x00\x00\x00?\x01", r.stdout) if n]


def rtp(nals, seq=0):
    for n in nals:
        if len(n) < 1200:
            parts = [n]
        else:
            body = n[1:]
            cut = [body[i:i + 1200] for i in range(0, len(body), 1200)]
            parts = [bytes([n[0] & 0xE0 | 28, (0x80 if i == 0 else 0) | (0x40 if i == len(cut) - 1 else 0) | n[0] & 31]) + c
                     for i, c in enumerate(cut)]
        for p in parts:
            seq += 1
            pkt = bytes([0x80, 96]) + seq.to_bytes(2, "big") + b"\0" * 8 + p
            yield b"$\0" + len(pkt).to_bytes(2, "big") + pkt


@pytest.fixture
def camera(tmp_path, nals):
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", tmp_path / "k", "-out", tmp_path / "c", "-days", "2",
                    "-subj", f"/CN={SERIAL}"], check=True, capture_output=True)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(tmp_path / "c", tmp_path / "k")
    srv = socket.create_server(("127.0.0.1", 0))
    seen = []

    def md5(s):
        return hashlib.md5(s.encode()).hexdigest()

    def one(c):
        f = c.makefile("rb")
        while line := f.readline().decode():
            method, url, _ = line.split()
            head = {}
            while (x := f.readline().decode().strip()):
                k, _, v = x.partition(": ")
                head[k] = v
            seen.append((method, url, head.get("Authorization", "")))
            say = lambda code, extra="", body="": c.sendall(   # noqa: E731
                f"RTSP/1.0 {code} X\r\nCSeq: {head['CSeq']}\r\n{extra}Content-Length: {len(body)}\r\n\r\n{body}".encode())
            if "/streaming/live/1" in url:
                say(302, "Location: rtsps://192.0.2.1:322/moved/1\r\n")
                return
            want = md5(f"{md5(f'bblp:cam:{CODE}')}:abc:{md5(f'{method}:{url}')}")
            if f'response="{want}"' not in head.get("Authorization", ""):
                say(401, 'WWW-Authenticate: Basic realm="cam"\r\nWWW-Authenticate: Digest realm="cam", nonce="abc"\r\n')
            elif method == "DESCRIBE":
                sets = ",".join(base64.b64encode(n).decode() for n in nals if n[0] & 31 in (7, 8))
                say(200, "", f"v=0\r\nm=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\na=fmtp:96 sprop-parameter-sets={sets}\r\n"
                             "a=control:track1\r\nm=audio 0 RTP/AVP 97\r\na=control:track2\r\n")
            elif method == "SETUP":
                say(200, "Session: 77;timeout=60\r\nTransport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n")
            elif method == "PLAY":
                say(200)
                while True:
                    for p in rtp(nals):
                        c.sendall(p)
                    time.sleep(0.05)

    def serve():
        while True:
            try:
                raw, _ = srv.accept()
                with ctx.wrap_socket(raw, server_side=True) as c:
                    one(c)
            except OSError:
                if srv.fileno() < 0:
                    return
    threading.Thread(target=serve, daemon=True).start()
    mine = ssl.create_default_context(cafile=str(tmp_path / "c"))
    mine.check_hostname = False
    port = srv.getsockname()[1]
    made = []

    def connect():
        made.append(1)
        return mine.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=10))
    yield connect, port, seen, made
    srv.close()


def test_pictures_come_through_a_redirect_without_leaving_the_printer(camera):
    connect, port, seen, made = camera
    pics = video.pictures(video.Rtsp(connect, "127.0.0.1", port, "bblp", CODE))
    got = [next(pics) for _ in range(5)]
    pics.close()
    assert all(p[:2] == b"\xff\xd8" and len(p) > 3000 for p in got)
    assert len(made) == 2 and all(url.startswith(f"rtsps://127.0.0.1:{port}/") for _, url, _ in seen)
    assert seen[-2][1].endswith("/moved/1/track1") and CODE not in str(seen)


def test_wrong_code_is_said_plainly(camera):
    connect, port, *_ = camera
    with pytest.raises(video.VideoError, match="refused the access code"):
        next(video.pictures(video.Rtsp(connect, "127.0.0.1", port, "bblp", "wrong")))


@pytest.fixture(params=["rust", "python"])
def big(request, camera, tmp_path, monkeypatch):
    """A whole H3C with this camera, through the app's own connection."""
    if request.param == "python":
        monkeypatch.setenv("STUDIO3D_RUST", "0")
    elif not (rust.on() and native.has("Connection")):
        pytest.skip("the Rust part is not built")
    f = FakePrinter(tmp_path, serial=SERIAL)
    f.report = h3c_report(ipcam={"rtsp_url": "rtsps://192.0.2.1:322/streaming/live/1"})
    f.ports[RTSP] = camera[1]
    yield f
    printer.close_all()
    f.close()


def test_the_whole_way(big, camera):
    save(big, "Big", "h3c", serial=SERIAL)
    pics = printer.link("Big").video("h3c")
    got = [next(pics) for _ in range(5)]
    pics.close()
    assert all(p[:2] == b"\xff\xd8" and len(p) > 3000 for p in got)
    assert all(url.startswith("rtsps://127.0.0.1:322/") for _, url, _ in camera[2])
    assert camera[2][-2][1].endswith("/moved/1/track1") and CODE not in str(camera[2])


def test_the_camera_can_refuse(big):
    """The printer took the code, its camera doesn't."""
    big.code = "another"
    save(big, "Big", "h3c", code="another", serial=SERIAL)
    with pytest.raises(PrinterError, match="refused the access code"):
        printer.link("Big").snapshot("h3c")
