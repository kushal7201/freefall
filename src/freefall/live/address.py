"""Is this said to Freefall? Rules over one transcript, for hands-free on this
computer (live/local.py), where a TV, a call or people in the room are heard
too.

- With its name at the start ("Freefall, open Notepad", "hey Freefall") or at
  the end ("open the calculator, Freefall") it is. Speech-to-text writes the
  name as "free fall" and, less often, "freefold", "three fold" or "free
  ball": those count only next to words people use to ask for something. Talk
  about falling ("free fall is ...", "the market is in free fall") does not.
- For a few seconds after Freefall answered, a request needs no name, when it
  sounds like one; after Freefall asked something, any answer counts.
- A stop word alone also counts while a task runs.
"""

from __future__ import annotations

import difflib
import re
from dataclasses import dataclass

from .. import heard, hinglish, instant, sounds
from ..audio.utterance import clean_transcript, is_stop

_HEY = r"(?:hey|hi|hello|ok|okay|o\.?k\.?|yo)"
_NAME = r"free[\s-]?falls?"
# What Parakeet, Whisper and Moonshine wrote for the name in the tests.
_LIKE = r"(?:free|freed|three|pre|tree|fee|3)[\s-]?(?:falls?|folds?|ball|foal|form|hall|fault)"
# And what it wrote for the name through a laptop's microphone across a room.
# Some of it is ordinary speech, so it counts only before a command that is
# known word for word.
_FAR = re.compile(
    r"(?:(?:free|freed|fre|frey|fry|three|tree|pre|brie|bree|fee|we|v|be|3)[\s-]?(?:fol|foll|folk|folks|folden|follow|paul|pall|poll|pole|pal|pa|ball|baal|bowl|boy|all|call"
    r"|hall|hold|point|port|phone|forward|vault|volt|fault|ford|fort|form|four|for|full|fell|fill|fuel|people|fly|five|wall|while|will)"
    r"|free|freefold|freeform|freeport|breeball|prepau|prepale|prepaid|preferred|prefer|prepared|prepare|preford|prepoint|preferring|preview|people|purple|refall|recall|referral|rainfall"
    r"|april|every ball|pref)\b[\s,.:;!?-]*",
    re.I,
)
# The name and nothing else, the way it comes across a room.
_FAR_ALONE = re.compile(
    r"^(?:(?:hey|hi|hello|ok|okay)\b[\s,.]*)?(?:free|three|tree|pre|brie|bree)[\s-]?"
    r"(?:fol|foll|folk|folks|paul|pall|poll|pole|ball|baal|boy|full|vault|falls?|folds?|call|phone)\W*$",
    re.I,
)
_SEP = r"[\s,.:;!?-]*"
_LEAD = re.compile(rf"^(?:(?:uh|um|so|and|well|now|alright)\b{_SEP})*(?P<hey>{_HEY}\b{_SEP})?", re.I)
_START = re.compile(rf"(?:(?P<name>{_NAME})|(?P<like>{_LIKE}))\b{_SEP}", re.I)
_MIDDLE = re.compile(rf"\b{_HEY}\b{_SEP}{_NAME}\b{_SEP}", re.I)
# One or two words before the name: "or can freefall set a timer" was "okay Freefall, ...".
_NEARLY = re.compile(
    rf"^(?:(?!(?:in|the|of|into|during|from|like|is|was)\b)[\w']+[\s,]+){{1,2}}(?:{_NAME}|{_LIKE})\b{_SEP}", re.I
)
_END = re.compile(
    rf"^(?P<rest>.*?){_SEP}\b(?:(?P<name>{_NAME})|(?P<like>{_LIKE}))(?:{_SEP}please)?[\s.!?]*$", re.I | re.S
)
# "Free fall is ...": talk about falling, unless it is a question.
_ABOUT = re.compile(
    r"^(?:is|was|are|were|has|had|means?|refers|occurs|happens|happened|of|from|motion|speed|velocity|acceleration"
    r"|rides?|lifts?|jump|jumps|jumping|tower|experiment|equations?|problems?)\b",
    re.I,
)
# "... in free fall", "what is free fall": the name is part of the sentence.
# "Threefold increase": the word, not the name.
_GROWTH = re.compile(r"^(?:increase|decrease|raise|lower|higher|more|less)\b", re.I)
_INSIDE = re.compile(
    r"\b(?:in|into|a|an|the|of|from|like|during|to|with|and|or|this|that|is|was|called|named|my|your|by|about|for|on"
    r"|went|go|goes|going)\s*$",
    re.I,
)
_VERBS = (
    "open close start stop cancel quit exit launch run scroll click press tap hit type write search find look google"
    " set turn mute unmute play pause resume show tell give what what's whats how why when where who which can could"
    " would will please go make take send reply answer copy paste cut delete remove undo redo zoom next previous new"
    " minimize maximise maximize minimise restore switch fix correct translate summarize summarise explain describe"
    " read remind call create add save download upload lock sleep help draw move rename select highlight do does did"
    " is are check increase decrease raise lower put change replace insert fill clear refresh reload back forward"
    " page volume brightness louder quieter bigger smaller try again repeat let lets let's don't wait"
).split()
_VERB = re.compile(r"^(?:" + "|".join(map(re.escape, sorted(_VERBS, key=len, reverse=True))) + r")s?(?![\w'])", re.I)
_SO = re.compile(rf"^(?:(?:and|then|now|no|so|also|actually|ok|okay|wait|sorry){_SEP})+", re.I)
_WISH = re.compile(r"^(?:i(?:'d| would) like|i (?:want|need|meant|said)|we (?:want|need))\b", re.I)
_WHICH = re.compile(
    r"\b(?:ones?|first|second|third|fourth|last|other|left|right|top|bottom|window|tab|file|folder|app|page)\b", re.I
)
_YES_NO = re.compile(
    r"^(?:yes|yeah|yep|yup|sure|no|nope|nah|ok|okay|correct|right|of course|go ahead|do it|please do|don't"
    r"|yes please|no thanks|no thank you|yes do it|i confirm|confirm|approve|allow|deny)$",
    re.I,
)
_CHATTER = re.compile(
    r"^(?:(?:uh|um|hm+|mm+|mhm|huh|oh|ah|eh|wow|bye|goodbye|hello|hi|hey|thanks|thank you|thank you very much"
    r"|thanks a lot|great|good|nice|cool|perfect|alright|all right|got it|i see|well|so|and|but|the|a|i|you|it)\s*)+$",
    re.I,
)
MAX_FOLLOW_UP_WORDS = 25


