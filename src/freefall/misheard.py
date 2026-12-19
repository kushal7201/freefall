"""What speech-to-text writes for a command it did not catch, and the command.

    "Clause this."          -> "close this"
    "open Brave Brother"    -> "open Brave browser"
    "take a screen short"   -> "take a screenshot"
    "turn on dart mode"     -> "turn on dark mode"

`corrected` gives other ways to read a sentence; it never says that one of
them is right. So it is only asked for a sentence that means nothing as it was
heard, and a reading counts only when it is a command that is known
(server/session.py). `app` does the same for the name of an app.

Pure. The pairs are what the speech models wrote for Indian and American
voices through a laptop's microphone.
"""

from __future__ import annotations

import re

from . import sounds

# Words a command starts with.
_VERBS = (
    "open close play pause stop search scroll copy paste cut save undo redo mute unmute type write turn switch show take minimize"
    " maximize lock print set start delete refresh zoom remind google find send click press translate summarize read increase decrease"
).split()
# Sounds alike, but not by the letters.
_FIRST = {
    "clause": "close", "clothes": "close", "cloze": "close", "claws": "close", "clues": "close", "cloves": "close", "those": "close", "glows": "close",
    "grows": "close", "close the": "close the", "often": "open", "upon": "open", "oven": "open", "hope": "open", "happen": "open", "a pen": "open",
    "up and": "open", "opening": "open", "opens": "open", "opened": "open", "who pen": "open", "plate": "play", "lay": "play", "clay": "play",
    "pray": "play", "place": "play", "school": "scroll", "stroll": "scroll", "crawl": "scroll", "scrawl": "scroll", "squirrel": "scroll",
    "church": "search", "surge": "search", "such": "search", "sarge": "search", "touch": "search", "coffee": "copy", "copied": "copy",
    "pest": "paste", "paced": "paste", "based": "paste", "best": "paste", "pace": "paste", "safe": "save", "shave": "save", "serve": "save",
    "and do": "undo", "undue": "undo", "under": "undo", "moot": "mute", "meet": "mute", "right": "write", "ride": "write", "tern": "turn",
    "torn": "turn", "don": "turn", "tan": "turn", "so": "show", "shoe": "show", "tick": "take", "tech": "take", "look the": "lock the",
    "paws": "pause", "pose": "pause", "pours": "pause", "boss": "pause", "top": "stop", "tape": "type", "tie": "type", "sand": "send",
}  # fmt: skip
# Inside a sentence.
_INSIDE: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(rf"\b(?:{p})\b", re.I), to)
    for p, to in (
        (r"(?:screen|skin|green|scream)\s?(?:shots?|short|shut|shirt|shoot|sort|shop|shock)|screens hot", "screenshot"),
        (
            r"(?:dark|dart|dock|duck|dog|doc|dar|talk|bark)\s+(?:mode|mood|mod|more|moat|road|old|mould)|dogma|dog ma",
            "dark mode",
        ),
        (r"(?:light|lite|right|write|like)\s+(?:mode|mood|mod|moat)", "light mode"),
        (r"(?:night|nite|knight|ninth)\s+(?:light|lite|right|lights)", "night light"),
        (r"(?:valium|volumes|wallum|volum|wolume|value|volley)", "volume"),
        (r"volume\s+(?:app|of|op|apt|cup)", "volume up"),
        (r"(?:brightens|rightness|bright nest|bride ness|write ness)", "brightness"),
        (r"(?:new|knew|nu|you|do)\s+(?:tap|tub|tabs|tack)", "new tab"),
        (r"(?:this|the)\s+(?:tap|tub|tack)", "this tab"),
        (r"(?:this|the)\s+(?:winter|windows|widow|when do|vindow|window's|wind up|in do)", "this window"),
        (r"you\s+(?:tube|two|too|tub|to)|your\s+tube|yu\s?tube|u\s?tube|youth\s?tube|utube", "YouTube"),
        (r"blue\s+(?:tooth|two|truth|tube)", "bluetooth"),
        (r"(?:why|vi|wi|wife)\s?(?:fi|fy|phi|five)", "wifi"),
        (r"(?:sitting|settling|selling)s?", "settings"),
        (r"down\s+loads?|don loads?", "downloads"),
        (
            r"remind(?:er)?\s+(?:the\s+mean|mean|meam|the\s+me|them|the\s+man|my|be|we)(?=\s+(?:in|at|to|tomorrow|after|about)\b)",
            "remind me",
        ),
    )
)
# The names of apps.
_APPS: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(rf"^(?:{p})$", re.I), to)
    for p, to in (
        (
            r"(?:not|note|no|nod|node|nor|north|notes?)[\s-]?(?:pad|pet|bad|pen|path|part|back|bet|pat|pan|pack|that|pads|pass|bed|paid)|notebad|notepads|no\s?pad"
            r"|look ?back|low ?pad",
            "Notepad",
        ),
        (
            r"(?:brave|grave|breve|rave|brief|break|great|braves?|bread|brev|brew|bray)(?:\s+(?:brother|bowser|brouser|browse|browsers|router|rouser|brows|proser|browsing))",
            "Brave",
        ),
        (
            r"(?:crome|krome|chrom|from|grown|crow|crown|croom|prom|rome|comb)(?:\s+(?:browser|brother|browse))?|google\s+(?:from|crome|home|chrom)",
            "Chrome",
        ),
        (
            r"(?:calculate|calculated|calculates|calculating|calculator's)(?:\s+(?:her|are|a|or|it))?|calcul?ators?|cal\s?calculator|cabinet",
            "Calculator",
        ),
        (r"what'?s?\s?(?:up|app|ap|apps|sap|at|that|have)|watts?\s?(?:up|app)|whats\s?app|what is app", "WhatsApp"),
        (r"(?:axle|excell|ex ?cell|accel|exile|ex ?el|xl|excels)", "Excel"),
        (r"(?:ms |microsoft )?(?:world|ward|were'?d|words|wood)", "Word"),
        (r"(?:power\s?(?:point|pint|paint|born)s?)", "PowerPoint"),
        (r"(?:pained|pant|point|pains|paints)", "Paint"),
        (r"(?:tele\s?(?:gram|graham|grams)|telly gram)", "Telegram"),
        (r"(?:spot|sport|sporty|spotted)\s?(?:if ?i|ify|fi|fy|if eye)|spotify's", "Spotify"),
        (r"(?:file|files|five|fire|pile)\s+(?:explorer|explore|exploring|explora|explorers|export)", "File Explorer"),
        (r"(?:task|tax|desk|ask)\s+(?:manager|managers|manage)", "Task Manager"),
        (r"(?:g|jee|gee|the)\s?(?:mail|male|meal)|gmails", "Gmail"),
        (r"(?:fire|far|file)\s?(?:fox|fogs|box|folks)", "Firefox"),
        (r"(?:sitting|settling|selling)s?", "Settings"),
        (r"(?:you|your|u|yu|youth)\s?(?:tube|two|tub|to|tubes)|utube", "YouTube"),
        (r"(?:camera's|cameras|cam era|comera)", "Camera"),
        (r"(?:zoo|zoom's|soom|zooms|jhoom|jum)", "Zoom"),
    )
)
_SOUNDS = (
    ("tion", "sn"), ("sch", "sk"), ("tch", "x"), ("ch", "x"), ("sh", "x"), ("ph", "f"), ("gh", ""), ("ck", "k"), ("kn", "n"), ("wr", "r"), ("wh", "w"),
    ("th", "t"), ("qu", "kw"), ("ce", "s"), ("ci", "s"), ("cy", "s"), ("dge", "j"), ("ge", "j"), ("c", "k"), ("q", "k"), ("z", "s"), ("v", "f"), ("d", "t"),
    ("b", "p"), ("y", "i"),
)  # fmt: skip


