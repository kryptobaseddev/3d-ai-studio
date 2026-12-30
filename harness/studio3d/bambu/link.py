"""The network side: live status and commands (MQTT), upload (FTPS), camera.

Printers use their own certificates, which no computer trusts by default. We remember the
certificate seen first, check that it names the printer's serial number, and from then on refuse
anything else. The check runs inside the TLS handshake, so the access code never reaches a stranger.
"""
from __future__ import annotations

import ftplib
import hashlib
import json
import os
import secrets
import shutil
import socket
import ssl
import struct
import subprocess
import threading
import time

from . import state as st

USER = "bblp"
MQTT, FTPS, CAM, RTSP = 8883, 990, 6000, 322
NEEDS_DEV = "the printer only accepts this in Developer Mode. Use Bambu Studio or Bambu Handy instead"
MAX_JPEG = 10 * 1024 * 1024


class PrinterError(RuntimeError):
    pass


class Identity:
    """Remembers one certificate fingerprint per port. `save` persists newly seen ones."""

    def __init__(self, serial: str, pins: dict | None = None, save=None):
        self.serial, self.pins, self._save = serial, dict(pins or {}), save

    def check(self, port: int, der: bytes) -> None:
        got, known = hashlib.sha256(der).hexdigest(), self.pins.get(str(port))
        if known:
            if not secrets.compare_digest(known, got):
                raise ssl.SSLError("the device at this address is not the printer you saved. If you reset or "
                                   "replaced the printer, save it again")
            return
        if self.serial.encode() not in der:
            raise ssl.SSLError("the device at this address does not match that serial number")
        self.pins[str(port)] = got
        if self._save:
            self._save(self.pins)

    def context(self, port: int) -> ssl.SSLContext:
        me = self

        class Pinned(ssl.SSLSocket):
            def do_handshake(self, *a, **k):
                super().do_handshake(*a, **k)
                me.check(port, self.getpeercert(True) or b"")

        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE        # replaced by the exact fingerprint check above
        ctx.sslsocket_class = Pinned
        return ctx


def _tls(host: str, port: int, ident: Identity, pin_as: int, timeout: float = 10) -> ssl.SSLSocket:
    try:
        raw = socket.create_connection((host, port), timeout=timeout)
    except OSError as e:
        raise PrinterError(f"could not reach the printer at {host}. Is it on, and on this network? ({e})") from None
    try:
        return ident.context(pin_as).wrap_socket(raw)
    except ssl.SSLError as e:
        raw.close()
        raise PrinterError(e.args[0] if e.args else str(e)) from None