@dataclass(frozen=True)
class Said:
    """kind: "other" (not for Freefall), "name" (only its name), "stop" or
    "request". `text`: the request without the name. `named`: it said the name."""

    kind: str
    text: str = ""
    named: bool = False


OTHER = Said("other")


def _bare(text: str) -> str:
    """Words only, for the whole-utterance checks."""
    return " ".join(re.sub(r"[^\w' ]+", " ", text).split())


def _asks(text: str) -> bool:
    """Starts the way people ask for something."""
    return bool(_VERB.match(_SO.sub("", text.strip())))


# People ask these of each other: "mummy ko phone kar lena".
_AMONG_PEOPLE = re.compile(r"(?:call|message|tell|write an email to)\b", re.I)


def command(text: str) -> bool:
    """A command that is known, in English or Hindi: people say "open the
    door" to each other, not "open Notepad"."""
    hindi = hinglish.to_english(text) if hinglish.is_hindi(text) else None
    if hindi is not None and _AMONG_PEOPLE.match(hindi):
        return False
    if heard.known(hindi or text) or hindi is not None and heard.sense(text) == heard.WORDS:
        return True
    guess = heard.meant(text)
    return guess is not None and guess[1] <= heard.SURE


_NAME_SAID = "फ्रीफॉल"
_IT_IS, _MAY_BE = 0.12, 0.42  # how far from the name by its sound (sounds.py)


def _by_sound(text: str) -> str | None:
    """What follows the name when it was written in Hindi letters or as words
    that sound like it ("फ्री फॉल", "फिर फाइल", "Preefall"): those count before a
    command that is known."""
    words = text.split()
    for start in (0, 1):  # one word before it: "hey", or what became of it
        for end in (start + 2, start + 1):
            if end > len(words):
                continue
            far = sounds.apart(" ".join(words[start:end]), _NAME_SAID)
            rest = " ".join(words[end:]).strip()
            written = start == 0 and far < _IT_IS and re.match(r"[\u0900-\u097f]", words[0]) is not None
            if written or far < _MAY_BE and rest and command(rest):
                return rest
    return None


