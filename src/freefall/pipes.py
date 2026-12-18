"""Read what another program writes into a pipe, without a read that waits.

The app keeps the brain's stdin open: the brain ends when it closes, and "cancel"
comes through it. On Windows a read that waits keeps the pipe locked, and a
library that looks at stdin while it is loaded (the OpenBLAS in numpy does)
waits for that lock, with the lock on loading libraries in its hand. Then
nothing can be loaded any more and the whole brain stands still. So here the
pipe is only asked how much is in it.
"""

from __future__ import annotations

import os
import sys
import time
from collections.abc import Iterator

EVERY_S = 0.25
_FILE_TYPE_PIPE = 3


def chunks(fd: int, every: float = EVERY_S) -> Iterator[bytes]:
    """What comes through `fd`, piece by piece, until its other end closes."""
    if sys.platform == "win32":
        import msvcrt

        import _winapi

        pipe = msvcrt.get_osfhandle(fd)
        if _winapi.GetFileType(pipe) == _FILE_TYPE_PIPE:
            while True:
                try:
                    waiting = _winapi.PeekNamedPipe(pipe, 0)[0]
                except OSError:
                    return  # closed
                if waiting:
                    yield os.read(fd, waiting)
                else:
                    time.sleep(every)
    while data := os.read(fd, 4096):
        yield data