def sound(word: str) -> str:
    """The consonants of a word, alike ones the same: "close" and "clause"."""
    s = re.sub(r"[^a-z]", "", word.lower())
    if not s:
        return ""
    first = s[0] if s[0] in "aeiou" else ""
    for letters, to in _SOUNDS:
        s = s.replace(letters, to)
    s = re.sub(r"[aeiouhw]", "", s)
    s = re.sub(r"(.)\1+", r"\1", s)
    return ("a" if first else "") + s


_BY_SOUND: dict[str, str] = {}
for _v in _VERBS:
    _BY_SOUND.setdefault(sound(_v), _v)


def _verb(s: str) -> str | None:
    """The sentence with its first word read as the verb of a command."""
    words = s.split()
    for n in (2, 1):
        head = re.sub(r"[^\w ']", "", " ".join(words[:n])).lower()
        if len(words) >= n and (verb := _FIRST.get(head)):
            return " ".join([verb, *words[n:]])
    head = re.sub(r"[^\w']", "", words[0]).lower() if words else ""
    if (
        len(head) >= 3
        and head not in _VERBS
        and (verb := _BY_SOUND.get(sound(head)))
        and abs(len(verb) - len(head)) <= 2
    ):
        return " ".join([verb, *words[1:]])
    return None


def corrected(text: str) -> list[str]:
    """Other readings of `text`, the likeliest first; [] when there is none."""
    s = " ".join(text.split()).strip(" .!?")
    if not s or len(s.split()) > 14:
        return []
    inside = s
    for pattern, to in _INSIDE:
        inside = pattern.sub(to, inside)
    out = []
    for reading in (inside, _verb(s), _verb(inside)):
        if reading and reading.lower() != s.lower() and reading not in out:
            out.append(reading)
    return out