class Link:
    """A live connection to one printer."""

    def __init__(self, host: str, serial: str, code: str, ident: Identity, ports: dict | None = None):
        import paho.mqtt.client as mqtt
        self.host, self.serial, self._code, self.ident = host, serial, code, ident
        self.ports = {MQTT: MQTT, FTPS: FTPS, CAM: CAM, RTSP: RTSP, **(ports or {})}
        self.raw: dict = {}
        self.seen = 0.0
        self.version = 0                       # goes up with every report, for live screens
        self._cv = threading.Condition()
        self._replies: dict[str, dict] = {}
        self._seq = secrets.randbelow(1_000_000) + 20_000
        self._refused = None
        self._up = False
        c = self._c = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id="studio-" + secrets.token_hex(4))
        c.username_pw_set(USER, code)
        c.tls_set_context(ident.context(MQTT))
        c.on_connect, c.on_message, c.on_disconnect = self._on_connect, self._on_message, self._on_disconnect

    # -- connection

    def open(self, timeout: float = 12) -> "Link":
        try:
            self._c.connect(self.host, self.ports[MQTT], keepalive=30)
        except ssl.SSLError as e:
            raise PrinterError(e.args[0] if e.args else str(e)) from None
        except OSError as e:
            raise PrinterError(f"could not reach the printer at {self.host}. Is it on, and on this network? ({e})") from None
        self._c.loop_start()
        with self._cv:
            self._cv.wait_for(lambda: self._refused or self.raw.get("gcode_state") is not None, timeout)
        if self._refused or "gcode_state" not in self.raw:
            why = self._refused or "the printer connected but sent no status. Check the serial number"
            self.close()
            raise PrinterError(why)
        return self

    def close(self) -> None:
        self._c.disconnect()
        self._c.loop_stop()

    @property
    def online(self) -> bool:
        return self._up

    def _on_connect(self, c, _u, _f, reason, _p):
        if reason.is_failure:
            with self._cv:
                self._refused = "the printer refused the access code. Read the current one from its screen"
                self._cv.notify_all()
            return
        self._up = True
        c.subscribe(f"device/{self.serial}/report")
        self._send("pushing", "pushall", {"version": 1, "push_target": 1})

    def _on_disconnect(self, *_):
        self._up = False

    def _on_message(self, _c, _u, msg):
        try:
            doc = json.loads(msg.payload)
        except ValueError:
            return
        if not isinstance(doc, dict):
            return
        with self._cv:
            for kind, body in doc.items():
                if not isinstance(body, dict):
                    continue
                if kind == "print" and body.get("command", "push_status") == "push_status":
                    self.raw = st.merge(self.raw, body)
                    self.seen = time.time()
                    self.version += 1
                elif "result" in body or "reason" in body:
                    self._replies[str(body.get("sequence_id"))] = body
            self._cv.notify_all()

    def _send(self, kind: str, command: str, body: dict, qos: int = 0) -> str:
        with self._cv:
            self._seq += 1
            seq = str(self._seq)
        info = self._c.publish(f"device/{self.serial}/request",
                               json.dumps({kind: {"sequence_id": seq, "command": command, **body}}), qos=qos)
        if info.rc != 0:
            raise PrinterError("the connection to the printer dropped; try again")
        return seq

    # -- reading

    def summary(self) -> dict:
        with self._cv:
            return {**st.summary(self.raw), "online": self.online, "seconds_old": round(time.time() - self.seen)}

    def wait_change(self, version: int, timeout: float = 25) -> int:
        with self._cv:
            self._cv.wait_for(lambda: self.version != version, timeout)
            return self.version

    # -- commands

    def command(self, kind: str, command: str, body: dict | None = None, qos: int = 1, timeout: float = 10) -> dict:
        """Send and wait for the printer's own answer, so 'done' means the printer said so."""
        if not self.online:
            raise PrinterError("the printer is not connected right now")
        if st.developer_mode(self.raw) is False:
            raise PrinterError(NEEDS_DEV)
        seq = self._send(kind, command, body or {}, qos)
        with self._cv:
            self._cv.wait_for(lambda: seq in self._replies, timeout)
            r = self._replies.pop(seq, None)
        if r is None:
            raise PrinterError(f"the printer did not confirm '{command}'. Look at the printer before trying again")
        if str(r.get("result", "success")).lower() != "success":
            why = str(r.get("reason") or r.get("result"))
            if "verify" in why.lower():
                raise PrinterError(NEEDS_DEV)
            raise PrinterError(f"the printer refused: {why[:200]}")
        return r

    # -- files

    def upload(self, path: str, remote: str) -> None:
        size = os.path.getsize(path)
        f = _FTPS(self.ident.context(FTPS))
        try:
            f.connect(self.host, self.ports[FTPS], timeout=30)
            f.login(USER, self._code)
            f.prot_p()
            with open(path, "rb") as fp:
                f.send_file(remote, fp)
            f.voidcmd("TYPE I")
            got = f.size(remote)
        except ssl.SSLError as e:
            raise PrinterError(e.args[0] if e.args else str(e)) from None
        except (*ftplib.all_errors, OSError) as e:
            raise PrinterError(f"sending the file failed: {str(e).replace(self._code, '[access code]')}") from None
        finally:
            f.close()
        if got != size:
            raise PrinterError(f"the printer received {got} of {size} bytes; nothing was started")

    # -- camera

    def frames(self):
        """JPEG pictures, one after another. A1 family."""
        s = _tls(self.host, self.ports[CAM], self.ident, CAM)
        try:
            s.sendall(struct.pack("<4I32s32s", 0x40, 0x3000, 0, 0, USER.encode(), self._code.encode()))
            while True:
                n = struct.unpack("<I", _exactly(s, 16)[:4])[0]
                if not 0 < n <= MAX_JPEG:
                    raise PrinterError("the camera sent something unexpected")
                img = _exactly(s, n)
                if img[:2] == b"\xff\xd8":
                    yield img
        except (TimeoutError, OSError) as e:
            raise PrinterError(f"the camera stopped answering ({e})") from None
        finally:
            s.close()

    def snapshot(self, model: str) -> bytes:
        if model.startswith("a1"):
            frames = self.frames()
            try:
                return next(frames)
            finally:
                frames.close()
        if not self.summary()["rtsp"]:
            raise PrinterError("this printer is not sharing its camera on the local network. On its screen, open "
                               "Settings, then Network, and turn on LAN Only Liveview. Bambu's own apps keep working")
        return self._rtsp_picture()

    def _rtsp_picture(self) -> bytes:
        exe = shutil.which("ffmpeg")
        if not exe:
            raise PrinterError("install ffmpeg to see this printer's camera")
        # ffmpeg cannot check the printer's certificate, so it talks to us and we do the checked connection
        far = _tls(self.host, self.ports[RTSP], self.ident, RTSP)
        srv = socket.create_server(("127.0.0.1", 0))
        srv.settimeout(10)

        def pump(a, b):
            try:
                while data := a.recv(65536):
                    b.sendall(data)
            except OSError:
                pass
            for x in (a, b):
                try:
                    x.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass

        def bridge():
            try:
                near, _ = srv.accept()
            except OSError:
                return
            threading.Thread(target=pump, args=(near, far), daemon=True).start()
            pump(far, near)
            near.close()
        threading.Thread(target=bridge, daemon=True).start()
        url = f"rtsp://{USER}:{self._code}@127.0.0.1:{srv.getsockname()[1]}/streaming/live/1"
        try:
            r = subprocess.run([exe, "-loglevel", "error", "-rtsp_transport", "tcp", "-i", url, "-frames:v", "1",
                                "-f", "image2pipe", "-c:v", "mjpeg", "-"], capture_output=True, timeout=30)
        except subprocess.TimeoutExpired:
            raise PrinterError("the camera did not send a picture in time") from None
        finally:
            srv.close()
            far.close()
        if not r.stdout.startswith(b"\xff\xd8"):
            raise PrinterError("the camera did not send a picture")
        return r.stdout


