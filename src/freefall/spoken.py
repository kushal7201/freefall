"""How people word a request: what politeness and speech-to-text put around it,
and numbers, percentages and lengths of time, in digits or in words.

    "Hey Freefall, could you please open Notepad for me?"  -> "open Notepad"
    "fifty percent", "50%", "half", "max"                  -> 50, 50, 50, 100
    "an hour and a half", "90 min", "1h30"                 -> 5400

English only, and pure: the instant commands (phrases.py) match on what comes
out, without a model.
"""

from __future__ import annotations

import re
import unicodedata

# A request starts with one of these, so what stands before it is no part of it.
_DO = (
    r"(?:open|close|play|pause|stop|search|find|google|look\s+up|turn|switch|set|start|launch|show|type|write|scroll|go|make|create|take|mute"
    r"|unmute|lock|minimi[sz]e|maximi[sz]e|put|click|press|remind|tell|send|delete|copy|paste|save|print|increase|decrease|raise|lower|check)\b"
)
# Before a request. Each may be followed by a comma.
_BEFORE = re.compile(
    r"^(?:"
    r"(?:(?:hey|hi|hello|okay|ok|yo)[,\s]+)?free\s?fall\b"
    r"|please\b|kindly\b|(?:um+|uh+|er+|hmm+|okay|ok|alright|so|now|then|just|also)\b(?=[,\s]+\S)"
    r"|(?:can|could|would|will)\s+you\b|(?:go\s+ahead\s+and|let's|lets)\b"
    r"|(?:i\s+(?:want|need)|i'd\s+like|i\s+would\s+like)(?:\s+you)?\s+to\b"
    # Said again, because it did not work: "No, I told you to open ...".
    r"|i(?:'m|'ve)?\s+(?:(?:just|already|have|had|am|was)\s+)*(?:told|asked|asking|telling|wanted)(?:\s+(?:you|freefall))?\s+to\b"
    rf"|i(?:'m)?\s+(?:(?:just|already|am|was)\s+)*(?:said|saying|meant|mean)(?:\s+to)?\b(?=[,:\s]+{_DO})"
    rf"|(?:no|nope|hey|listen|look|actually|sorry|wait|again|first)\b(?=[,.!\s]+(?:{_DO}|please\b|i\s+(?:said|told|asked|want|meant)\b))"
    # "Can you open ..." with its first word lost.
    rf"|you\s+(?:(?:should|must|have\s+to|need\s+to)\s+)?(?={_DO})"
    r")[,.!\s]*",
    re.I,
)
# After it.
_AFTER = re.compile(
    r"[,\s]+(?:please|thanks|thank\s+you|for\s+me|(?:right\s+)?now|real\s+quick|quickly|immediately|"
    r"if\s+you\s+can|will\s+you|would\s+you|can\s+you|okay|ok)$",
    re.I,
)
_PLEASE = re.compile(r"(?:[,\s]+please|[,.!]\s*(?:thanks|thank\s+you))$", re.I)
_END = " \t.!?,;:…"


def wording(text: str) -> str:
    """The request without the politeness around it, in the user's own letters.
    "thank you" goes only after a comma: it can be what to type or search."""
    s = " ".join(unicodedata.normalize("NFC", text).replace("’", "'").split())
    while True:
        cut = _BEFORE.sub("", s, count=1)
        if not cut:
            break  # "please" or "Freefall" on its own asks for nothing
        if cut == s:
            break
        s = cut
    core = s.rstrip(" .!?")
    while m := _PLEASE.search(core):
        core = core[: m.start()].rstrip(_END)
        s = core
    return s


def bare(text: str) -> str:
    """`wording` without a final "for me" or "now" and punctuation, for a
    request that ends in a name."""
    s = wording(text).rstrip(_END)
    while m := _AFTER.search(s):
        s = s[: m.start()].rstrip(_END)
    return s


def tight(text: str) -> str:
    """`wording`, as the fixed phrases are compared: lower case, no
    punctuation around or between words, "for me" and "now" gone, percent
    signs and hyphens as words."""
    s = bare(text).lower()
    s = re.sub(r"\s*%", " percent", s)
    s = re.sub(r"(?<=\w)-(?=\w)", " ", s)
    s = re.sub(r"(?<!\d)[,.](?!\d)|[,.](?=\s|$)|[!?;]", " ", s)
    return " ".join(s.split())


_ONES = {
    w: n
    for n, w in enumerate(
        "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen "
        "seventeen eighteen nineteen".split()
    )
}
_TENS = {w: 10 * n for n, w in enumerate("twenty thirty forty fifty sixty seventy eighty ninety".split(), 2)}
_TENS["fourty"] = 40
# A number as it can stand in a phrase: 40, 2.5, forty, forty five, a hundred, one hundred twenty.
_WORD = "|".join([*_ONES, *_TENS])
NUMBER = rf"(?:\d+(?:\.\d+)?|(?:(?:a|one|two|three|four|five|six|seven|eight|nine)\s+)?hundred(?:\s+(?:and\s+)?(?:{_WORD}))*|(?:{_WORD})(?:\s+(?:{_WORD}))?)"