# Commands that take any words: "right now it is raining" is no "write now it
# is raining", and "happen to know" opens nothing.
_ANY_WORDS = re.compile(
    r"^(?:open|play|search|type|write|show|find|google|send|remind|translate|read|click|press|start|take)\b", re.I
)
_SURE_WORDS = re.compile(
    r"^(?:open\s+a\s+new\s+(?:tab|window)$|(?:search|find|look)\s+(?:for|up|on|google|you\s?tube|amazon|the\s+web)\b|play\s+(?:(?:some|the|my|a)\s+)?(?:music|songs?|video)\b|play\b.*\bon\s+(?:you\s?tube|spotify)$"
    r"|(?:type|write)\b.*\bin\s+(?:notepad|word)$|(?:type|write)\s+an?\s+(?:\w+\s+){0,2}(?:poem|letter|story|email|essay|note|message|list)\b"
    r"|show\s+(?:me\s+)?(?:the\s+)?(?:desktop|weather|time|battery)|take\s+a\s+(?:screenshot|photo|picture|selfie)|read\s+(?:this|it)\b|translate\s+(?:this|it)\b"
    r"|remind\s+me\s+(?:in|at|to)\b|(?:click|press)\s+(?:enter|escape|tab|space|ok|save|cancel)\b)",
    re.I,
)


# Nobody wants these done by mistake: they are never guessed.
_GRAVE = re.compile(
    r"\b(?:restart|reboot|shut\s?down|hibernate|sleep|sign\s?out|log\s?out|signout|logout|delete|uninstall|remove|erase|empty|format|send|message|e-?mail"
    r"|close\s+(?:everything|all)|pay|buy|order)\b",
    re.I,
)


def grave(command: str) -> bool:
    return bool(_GRAVE.search(command))


def believable(reading: str, name: bool = False) -> bool:
    """Whether a reading that is a command may be taken for what was said.
    `name`: it opens something that is known by that name."""
    if grave(reading):
        return False
    return name or not _ANY_WORDS.match(reading) or bool(_SURE_WORDS.match(reading))


