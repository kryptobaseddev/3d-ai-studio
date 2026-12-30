"""Start other programs (the slicer, Blender, a design's script) so that none outlives us.

A program we start doesn't notice when we are killed: it would go on for minutes without anyone waiting for it. So one tiny watcher runs
beside us. It holds the other end of a pipe and is told what we start. When we are gone, however that happened, the pipe closes and it stops
what is left, with everything that was started from there. This works on Linux and on a Mac.

Use `run` where you would use `subprocess.run`, and `start` for `subprocess.Popen`. Not needed for a program that stops by itself when its
input closes."""
from __future__ import annotations

import os
import signal
import subprocess
import sys
import threading

_WATCH = """
import os, signal, sys
left = set()
for line in sys.stdin:
    n = int(line)
    left.add(n) if n > 0 else left.discard(-n)
for n in left:
    try:
        os.killpg(n, signal.SIGKILL) if os.name != "nt" else os.kill(n, signal.SIGTERM)
    except OSError:
        pass
"""
_lock = threading.Lock()
_watcher: subprocess.Popen | None = None
_ours = 0                               # the process the watcher belongs to: a copy of us needs its own
_going: set[int] = set()


def _tell(n: int) -> None:
    """Called with the lock. A watcher that is gone is replaced, and told of everything that runs."""
    global _watcher, _ours
    if _watcher and _ours == os.getpid():
        try:
            _watcher.stdin.write(f"{n}\n")
            return _watcher.stdin.flush()
        except OSError:
            _watcher.kill()
            _watcher.wait()
            try:
                _watcher.stdin.close()
            except OSError:
                pass                    # what it wasn't told goes to the next one, below
    _watcher = subprocess.Popen([sys.executable, "-I", "-S", "-c", _WATCH], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                text=True, cwd=os.path.abspath(os.sep), start_new_session=True)
    _ours = os.getpid()
    _watcher.stdin.write("".join(f"{x}\n" for x in _going))
    _watcher.stdin.flush()


def start(cmd: list, **how) -> subprocess.Popen:
    """Like subprocess.Popen, in a group of its own. Give it to `stop` when you are done with it."""
    with _lock:
        if _watcher is None:
            _tell(0)                    # there before the first program, so nothing is unwatched while it starts
        p = subprocess.Popen(cmd, start_new_session=os.name != "nt", **how)
        _going.add(p.pid)
        _tell(p.pid)
    return p


def stop(p: subprocess.Popen) -> None:
    """Done with it. If it is still going it is ended, with all it started."""
    if p.poll() is None:
        try:
            os.killpg(p.pid, signal.SIGKILL) if os.name != "nt" else p.kill()
        except ProcessLookupError:
            pass
        p.wait()
    with _lock:
        _going.discard(p.pid)
        _tell(-p.pid)


def run(cmd: list, *, input=None, timeout: float | None = None, capture_output: bool = False, **how) -> subprocess.CompletedProcess:
    """Like subprocess.run. When the time is up, what the program itself started is stopped too."""
    if capture_output:
        how.update(stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if input is not None:
        how["stdin"] = subprocess.PIPE
    p = start(cmd, **how)
    try:
        out, err = p.communicate(input, timeout)
        return subprocess.CompletedProcess(cmd, p.returncode, out, err)
    finally:
        stop(p)
        for f in (p.stdin, p.stdout, p.stderr):
            if f:
                f.close()
