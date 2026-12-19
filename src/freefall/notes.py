"""Notes and lists by voice, as plain text files in Documents\\Freefall. The
user can open, change and delete them like any other file.

    "take a note: the key is under the mat"    -> a line in Notes.txt
    "add milk, eggs and bread to my shopping list" -> three in Shopping list.txt
    "remember to call the bank"                -> a line in To-do list.txt
    "what is on my shopping list?"             -> what is in it
    "take milk off my shopping list", "clear my shopping list", "read my notes"

`match` only reads the request. `do` works on the files: run it in a thread.
What is cleared goes to a second file, so it can be fetched back.
"""

from __future__ import annotations

import os
import re
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

from .spoken import wording

MAX_LINES = 500  # of one file
MAX_TEXT = 500  # characters of one line
SHOWN = 40  # lines in an answer
NOTES = "Notes"


@dataclass(frozen=True)
class Ask:
    do: str  # add | show | drop | last | clear
    what: str  # the file: "Notes" or the name of a list
    items: tuple[str, ...] = ()


_LIST = r"(?:(?P<{0}>[\w][\w '&-]{{1,28}}?)\s+)?list"
_MY = r"(?:my|the|our)"
_NOTE = re.compile(
    r"^(?:(?:take|make|write|add|create|save|leave)\s+(?:me\s+)?(?:a|another|the|this)\s+(?:quick\s+|new\s+|short\s+)?(?:note|memo)(?:\s+(?:that|saying|to\s+self|of\s+this))?"
    r"|(?:take|make|write|add)\s+(?:this\s+)?(?:note|down)|note\s+(?:to\s+self|down|that)|(?:jot|write)\s+(?:this\s+|that\s+)?down|new\s+note|note(?=\s*:))"
    r"(?:\s*[:,-]\s*|\s+)(?P<text>.+)$",
    re.I | re.S,
)
_TO_DO = re.compile(
    r"^(?:remember|remind\s+me|do\s+not\s+let\s+me\s+forget|don't\s+let\s+me\s+forget|don't\s+forget)\s+to\s+(?P<what>.+)$",
    re.I,
)
# With a time of day, or after a while, it is a reminder (phrases.py, recipes.py).
_TIMED = re.compile(
    r"\b(?:at|by)\s+(?:\d|noon|midnight)|\b(?:in|after)\s+(?:\d+|an?|half|one|two|three|four|five|ten|fifteen|twenty|thirty)\b.*\b(?:sec\w*|min\w*|hours?)\b"
    r"|\b\d{1,2}(?::\d\d)?\s*(?:am|pm)\b",
    re.I,
)
# "make a note about my trip" asks for a text, "take a note for Sam" for a letter.
_NO_NOTE = re.compile(
    r"^(?:(?:about|for|on|in|to|of|from|with|here|it|this|that|down)\b(?!\s*[:,])|(?:the\s+|some\s+|an?\s+|\w+\s+)?(?:steps|ways|list|reasons|recipe|names|ideas|summary)\b"
    r"|(?:how|what|why)\b)",
    re.I,
)
_ADD = re.compile(
    rf"^(?:add|put|write|include)\s+(?P<items>.+?)\s+(?:to|on|onto|in|into)\s+{_MY}\s+{_LIST.format('list')}$"
    rf"|^(?:add|put)\s+(?:to|on)\s+{_MY}\s+{_LIST.format('list2')}\s*[:,]?\s+(?P<items2>.+)$"
    rf"|^{_LIST.format('list3')}\s*:\s*(?P<items3>.+)$",
    re.I,
)
_SHOW = re.compile(
    r"^(?:(?:show|read|open|tell|give|see|view|check)\s+(?:me\s+)?|what(?:'?s|\s+is|\s+are|\s+do\s+i\s+have)\s+(?:(?:on|in)\s+)?)"
    rf"(?:all\s+)?{_MY}\s+(?:{_LIST.format('list')}|(?P<notes>(?:last\s+)?notes?))(?:\s+(?:aloud|again|please))?$"
    rf"|^{_MY}\s+(?:{_LIST.format('list2')}|(?P<notes2>notes))$"
    r"|^what\s+(?:did\s+i\s+(?:note|write\s+down)|notes\s+do\s+i\s+have|have\s+i\s+noted)(?:\s+down)?$",
    re.I,
)
_DROP = re.compile(
    rf"^(?:remove|delete|take|cross|tick|check|strike|scratch)\s+(?:off\s+|out\s+)?(?P<items>.+?)\s+(?:(?:off|out)\s+)?(?:from|off|of|on)\s+{_MY}\s+{_LIST.format('list')}$",
    re.I,
)
_LAST = re.compile(r"^(?:delete|remove|undo|forget)\s+(?:my|the|that)\s+(?:last|latest|newest)\s+note$", re.I)
_CLEAR = re.compile(
    rf"^(?:clear|empty|erase|reset|delete|start\s+over)\s+(?:all\s+(?:of\s+)?)?{_MY}\s+(?:{_LIST.format('list')}|(?P<notes>notes))$",
    re.I,
)
# Lists of an app, not ours.
_OTHERS = re.compile(
    r"^(?:play|mailing|contact|guest|friends?|block|black|white|reading|wait(?:ing)?|price|drop\s?down|channel|app|windows?|file)$",
    re.I,
)