def app(name: str) -> str | None:
    """The app a name was meant for ("Brave Brother" -> "Brave"), or None."""
    s = " ".join(name.split()).strip(" .!?")
    for pattern, to in _APPS:
        if pattern.match(s):
            return to if to.lower() != s.lower() else None
    # "Chrome brother", "Firefox bowser"
    if m := re.match(r"^(\w+)\s+(?:brother|bowser|brouser|browse|rouser|browsers|brows)$", s, re.I):
        return f"{m[1]} browser"
    return None


# ------------------------------------------------------------ by the sound alone

# Words requests are made of, and how they are said: in Latin letters as they
# stand, and in Devanagari, the way a Hindi model writes them.
_SAID = """notepad=नोटपैड; brave browser=ब्रेव ब्राउज़र; brave=ब्रेव; chrome=क्रोम; google chrome=गूगल क्रोम; firefox=फायरफॉक्स; youtube=यूट्यूब; google=गूगल
whatsapp=व्हाट्सऐप|वॉट्सैप|वाट्सप|वाट्सअप|वहाँ साहब|वाहत साहब|भाग साहब; tab=टैब; email=ईमेल|इमेल; telegram=टेलीग्राम; gmail=जीमेल; settings=सेटिंग्स|सेटिंग्ज; calculator=कैलकुलेटर|केलकुलेटर; excel=एक्सेल; powerpoint=पावरपॉइंट
camera=कैमरा; photos=फोटोज़; spotify=स्पॉटिफाई; file explorer=फाइल एक्सप्लोरर; task manager=टास्क मैनेजर; control panel=कंट्रोल पैनल; downloads=डाउनलोड्स
downloads folder=डाउनलोड्स फोल्डर; documents=डॉक्यूमेंट्स; desktop=डेस्कटॉप; dark mode=डार्क मोड; light mode=लाइट मोड; night light=नाइट लाइट; bluetooth=ब्लूटूथ; wifi=वाईफाई
hotspot=हॉटस्पॉट; battery=बैटरी; volume=वॉल्यूम; brightness=ब्राइटनेस; screenshot=स्क्रीनशॉट; window=विंडो; browser=ब्राउज़र; scroll=स्क्रॉल; search=सर्च; minimize=मिनिमाइज़
maximize=मैक्सिमाइज़; copy=कॉपी; paste=पेस्ट; undo=अनडू; refresh=रिफ्रेश; restart=रीस्टार्ट; shutdown=शटडाउन; timer=टाइमर; alarm=अलार्म; reminder=रिमाइंडर; time=टाइम
video=वीडियो; tutorial=ट्यूटोरियल; course=कोर्स; engineer=इंजीनियर; meeting=मीटिंग; folder=फोल्डर; mode=मोड; google par=गूगल पर; youtube par=यूट्यूब पर"""
# What a request in Hindi ends on, and the small words before it.
_DONE = """kholo=खोलो; khol do=खोल दो; band karo=बंद करो; band kar do=बंद कर दो; chalu karo=चालू करो; chalu kar do=चालू कर दो; chalao=चलाओ; chala do=चला दो; bajao=बजाओ; lagao=लगाओ
dikhao=दिखाओ; likho=लिखो; batao=बताओ; bhejo=भेजो; hatao=हटाओ; badhao=बढ़ाओ; badha do=बढ़ा दो; ghatao=घटाओ; ghata do=घटा दो; kam karo=कम करो; kam kar do=कम कर दो; karo=करो; kar do=कर दो
jao=जाओ; wapas jao=वापस जाओ; ruko=रुको; sunao=सुनाओ; yaad dilana=याद दिलाना; scroll karo=स्क्रॉल करो; minimize karo=मिनिमाइज़ करो; screenshot lo=स्क्रीनशॉट लो; copy karo=कॉपी करो; save karo=सेव करो"""


