"""Docker asks this every 30 seconds. Docker only notes that an app is unwell and leaves it so. After six bad answers in a row this
stops the app, and the restart setting in the compose file brings it back. What was going on then carries on by itself."""
import json
import os
import signal
import ssl
import sys
import urllib.request

COUNT, MOST = "/tmp/health", 6


def started() -> str:
    """When this start of the container began, so an earlier one's count never matters."""
    with open("/proc/1/stat") as f:
        return f.read().rsplit(")", 1)[1].split()[19]


def answers() -> bool:
    tls = os.environ.get("STUDIO3D_HTTPS") == "1" or os.environ.get("STUDIO3D_TLS_CERT")
    ctx = ssl._create_unverified_context() if tls else None     # our own certificate, on this machine
    try:
        with urllib.request.urlopen(f"{'https' if tls else 'http'}://127.0.0.1:8765/health", timeout=3.5, context=ctx) as r:
            return json.loads(r.read())["engine"]
    except (OSError, ValueError, KeyError):
        return False


def write(now: str, bad: int) -> None:
    with open(COUNT, "w") as f:
        f.write(f"{now} {bad}")


def main() -> int:
    now = started()
    try:
        with open(COUNT) as f:
            when, bad = f.read().split()
    except (OSError, ValueError):
        when, bad = "", "-1"
    bad = int(bad) if when == now else -1                       # -1: not well yet since this start, so still starting
    write(now, bad if bad < 0 else bad + 1)                     # before asking, as Docker cuts this off after five seconds
    if well := answers():
        write(now, 0)
    bad = 0 if well else bad if bad < 0 else bad + 1
    if bad >= MOST:
        print("no answer six times in a row; stopping the app so that it starts again")
        for p in os.listdir("/proc"):                           # the app itself, beside tini. SIGKILL, as it may be stuck
            if p.isdigit() and int(p) not in (1, os.getpid()):
                try:
                    with open(f"/proc/{p}/stat") as f:
                        if f.read().rsplit(")", 1)[1].split()[1] == "1":
                            os.kill(int(p), signal.SIGKILL)
                except (OSError, IndexError):
                    pass
    return 0 if well else 1


if __name__ == "__main__":
    sys.exit(main())