def _exactly(s, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        part = s.recv(min(65536, n - len(buf)))
        if not part:
            raise PrinterError("the camera closed the connection. Check the access code")
        buf += part
    return bytes(buf)


class _FTPS(ftplib.FTP_TLS):
    """FTP that is encrypted from the first byte, which ftplib does not offer."""

    def __init__(self, ctx: ssl.SSLContext):
        ctx.maximum_version = ssl.TLSVersion.TLSv1_2     # needed to reuse the session for the data channel
        super().__init__(context=ctx)
        self._sock = None

    @property
    def sock(self):
        return self._sock

    @sock.setter
    def sock(self, v):
        self._sock = v if v is None or isinstance(v, ssl.SSLSocket) else self.context.wrap_socket(v)

    def login(self, user="", passwd="", acct="", secure=False):
        return ftplib.FTP.login(self, user, passwd, acct)

    def ntransfercmd(self, cmd, rest=None):
        conn, size = ftplib.FTP.ntransfercmd(self, cmd, rest)
        return self.context.wrap_socket(conn, session=self.sock.session), size

    def send_file(self, remote: str, fp) -> None:
        self.voidcmd("TYPE I")
        conn = self.transfercmd(f"STOR {remote}")
        try:
            while block := fp.read(1 << 16):
                conn.sendall(block)
        finally:
            conn.close()          # no TLS goodbye: some printers never answer it; the size is checked instead
        self.voidresp()