def _listed(text: str) -> tuple[tuple[str, str], ...]:
    out = []
    for item in re.split(r"[;\n]+", text):
        word, _, said = item.strip().partition("=")
        out += [(form, word) for form in (word, *said.split("|"))]
    return tuple(out)


_THINGS, _ENDS = _listed(_SAID), _listed(_DONE)
_WRITES = (("likho", "likho"), ("लिखो", "likho"))
_WHOLE = frozenset(" ".join(w.split()) for _, w in _THINGS + _ENDS) | frozenset(
    w for _, words in _THINGS + _ENDS for w in words.split()
)
# How far a word may be from what it stands for: one word by itself, a short
# one, and two or three that were one.
_ALONE, _LITTLE, _SPLIT, _END_WORD = 0.31, 0.15, 0.27, 0.34
_TOO_FAR = 0.6  # all of them in one sentence
_MOST_WORDS = 10


def alike(text: str) -> list[tuple[str, float]]:
    """`text` with words that mean nothing here read as the ones that sound
    like them, the surest first, with how far the words are from these:

        "डाक मोट चालू करो"   -> "dark mode चालू करो"
        "note pad खुलो"      -> "notepad kholo"
        "settings collo"    -> "settings kholo"

    Guesses: only a reading that is a known command counts (heard.py)."""
    words = [w.strip(".,!?;:।\"'“”") for w in text.split()]
    words = [w for w in words if w]
    if not words or len(words) > _MOST_WORDS:
        return []
    known = [is_word(w) for w in words]
    found: list[tuple[float, int, int, str]] = []
    for size in (3, 2, 1):
        for start in range(len(words) - size + 1):
            end = start + size
            if all(known[start:end]) and (size == 1 or " ".join(words[start:end]).lower() in _WHOLE):
                continue
            part = " ".join(words[start:end])
            limit = _ALONE if size == 1 else _SPLIT * (0.6 if all(known[start:end]) else 1.0)
            near = sounds.nearest(part, _THINGS, limit)
            if near and (len(sounds.sounds(near[0])) > 3 or near[1] < _LITTLE):
                found.append((near[1] - 0.02 * size, start, end, near[0]))
            # What is wanted stands at the end; "likho" in the middle too.
            ends = _ENDS if end == len(words) else _WRITES if size == 1 and start else ()
            if near := sounds.nearest(part, ends, _END_WORD if size == 1 else _SPLIT):
                found.append((near[1] - 0.02 * size, start, end, near[0]))
    if not found:
        return []
    found.sort()
    taken: list[tuple[float, int, int, str]] = []
    for item in found:
        if all(item[2] <= s or item[1] >= e for _, s, e, _ in taken):
            taken.append(item)
    out: dict[str, float] = {}
    for chosen in (taken, taken[:1], *([item] for item in found[:4])):
        reading, at = [], 0
        for _, start, end, word in sorted(chosen, key=lambda item: item[1]):
            reading += [*words[at:start], word]
            at = end
        line = " ".join([*reading, *words[at:]])
        # What is left over has to mean something, or the sentence was another.
        far = sum(far for far, *_ in chosen)
        if line.lower() == " ".join(words).lower() or far > _TOO_FAR or strange(line) * 3 > len(line.split()):
            continue
        out.setdefault(line, far)
    return list(out.items())


_SMALL = frozenset(
    "the a an to for of on in my me you i it is and this that these please can could would will with at from up down off new open close turn set"
    " play show what how when where who which time it's what's all next previous back again go make take tell about some your freefall note pad tube screen shot whats".split()
)


def is_word(word: str) -> bool:
    """A word that means something as it stands: nothing to guess at."""
    from . import hinglish

    return word.lower() in _WHOLE or word.lower() in _SMALL or word.isdigit() or hinglish.known_word(word)


def strange(text: str) -> int:
    """How many of its words mean nothing here: names, and what was heard
    wrong."""
    return sum(not is_word(w.strip(".,!?।")) for w in text.split())