def _name(said: str | None) -> str | None:
    """The name of a list as its file has it, or None for one of an app."""
    s = " ".join((said or "").replace("-", " ").split()).lower()
    if s in ("", "to do", "todo", "to dos", "task", "tasks"):
        return "To-do list"
    if _OTHERS.match(s):
        return None
    s = {"groceries": "shopping", "grocery": "shopping"}.get(s, s)
    return f"{s[0].upper()}{s[1:]} list"


def _split(text: str) -> tuple[str, ...]:
    parts = re.split(r"\s*[,;]\s*(?:and\s+)?|\s+and\s+(?:also\s+)?", text.strip(" .\"'“”"))
    return tuple(p.strip()[:MAX_TEXT] for p in parts if p.strip())[:30]


def match(text: str) -> Ask | None:
    """What `text` wants done with the notes or a list, or None."""
    if not isinstance(text, str) or len(text) > 1000:
        return None
    s = wording(text).strip().rstrip(" .!?")
    if m := _NOTE.match(s):
        note = " ".join(m["text"].split()).strip(" \"'“”")
        if not note or _NO_NOTE.match(note):
            return None
        return Ask("add", NOTES, (note[0].upper() + note[1:MAX_TEXT],))
    if len(s) > 300 or "\n" in s:
        return None
    if (m := _TO_DO.match(s)) and not _TIMED.search(s):
        return Ask("add", "To-do list", (m["what"].strip()[:MAX_TEXT],))
    if _LAST.match(s):
        return Ask("last", NOTES)
    # "Clear the list" can mean one on the screen.
    if re.search(r"\bthe\s+list\b", s, re.I):
        return None
    if (m := _ADD.match(s)) and (name := _name(m["list"] or m["list2"] or m["list3"])):
        if m["items3"] and not m["list3"]:
            return None  # "list: ..." names none of them
        items = _split(m["items"] or m["items2"] or m["items3"])
        return (
            Ask("add", name, items)
            if items and not re.match(r"^(?:it|this|that|these|those)$", items[0], re.I)
            else None
        )
    if (m := _DROP.match(s)) and (name := _name(m["list"])):
        if re.match(r"^(?:the\s+)?last(?:\s+(?:item|one|thing|entry|line))?$", m["items"], re.I):
            return Ask("last", name)
        items = _split(re.sub(r"^(?:the|my)\s+", "", m["items"], flags=re.I))
        return Ask("drop", name, items) if items else None
    if m := _CLEAR.match(s):
        name = NOTES if m["notes"] else _name(m["list"])
        return Ask("clear", name) if name else None
    if m := _SHOW.match(s):
        if not (m["list"] or m["list2"]) and not re.search(r"\blist$", s, re.I):
            return Ask("show", NOTES)
        name = _name(m["list"] or m["list2"])
        return Ask("show", name) if name else None
    return None


# ------------------------------------------------------------------ the files


def folder() -> Path:
    """Documents\\Freefall, wherever this user's documents are."""
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes

        class Guid(ctypes.Structure):
            _fields_ = [("a", wintypes.DWORD), ("b", wintypes.WORD), ("c", wintypes.WORD), ("d", ctypes.c_ubyte * 8)]

        documents = Guid(
            0xFDD39AD0, 0x238F, 0x46AF, (ctypes.c_ubyte * 8)(0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7)
        )
        path = ctypes.c_wchar_p()
        found = ctypes.windll.shell32.SHGetKnownFolderPath(ctypes.byref(documents), 0, None, ctypes.byref(path))
        try:
            if found == 0 and path.value:
                return Path(path.value) / "Freefall"
        finally:
            ctypes.windll.ole32.CoTaskMemFree(path)
    home = Path.home()
    return (home / "Documents" if (home / "Documents").is_dir() else home) / "Freefall"


def _read(file: Path) -> list[str]:
    try:
        text = file.read_text(encoding="utf-8-sig")
    except FileNotFoundError:
        return []
    return [line.rstrip() for line in text.splitlines() if line.strip()]


