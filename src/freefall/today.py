"""What time and what day it is on this computer, written the way the user's
Windows writes them. Elsewhere, or when Windows does not say, 24 hours and
English names."""

from __future__ import annotations

import ctypes
import sys
from datetime import datetime

_TIME_NOSECONDS = 2
_DATE_LONGDATE = 2


class _SystemTime(ctypes.Structure):
    _fields_ = [
        (name, ctypes.c_uint16)
        for name in ("year", "month", "weekday", "day", "hour", "minute", "second", "millisecond")
    ]


def _windows(now: datetime, *, day: bool, flags: int = 0, picture: str | None = None) -> str:
    """GetDateFormatEx or GetTimeFormatEx in the user's own format; "" when
    that fails or this is not Windows."""
    if sys.platform != "win32":
        return ""
    at = _SystemTime(now.year, now.month, 0, now.day, now.hour, now.minute, now.second, 0)
    out = ctypes.create_unicode_buffer(120)
    kernel32 = ctypes.windll.kernel32
    if day:
        n = kernel32.GetDateFormatEx(None, flags, ctypes.byref(at), picture, out, len(out), None)
    else:
        n = kernel32.GetTimeFormatEx(None, flags, ctypes.byref(at), picture, out, len(out))
    return " ".join(out.value.split()) if n else ""


def time_now(now: datetime | None = None) -> str:
    """ "It is 14:05." """
    now = now or datetime.now()
    return f"It is {_windows(now, day=False, flags=_TIME_NOSECONDS) or now.strftime('%H:%M')}."


def date_now(now: datetime | None = None) -> str:
    """ "Today is Saturday, 19 December 2026." """
    now = now or datetime.now()
    day = _windows(now, day=True, picture="dddd") or now.strftime("%A")
    date = _windows(now, day=True, flags=_DATE_LONGDATE) or f"{now.day} {now.strftime('%B %Y')}"
    return f"Today is {date if day.lower() in date.lower() else f'{day}, {date}'}."
