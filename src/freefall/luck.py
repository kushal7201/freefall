"""A coin, dice, a number, a pick: chance, not a model's favorite.

    "flip a coin"                          -> "Heads"
    "roll two dice"                        -> "4 and 1, together 5"
    "pick a number from 1 to 50"           -> "37"
    "choose between pizza, pasta or salad" -> "Pasta"

Pure but for the chance itself. Anything else is None.
"""

from __future__ import annotations

import random
import re
from collections.abc import Callable

from .spoken import NUMBER, number, wording

_COIN = re.compile(
    r"^(?:(?:flip|toss|throw)\s+(?:me\s+)?(?:a|the|one)?\s*coin|coin\s+(?:flip|toss)|heads\s+or\s+tails)$", re.I
)
_DICE = re.compile(
    rf"^(?:roll|throw|toss)\s+(?:me\s+)?(?:(?P<n>a|an|the|one|some|{NUMBER})\s+)?(?:(?P<sides>{NUMBER})[- ]sided\s+)?"
    r"(?:(?:dice|die)(?:\s+for\s+me)?|(?P<count>\d{1,2})?d(?P<d>\d{1,3}))$",
    re.I,
)
_NUMBER = re.compile(
    r"^(?:(?:give|tell|show|get|pick|choose|generate|think\s+of|say)\s+(?:me\s+)?)?(?:a\s+|any\s+)?(?:random\s+)?number"
    rf"(?:\s+(?:between|from)\s+(?P<a>{NUMBER})\s+(?:and|to|-|through)\s+(?P<b>{NUMBER}))?$",
    re.I,
)
_PICK = re.compile(
    r"^(?:pick|choose|decide)(?:\s+(?:one|something|for\s+me|randomly|at\s+random))*(?:\s+(?:of|from|between|among))?\s*:?\s+"
    r"(?P<from>.+)$",
    re.I,
)
_OR = re.compile(r"\s*,\s*(?:or\s+|and\s+)?|\s+or\s+", re.I)


def _whole(text: str | None, otherwise: int) -> int | None:
    if not text or text.lower() in ("a", "an", "the", "some"):
        return otherwise
    n = number(text)
    return int(n) if n is not None and n == int(n) else None


_chance = random.SystemRandom().randint


def answer(text: str, rand: Callable[[int, int], int] = _chance) -> str | None:
    """The result, or None. `rand(a, b)`: a whole number from a to b."""
    if not isinstance(text, str) or len(text) > 200 or "\n" in text.strip():
        return None
    s = wording(text).strip(" .!?")
    if _COIN.match(s):
        return ("Heads", "Tails")[rand(0, 1)]
    if m := _DICE.match(s):
        many = int(m["count"]) if m["count"] else _whole(m["n"], 1)
        sides = int(m["d"]) if m["d"] else _whole(m["sides"], 6)
        if not many or not sides or not 1 <= many <= 20 or not 2 <= sides <= 1000:
            return None
        rolled = [rand(1, sides) for _ in range(many)]
        if many == 1:
            return f"You rolled {rolled[0]}"
        said = ", ".join(map(str, rolled[:-1])) + f" and {rolled[-1]}"
        return f"{said}, together {sum(rolled)}"
    if m := _NUMBER.match(s):
        if not m["a"]:
            # "number" alone asks for nothing.
            return (
                str(rand(1, 100))
                if re.search(r"random|^(?:pick|choose|think|say|tell|give|generate)", s, re.I)
                else None
            )
        a, b = _whole(m["a"], 0), _whole(m["b"], 0)
        return None if a is None or b is None else str(rand(min(a, b), max(a, b)))
    if (m := _PICK.match(s)) and re.search(r"\sor\s", m["from"], re.I):
        of = [p.strip(" .") for p in _OR.split(m["from"]) if p.strip(" .")]
        # "choose the red or the blue button" names things to press.
        if (
            2 <= len(of) <= 12
            and all(len(p.split()) <= 5 for p in of)
            and not re.search(r"\b(?:button|link|tab|menu|option|files?|folders?)\b", s, re.I)
        ):
            got = of[rand(0, len(of) - 1)]
            return got[0].upper() + got[1:]
    return None