def number(text: str) -> float | None:
    """`text` as a number ("40", "2.5", "forty five", "a hundred"), or None."""
    s = text.strip().lower()
    if re.fullmatch(r"\d{1,6}(?:\.\d{1,3})?", s):
        return float(s)
    words = [w for w in s.replace("-", " ").split() if w != "and"]
    if not words:
        return None
    total = 0
    if "hundred" in words:
        at = words.index("hundred")
        ahead = words[:at]
        if len(ahead) > 1 or (ahead and ahead[0] != "a" and not 1 <= _ONES.get(ahead[0], 0) <= 9):
            return None
        total = 100 * (1 if not ahead or ahead[0] == "a" else _ONES[ahead[0]])
        words = words[at + 1 :]
        if not words:
            return float(total)
    if len(words) == 1 and words[0] in _ONES | _TENS:
        return float(total + (_ONES | _TENS)[words[0]])
    if len(words) == 2 and words[0] in _TENS and 1 <= _ONES.get(words[1], 0) <= 9:
        return float(total + _TENS[words[0]] + _ONES[words[1]])
    return None


_LEVELS = {
    "max": 100,
    "maximum": 100,
    "the max": 100,
    "the maximum": 100,
    "full": 100,
    "the highest": 100,
    "half": 50,
    "halfway": 50,
    "a half": 50,
    "a quarter": 25,
    "quarter": 25,
    "three quarters": 75,
    "min": 0,
    "minimum": 0,
    "the minimum": 0,
    "the lowest": 0,
    "nothing": 0,
}
# A level as it can stand in a phrase: 40, 40 percent, forty percent, max, half.
LEVEL = rf"(?:{NUMBER}(?:\s+percent)?|{'|'.join(sorted(_LEVELS, key=len, reverse=True))})"


def percent(text: str) -> int | None:
    """`text` as a level from 0 to 100, or None."""
    s = " ".join(text.lower().replace("%", " percent").split())
    if s in _LEVELS:
        return _LEVELS[s]
    n = number(s.removesuffix(" percent"))
    return int(n) if n is not None and 0 <= n <= 100 and n == int(n) else None


_UNITS = {
    unit: seconds
    for seconds, names in (
        (3600, "hour hours hr hrs h"),
        (60, "minute minutes min mins m"),
        (1, "second seconds sec secs s"),
    )
    for unit in names.split()
}
_TOKEN = re.compile(r"\d+(?:\.\d+)?|[a-z]+")


def _amount(words: list[str], i: int) -> tuple[float, int] | None:
    """The amount in front of a unit of time at words[i], and where it ends."""
    if words[i : i + 1] == ["a"] and words[i + 1 : i + 2] in (["half"], ["quarter"], ["couple"]):
        i += 1
    for start, value in (
        (["three", "quarters", "of", "an"], 0.75),
        (["quarter", "of", "an"], 0.25),
        (["quarter"], 0.25),
        (["half", "an"], 0.5),
        (["half", "a"], 0.5),
        (["half"], 0.5),
        (["couple", "of"], 2.0),
        (["couple"], 2.0),
        (["a"], 1.0),
        (["an"], 1.0),
    ):
        if words[i : i + len(start)] == start:
            # "a hundred" is a number, not one of something.
            if words[i + len(start) : i + len(start) + 1] == ["hundred"]:
                continue
            return value, i + len(start)
    for size in (4, 3, 2, 1):
        said = words[i : i + size]
        n = number(" ".join(said)) if len(said) == size and said[-1] != "and" else None
        if n is not None:
            i += size
            if words[i : i + 3] == ["and", "a", "half"]:
                return n + 0.5, i + 3
            return n, i
    return None


def duration(text: str) -> int | None:
    """`text` as a length of time in whole seconds, or None: "10 minutes",
    "half an hour", "an hour and a half", "1 hour 30 minutes", "1h30m"."""
    words = _TOKEN.findall(text.lower())
    if not words or len(words) > 12 or re.sub(r"[\s\w.,-]", "", text):
        return None
    total, i, last = 0.0, 0, None
    while i < len(words):
        if last is not None and words[i] == "and":
            i += 1
        amount = _amount(words, i) if i < len(words) else None
        if amount is None:
            return None
        value, i = amount
        if i >= len(words):
            # "1h30" and "an hour thirty": the next smaller unit.
            if last is None or last == 1 or value >= 60:
                return None
            unit = last // 60
        elif (unit := _UNITS.get(words[i])) is None:
            return None
        else:
            i += 1
        if last is not None and unit >= last:
            return None  # "5 minutes 2 hours" is not how anybody says it
        total += value * unit
        last = unit
        if words[i : i + 3] == ["and", "a", "half"]:
            total += unit / 2
            i += 3
    return round(total) if total >= 1 else None


def leading_duration(text: str) -> tuple[int, str] | None:
    """The length of time `text` begins with, and the rest of it:
    "ten minutes for the pasta" -> (600, "for the pasta")."""
    words = text.split()
    for n in range(min(len(words), 9), 0, -1):
        if (seconds := duration(" ".join(words[:n]).rstrip(_END))) is not None:
            return seconds, " ".join(words[n:])
    return None


def trailing_duration(text: str) -> tuple[str, int] | None:
    """What comes before a final "in ten minutes", and that time."""
    for m in reversed(list(re.finditer(r"\s+in\s+", text, re.I))):
        if (seconds := duration(text[m.end() :].rstrip(_END))) is not None:
            return text[: m.start()], seconds
    return None
