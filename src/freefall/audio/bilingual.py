"""Hindi, English, and the two in one sentence, with two small models.

Shruti (shruti.py) writes Hindi and mixed sentences, Parakeet (parakeet.py)
English, and each is poor at the other's. So:

- The one that understood the last sentence listens first. Is its text a
  command that is known, that is the answer, and the other is not asked: half a
  second for a sentence of three on a two-core laptop.
- Otherwise both listen, and heard.py picks the text that is a command, or
  else the one in the language that was spoken.
- Shruti writes words for a cough, a click or a fan ("thank you very much").
  Parakeet writes nothing for those, and nearly always something for speech in
  any language. So what it hears nothing in was nothing.
"""

from __future__ import annotations

import re

from .. import heard, hinglish

# Shruti's mean log probability for a command that needs no second opinion, and
# the least of any speech: 98 of 100 sentences across a room had more, two of
# three noises less.
SURE, FAINT = -0.5, -1.0
# One text of these alone is a hum or a breath.
_HUM = re.compile(
    r"^(?:(?:ह्?म्+|हूँ|हू|हाँ|अ+|आ+|ओ+|उ+|h+m+|uh+|um+|oh+|ah+)[\s.,!?]*)+$|^\s*thank you(?: very much)?[.!]?\s*$", re.I
)
# The same word or words, again and again: a model that lost the thread.
_LOOP = re.compile(r"(?<!\S)(\S+(?:\s+\S+){0,3}?)(?:\s+\1){3,}(?!\S)")


def unlooped(text: str) -> str:
    """Without what a model writes over and over: "आई आई आई आई" is "आई"."""
    return _LOOP.sub(r"\1", text)


class Bilingual:
    def __init__(self, hindi, english, strip=lambda _: None):
        """`strip` takes the name Freefall off a request that has it."""
        self.hindi, self.english, self.strip = hindi, english, strip
        self.hindi_first = False

    def _known(self, text: str) -> bool:
        return heard.sense(self.strip(text) or text) == heard.KNOWN

    def recognize(self, wave, sample_rate: int = 16_000, language: str = "") -> str:
        if language == "en":
            return self.english.recognize(wave)
        english = None
        if not self.hindi_first and language != "hi":
            english = self.english.recognize(wave).strip()
            if not english or self._known(english):
                return english
        found = [(unlooped(text), score) for text, score in self.hindi.readings(wave, language)]
        found = [(text, score) for text, score in found if score >= FAINT and not _HUM.match(text)]
        readings = heard.ranked(found)
        if english is None:
            if readings and found[0][1] >= SURE:
                best = heard.choose(readings, self.strip)
                if hinglish.is_hindi(best) and self._known(best):
                    return best
            english = self.english.recognize(wave).strip()
            if not english:
                return ""
        if not readings:
            return english
        spoken = hinglish.is_hindi(readings[0])
        text = heard.choose([*readings, english] if spoken else [english, *readings], self.strip)
        self.hindi_first = hinglish.is_hindi(text)
        return text