def without_name(text: str) -> str | None:
    """What was asked of Freefall by name ("" for the name alone), else None."""
    if _FAR_ALONE.match(text):
        return ""
    lead = _LEAD.match(text)
    start = _START.match(text, lead.end())
    if start:
        rest = text[start.end() :].strip()
        about = _ABOUT.match(rest) and not rest.endswith("?")
        sure = start["name"] or lead["hey"] or (_asks(rest) and not _GROWTH.match(rest)) or command(rest)
        if sure and not about:
            again = without_name(rest) if rest else None  # "Freefall, Freefall, open ..."
            return rest if again is None else again
    if (far := _FAR.match(text, lead.end())) and command(rest := text[far.end() :].strip()):
        return rest
    if called := _MIDDLE.search(text):  # after somebody else's words
        return text[called.end() :].strip()
    if (nearly := _NEARLY.match(text)) and _asks(rest := text[nearly.end() :].strip()) and not _GROWTH.match(rest):
        return rest
    end = _END.match(text)
    if end and end["rest"].strip():
        rest = re.sub(r"[\s,]+please$", "", end["rest"].strip(" ,;:-"), flags=re.I)
        if not _INSIDE.search(rest) and (_asks(_polite(rest)) or _WISH.match(rest) or command(rest)):
            return rest
    return _by_sound(text)


def _polite(text: str) -> str:
    return re.sub(rf"^(?:{_HEY}|please)\b{_SEP}", "", text, flags=re.I)


def follows_up(text: str) -> bool:
    """Right after an answer: whether these words, without the name, are a
    request and not people talking or a video."""
    words = _bare(text)
    if not words or len(words.split()) > MAX_FOLLOW_UP_WORDS or _YES_NO.match(words) or _CHATTER.match(words):
        return False
    if len(words.split()) > 1 and command(text):
        return True
    if instant.match(text) is not None or _asks(words) or _WISH.match(_SO.sub("", words)):
        return len(words.split()) > 1 or instant.match(text) is not None or words.lower() in _ALONE
    return len(words.split()) <= 5 and bool(_WHICH.search(words))


_ALONE = {
    "undo",
    "redo",
    "copy",
    "paste",
    "mute",
    "unmute",
    "pause",
    "play",
    "resume",
    "louder",
    "quieter",
    "again",
    "help",
    "screenshot",
}


def answers(text: str) -> bool:
    """Freefall asked something: anything but a cough or a thank you."""
    words = _bare(text)
    return bool(words) and (bool(_YES_NO.match(words)) or not _CHATTER.match(words))


def only_yes_or_no(text: str) -> bool:
    return bool(_YES_NO.match(_bare(text)))


def understand(text: str, *, follow_up: bool = False, asked: bool = False, busy: bool = False) -> Said:
    """What one utterance means. `follow_up`: said within the seconds after
    Freefall answered; `asked`: it ended on a question; `busy`: a task runs."""
    text = clean_transcript(text)
    if not text:
        return OTHER
    rest = without_name(text)
    named = rest is not None
    if is_stop(rest if named else text):
        return Said("stop", named=named) if named or follow_up or busy else OTHER
    if named:
        # One word nobody asks with ("Freefall, dog") was misheard: "Yes?".
        answer = asked or (busy and only_yes_or_no(rest))
        if len(_bare(rest).split()) > 1 or _asks(rest) or instant.match(rest) is not None or answer:
            return Said("request", rest, True)
        return Said("name", named=True)
    if follow_up and (answers(text) if asked else follows_up(text)):
        return Said("request", text)
    return OTHER


def echoes(text: str, reply: str) -> bool:
    """`text` is mostly the words of `reply`, in the same order: the computer
    heard itself read it out."""
    heard, said = _bare(text).lower().split(), _bare(reply).lower().split()
    if not heard or not said:
        return False
    same = sum(b.size for b in difflib.SequenceMatcher(None, heard, said, autojunk=False).get_matching_blocks())
    return same >= 0.7 * len(heard)
