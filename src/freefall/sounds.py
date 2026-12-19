"""How alike two words sound, whatever letters speech-to-text chose for them.

    "मेनिमाइज़", "minimize"      near
    "डाक मोट", "dark mode"      near
    "note पैड", "notepad"        near
    "collo", "kholo"            near
    "kholo", "band karo"        far

Words are brought to the sounds they are made of, from Latin letters or from
Devanagari, and compared letter by letter: a vowel for another costs little, t
for d a little more, k for m a whole letter. Pure.
"""

from __future__ import annotations

import re
import unicodedata
from functools import lru_cache

# Devanagari consonants as sounds; the breath in "kh" and "bh" is an h that
# hardly counts.
_DEVA = {
    "क": "k", "ख": "kh", "ग": "g", "घ": "gh", "ङ": "n", "च": "c", "छ": "ch", "ज": "j", "झ": "jh", "ञ": "n", "ट": "t", "ठ": "th",
    "ड": "d", "ढ": "dh", "ण": "n", "त": "t", "थ": "th", "द": "d", "ध": "dh", "न": "n", "प": "p", "फ": "f", "ब": "b", "भ": "bh",
    "म": "m", "य": "y", "र": "r", "ल": "l", "ळ": "l", "व": "v", "श": "S", "ष": "S", "स": "s", "ह": "h",
}  # fmt: skip
_DEVA_VOWELS = {
    "अ": "a", "आ": "a", "इ": "i", "ई": "i", "उ": "u", "ऊ": "u", "ऋ": "ri", "ए": "e", "ऐ": "e", "ओ": "o", "औ": "o", "ऑ": "o", "ऍ": "e", "ऎ": "e", "ऒ": "o",
    "ा": "a", "ि": "i", "ी": "i", "ु": "u", "ू": "u", "ृ": "ri", "े": "e", "ै": "e", "ो": "o", "ौ": "o", "ॉ": "o", "ॅ": "e", "ॆ": "e", "ॊ": "o",
}  # fmt: skip
# English spelling to sounds, the longest first.
_SPELLED = tuple(
    (re.compile(p), s)
    for p, s in (
        (r"tion|sion", "Sn"), (r"sch", "sk"), (r"tch", "c"), (r"chr", "kr"), (r"cch?|ch", "c"), (r"sh", "S"), (r"ph", "f"),
        (r"ough|augh", "o"), (r"igh", "ai"), (r"gh", "g"), (r"ck", "k"), (r"^kn", "n"), (r"^wr", "r"), (r"wh", "v"), (r"qu", "kv"), (r"x", "ks"),
        (r"c(?=[eiy])", "s"), (r"c", "k"), (r"q", "k"), (r"dge", "j"), (r"g(?=e\b)", "j"), (r"w", "v"), (r"z", "j"), (r"ee|ea|ie", "i"), (r"oo|ou", "u"),
        (r"ow|oa|au|aw", "o"), (r"ai|ay|ei|ey", "e"), (r"aa", "a"), (r"(?<=[bcdfgjklmnprstvS])e$", ""), (r"y$", "i"),
    )
)  # fmt: skip
_VOWELS = frozenset("aeiou")
_DIGITS = "zero one two three four five six seven eight nine ten".split()
# Sounds people and microphones take for each other.
_NEAR = {
    frozenset(pair)
    for pair in (
        "kg td pb pf bf bv vu sS sj sc Sc cj Sj mn rl rd ld nl jy iy gd kt tp".split()
    )
}  # fmt: skip
_WEAK = {"h": 0.2, "r": 0.45, "y": 0.4, "n": 0.55, "v": 0.6}


def _deva(word: str) -> str:
    out: list[str] = []
    silent = False  # the last consonant still has its own "a"
    letters = unicodedata.normalize("NFD", word)
    for i, ch in enumerate(letters):
        if ch in _DEVA:
            if silent:
                out.append("a")
            out.append(_DEVA[ch])
            silent = True
        elif ch == "़":  # a dot below: z for j, f stays f
            pass
        elif ch == "्":
            silent = False
        elif ch in _DEVA_VOWELS:
            out.append(_DEVA_VOWELS[ch])
            silent = False
        elif ch in "ंँ":
            if silent:
                out.append("a")
            # A nasal vowel at the end is hardly heard: "खोलों" is "खोलो".
            out.append("n" if i + 1 < len(letters) else "")
            silent = False
    return "".join(out)


@lru_cache(maxsize=4096)
def sounds(text: str) -> str:
    """The sounds of a word, or of several read as one."""
    out = []
    for part in re.findall(r"[\u0900-\u097f]+|[^\W\d_]+|\d+", text.lower().replace("'", "")):
        if part.isdigit():
            part = _DIGITS[int(part)] if int(part) <= 10 else part
        if re.match(r"[\u0900-\u097f]", part):
            out.append(_deva(part))
            continue
        s = part
        for pattern, to in _SPELLED:
            s = pattern.sub(to, s)
        out.append(s)
    s = "".join(out)
    s = re.sub(r"([aeiou])[aeiou]+", r"\1", s)  # one vowel for a glide
    return re.sub(r"(.)\1+", r"\1", s)


def _drop(ch: str) -> float:
    return 0.3 if ch in _VOWELS else _WEAK.get(ch, 0.85)


def _swap(a: str, b: str) -> float:
    if a == b:
        return 0.0
    if a in _VOWELS and b in _VOWELS:
        return 0.25
    if frozenset((a, b)) in _NEAR:
        return 0.4
    return 1.0 if a not in _VOWELS and b not in _VOWELS else 0.9


@lru_cache(maxsize=65536)
def _between(a: str, b: str) -> float:
    row = [0.0]
    for ch in b:
        row.append(row[-1] + _drop(ch))
    for x in a:
        last, row = row, [row[0] + _drop(x)]
        for j, y in enumerate(b):
            row.append(min(last[j] + _swap(x, y), last[j + 1] + _drop(x), row[j] + _drop(y)))
    return row[-1]


def _weight(s: str) -> float:
    return sum(0.4 if ch in _VOWELS else 0.3 if ch == "h" else 1.0 for ch in s)


def apart(a: str, b: str) -> float:
    """0 for the same sounds, about 1 for nothing in common."""
    x, y = sounds(a), sounds(b)
    if not x or not y:
        return 1.0
    return _between(x, y) / max(_weight(x), _weight(y), 1.0)


def nearest(word: str, names, limit: float) -> tuple[str, float] | None:
    """The one of `names` that sounds most like `word`, with how far it is;
    None when none is nearer than `limit`. `names`: an iterable of (how it is
    said, what it stands for)."""
    x = sounds(word)
    if not x:
        return None
    heavy, best = _weight(x), None
    for said, name in names:
        y = sounds(said)
        other = _weight(y)
        if not y or abs(heavy - other) > limit * max(heavy, other) + 1.0:
            continue
        far = _between(x, y) / max(heavy, other, 1.0)
        if far < limit and (best is None or far < best[1]):
            best = (name, far)
    return best
