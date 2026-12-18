"""Dictation: what is said is typed, word for word, until the user ends it.

    "dictate"          -> on
    "Dear Sam new line thanks for the flowers" (talk key) -> typed
    "scratch that"     -> the last piece is taken back
    "stop dictating"   -> off

Pure: which words turn it on and off, and what spoken words are written as.
"""

from __future__ import annotations

import re

from .spoken import wording

IDLE_S = 600.0  # nothing said for this long: it is off

ON = "Dictation is on. Hold the talk key and speak: I type what you say. Say “stop dictating” to end it."
OFF = "Dictation is off."

_START = re.compile(
    r"^(?:(?:start|begin|turn on|switch on|enable|open)\s+)?(?:a\s+)?dictat(?:e|ion|ing)(?:\s+mode)?(?:\s+(?:here|on))?$"
    r"|^take\s+(?:a\s+)?dictation$|^(?:type|write)(?:\s+down)?\s+(?:what|everything)\s+i\s+say$",
    re.I,
)
_STOP = re.compile(
    r"^(?:stop|end|finish|quit|exit|turn off|switch off|disable)\s+(?:the\s+)?(?:dictat(?:ing|ion)(?:\s+mode)?|typing|writing)$"
    r"|^dictation\s+off$|^(?:i am|i'm|im)\s+done\s+dictating$",
    re.I,
)
_BACK = re.compile(r"^(?:scratch|delete|undo|remove|erase)\s+(?:that|it|the last (?:part|sentence|bit))$|^undo$", re.I)

# Spoken marks. A speech model writes most of them itself.
_MARKS = (
    (r"\s*[,.]?\s*\bnew paragraph\b[,.]?\s*", "\n\n"),
    (r"\s*[,.]?\s*\b(?:new|next) line\b[,.]?\s*", "\n"),
    (r"[,.]?\s+comma\b[,.]?", ","),
    (r"[,.]?\s+(?:full stop|period)(?=$|\s*\n|\s+(?-i:[A-Z])|[.])[,.]?", "."),
    (r"[,.]?\s+question mark\b[,.]?", "?"),
    (r"[,.]?\s+exclamation (?:mark|point)\b[,.]?", "!"),
)


def starts(text: str) -> bool:
    return bool(_START.match(wording(text).strip(" .!?")))


def stops(text: str) -> bool:
    return bool(_STOP.match(wording(text).strip(" .!?")))


def takes_back(text: str) -> bool:
    return bool(_BACK.match(wording(text).strip(" .!?")))


def written(said: str) -> str:
    """The words as they are typed, a space after them for the next ones."""
    s = " ".join(said.split())
    for spoken, mark in _MARKS:
        s = re.sub(spoken, mark, s, flags=re.I)
    s = re.sub(r"(\n\s*)(\w)", lambda m: m[1] + m[2].upper(), s)
    return s if s.endswith("\n") or not s else s + " "
