"""Which of the texts speech-to-text had for one recording was said.

A speech model gives its best text and the next best ones, and for Hindi and
English two models listen. What people say to Freefall is mostly a command it
knows, so of texts that sound alike the one that is such a command is the
likeliest: "doc mode बंद करो", "doc मोट बंद करो", "dark mode बंद करो".

`sense` says how much of a command a text is, `others` what else a text that
means nothing may have been, and `choose` picks. Pure.
"""

from __future__ import annotations

from collections.abc import Callable, Sequence

from . import hinglish, misheard, phrases, recipes, small_talk, sounds, this_pc
from .audio.utterance import is_stop

CAN = frozenset({"open", "system"})
# A command word for word; one that takes any words ("search for ...", "type
# ...") or a question; one whose thing is not known here ("open bhaag sahab");
# nothing.
KNOWN, WORDS, MAYBE, NOTHING = 3, 2, 1, 0
# How much less sure a model may be of a text than of its best one. One word
# wrong in two weighs more than in eight.
MARGIN, SHORT_MARGIN, CLOSE = 0.45, 0.7, 0.07
# Two texts that can be the same sentence (sounds.py).
ALIKE = 0.42


# Any: what "go back" and "next tab" mean takes an app they are said in.
_APP = "chrome"


def known(text: str) -> bool:
    """An English request that is a command, word for word."""
    if is_stop(text) or small_talk.asks_about_freefall(text) or this_pc.match(text) is not None:
        return True
    steps = phrases.match(text, can=CAN, platform="windows", app=_APP)
    if steps is None:
        return recipes.match(text, can=CAN, first=True) is not None or recipes.match(text, can=CAN) is not None
    one = steps[0]
    if len(steps) == 1 and one.kind == "open":
        return phrases.knows(one.text)
    return len(steps) > 1 or one.kind not in ("type", "press") or len(text.split()) > 1


# The rest of these sentences can be anything, so it proves nothing.
_FREE = (
    "type",
    "write",
    "search",
    "play",
    "find",
    "google",
    "message",
    "remind",
    "tell",
    "what does",
    "make a note",
    "call ",
    "add ",
)


def sense(text: str) -> int:
    """How much of a command `text` is, in Hindi or in English."""
    from .brain import lite

    hindi = hinglish.to_english(text)
    english = hindi or text
    if not hinglish.is_hindi(text):
        hindi = None  # English, in whatever letters
    elif hindi is None and not is_stop(text):
        return NOTHING  # "write ने इस कम कर दो" types nothing
    if known(english):
        return WORDS if english.lower().startswith(_FREE) else KNOWN
    if small_talk.reply(english) is not None or lite.is_question(english):
        return WORDS
    steps = phrases.match(english, can=CAN, platform="windows", app=_APP)
    if steps is not None:
        return MAYBE if steps[0].kind == "open" else WORDS
    if hindi is None:
        return NOTHING
    return WORDS if hindi.lower().startswith(_FREE) else MAYBE


def others(text: str) -> list[tuple[str, float]]:
    """Other requests a sentence may have been that means nothing as it was
    heard, in English, the likeliest first, with how far it is from them: 0 is
    a slip that is known. Guesses: see `meant`."""
    out: dict[str, float] = {}
    for reading, far in (*((r, 0.0) for r in misheard.corrected(text)), *misheard.alike(text)):
        english = hinglish.to_english(reading) or reading
        for said in (english, *(misheard.corrected(english) if english != reading else ())):
            if said.lower() != text.lower():
                out.setdefault(said, far)
    return list(out.items())


# A reading this near is done; one further off is asked about first. Nearer
# still when the words had a meaning of their own ("open Photo Shop").
SURE, SAME = 0.22, 0.12


def meant(text: str) -> tuple[str, float] | None:
    """The command `text` was, when it is none as it was heard but sounds like
    one that is known, in English, and how far it is from that."""
    for reading, far in others(text):
        if known(reading):
            steps = phrases.match(reading, can=CAN, platform="windows", app=_APP)
            named = steps is not None and len(steps) == 1 and steps[0].kind == "open" and phrases.knows(steps[0].text)
            if misheard.believable(reading, named):
                return reading, far
    return None


def choose(readings: Sequence[str], strip: Callable[[str], str | None] = lambda _: None) -> str:
    """The one of `readings`, the likeliest first, that was said. `strip`
    takes the name Freefall off one that has it."""
    asks = [(reading, strip(reading) or reading) for reading in readings]
    senses = [sense(ask) for _, ask in asks]
    for (reading, ask), what in zip(asks, senses):
        if what < WORDS:
            continue
        if what == KNOWN or is_free(ask):
            return reading
        # A question, or words: "what scientist did" may be "what time is it".
        for (other, its), known_one in zip(asks, senses):
            if known_one == KNOWN and sounds.apart(ask, its) < ALIKE:
                return other
        return reading
    for reading, ask in asks:
        if meant(ask) is not None:
            return reading
    return readings[0] if readings else ""


def is_free(text: str) -> bool:
    """A command that takes any words: "search for ...", "type ..."."""
    return (hinglish.to_english(text) or text).lower().startswith(_FREE)


def ranked(readings: Sequence[tuple[str, float]]) -> list[str]:
    """One model's texts with how sure it is of each, the likeliest first: what
    it is much less sure of is left out, and of two that it can hardly tell
    apart the one with words that are known goes first."""
    if not readings:
        return []
    top = readings[0][1]
    few = len(readings[0][0].split()) <= 2
    kept = [(text, score) for text, score in readings if score >= top - (SHORT_MARGIN if few else MARGIN)]
    close = [text for text, score in kept if score >= top - CLOSE]
    close.sort(key=misheard.strange)  # stable: the surer one first among equals
    return [*close, *(text for text, _ in kept if text not in close)]
