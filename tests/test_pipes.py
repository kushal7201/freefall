"""Waiting for the app's pipe must not stop the brain (pipes.py)."""

from __future__ import annotations

import os
import subprocess
import sys
import threading
import time
from pathlib import Path

import pytest

from freefall import pipes

SRC = str(Path(__file__).parent.parent / "src")


def test_everything_comes_through_until_the_other_end_closes():
    r, w = os.pipe()
    got = []
    t = threading.Thread(target=lambda: got.extend(pipes.chunks(r, every=0.01)))
    t.start()
    os.write(w, b"can")
    time.sleep(0.1)
    os.write(w, b"cel\n")
    time.sleep(0.1)
    assert t.is_alive() and b"".join(got) == b"cancel\n"
    os.close(w)
    t.join(5)
    assert not t.is_alive()
    os.close(r)


def test_a_file_is_read_to_its_end(tmp_path):
    (tmp_path / "x").write_bytes(b"one\n")
    fd = os.open(tmp_path / "x", os.O_RDONLY | getattr(os, "O_BINARY", 0))
    try:
        assert list(pipes.chunks(fd)) == [b"one\n"]
    finally:
        os.close(fd)


CHILD = """
import sys
sys.path.insert(0, {src!r})
from freefall.cli import exit_with_app
exit_with_app()
import time
time.sleep(0.3)
import numpy
print("loaded", flush=True)
time.sleep(60)
"""


@pytest.mark.skipif(sys.platform != "win32", reason="only Windows locks a pipe while a read waits")
def test_a_library_loads_while_the_brain_waits_for_the_app_to_close():
    pytest.importorskip("numpy")
    p = subprocess.Popen(
        [sys.executable, "-B", "-c", CHILD.format(src=SRC)], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    )
    try:
        said = []
        reader = threading.Thread(target=lambda: said.append(p.stdout.readline()), daemon=True)
        reader.start()
        reader.join(30)
        assert said and said[0].strip() == b"loaded", "numpy waits for the read of stdin, and everything for numpy"
        p.stdin.close()
        assert p.wait(10) is not None, "it ends with the app"
    finally:
        p.kill()
        p.wait()
