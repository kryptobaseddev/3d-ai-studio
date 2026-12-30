"""Writing a file so that it is whole at every moment, whatever stops the app or the power.

The new version is written beside the old one, flushed to the disk, and only then takes its name. Use it for every file that
is read again after a restart."""
from __future__ import annotations

import contextlib
import json
import os
import secrets


def write(path: str, data: bytes | str, mode: int | None = None) -> None:
    """`mode` such as 0o600 for secrets; left out, the usual rights."""
    new = f"{path}.{secrets.token_hex(4)}.new"
    fd = os.open(new, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o666 if mode is None else mode)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data.encode() if isinstance(data, str) else data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(new, path)
    except BaseException:
        with contextlib.suppress(OSError):
            os.remove(new)
        raise
    with contextlib.suppress(OSError):               # the new name itself; not every system lets a folder be flushed
        d = os.open(os.path.dirname(os.path.abspath(path)), os.O_RDONLY)
        try:
            os.fsync(d)
        finally:
            os.close(d)


def write_json(path: str, obj, mode: int | None = None, **how) -> None:
    write(path, json.dumps(obj, **how), mode)