def _write(file: Path, lines: list[str]) -> None:
    """The whole file or nothing of it: never half a list."""
    file.parent.mkdir(parents=True, exist_ok=True)
    fd, temp = tempfile.mkstemp(prefix=".freefall-", suffix=".tmp", dir=file.parent)
    try:
        # Notepad of older Windows needs the mark to read UTF-8.
        with os.fdopen(fd, "w", encoding="utf-8-sig", newline="\r\n" if sys.platform == "win32" else "\n") as f:
            f.write("".join(f"{line}\n" for line in lines))
        Path(temp).replace(file)
    except BaseException:
        Path(temp).unlink(missing_ok=True)
        raise


_STAMP = re.compile(r"^(\d{4}-\d\d-\d\d \d\d:\d\d)  ")


def _shown(line: str) -> str:
    """A note with its day as a person writes it."""
    m = _STAMP.match(line)
    try:
        at = time.strptime(m[1], "%Y-%m-%d %H:%M") if m else None
    except ValueError:  # changed by hand
        at = None
    return f"{line[m.end() :]} ({at.tm_mday} {time.strftime('%b, %H:%M', at)})" if m and at else line


def _and(items: tuple[str, ...]) -> str:
    said = [f"“{i if len(i) <= 60 else i[:59].rstrip() + '…'}”" for i in items]
    return said[0] if len(said) == 1 else f"{', '.join(said[:-1])} and {said[-1]}"


def _same(a: str, b: str) -> bool:
    plain = lambda s: re.sub(r"^(?:the|some|a|an)\s+|s$", "", " ".join(s.lower().split()))  # noqa: E731
    return plain(a) == plain(b)


def would(ask: Ask) -> str:
    """What `do` would do (a dry run)."""
    where = "your notes" if ask.what == NOTES else f"your {ask.what[0].lower()}{ask.what[1:]}"
    if ask.do == "add":
        return f"Dry run: would add {_and(ask.items)} to {where}"
    return f"Dry run: would {'change' if ask.do in ('drop', 'last', 'clear') else 'read'} {where}"


def do(ask: Ask, where: Path | None = None, now: float | None = None) -> str:
    """Do it, and say what came of it."""
    where = where or folder()
    file = where / (re.sub(r"[^\w -]", "", ask.what) + ".txt")
    mine = "your notes" if ask.what == NOTES else f"your {ask.what[0].lower()}{ask.what[1:]}"
    try:
        lines = _read(file)
        if ask.do == "add":
            if len(lines) + len(ask.items) > MAX_LINES:
                return f"{mine[0].upper()}{mine[1:]} is full ({MAX_LINES} lines). Clear it first, or delete some lines in {file}."
            if ask.what == NOTES:
                stamp = time.strftime("%Y-%m-%d %H:%M", time.localtime(now))
                _write(file, [*lines, *(f"{stamp}  {i}" for i in ask.items)])
                return f"Noted: {_and(ask.items)}. Say “read my notes” to see them; the file is {file}."
            new = tuple(i for i in ask.items if not any(_same(i, line) for line in lines))
            if not new:
                return f"{_and(ask.items)} {'is' if len(ask.items) == 1 else 'are'} on {mine} already."
            _write(file, [*lines, *new])
            return f"Added {_and(new)} to {mine}. {len(lines) + len(new)} {'thing' if len(lines) + len(new) == 1 else 'things'} on it."
        if not lines:
            return f"{mine[0].upper()}{mine[1:]} {'are' if ask.what == NOTES else 'is'} empty."
        if ask.do == "show":
            shown = [_shown(line) for line in lines[-SHOWN:]]
            more = f"\n\nThe first {len(lines) - SHOWN} are in {file}." if len(lines) > SHOWN else ""
            title = "Your notes" if ask.what == NOTES else ask.what
            return f"{title}:\n\n" + "\n".join(f"- {line}" for line in shown) + more
        if ask.do == "last":
            _write(file, lines[:-1])
            gone = _STAMP.sub("", lines[-1])[:120]
            return f"Deleted the last note: “{gone}”." if ask.what == NOTES else f"Took “{gone}” off {mine}."
        if ask.do == "clear":
            kept = file.with_name(f"{file.stem} (cleared).txt")
            _write(kept, lines)
            _write(file, [])
            return f"Cleared {mine}. What was in it is in {kept}, in case you need it."
        gone = [line for line in lines if any(_same(i, line) for i in ask.items)]
        if not gone:
            return f"{_and(ask.items)} {'is' if len(ask.items) == 1 else 'are'} not on {mine}."
        left = [line for line in lines if line not in gone]
        _write(file, left)
        return f"Took {_and(tuple(gone))} off {mine}. {len(left)} left."
    except (OSError, UnicodeError) as exc:
        why = getattr(exc, "strerror", None) or "it is not plain text"
        return f"I could not use {file}: {why}."
