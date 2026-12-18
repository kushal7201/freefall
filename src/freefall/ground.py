"""Find the control a person means by its name, without a model.

    "the save button"      -> button "Save"
    "full screen"          -> button "Full screen (f)"
    "projects"             -> row "Projects"
    "turn on night light"  -> checkbox "Night light"

Words are compared, not letters first: what a person leaves out (a shortcut
in brackets, "the", the word "button") does not count, one slip of the
microphone or the keyboard does not either, and when two controls fit equally
well there is no answer, because a wrong press is worse than a question.

Pure: the table comes from the client (elements.py).
"""

from __future__ import annotations

import difflib
import re
import unicodedata
from collections.abc import Iterable, Mapping
from dataclasses import dataclass

from .commands import element_dialog, element_name, element_role
from .instant import is_browser

# Roles, as element_role gives them for every client.
FIELDS = frozenset({"field", "textfield", "textarea", "searchfield", "combobox", "document"})
SWITCHES = frozenset({"checkbox", "switch", "radio", "radiobutton", "togglebutton"})
TEXTS = frozenset({"text", "statictext", "heading", "image", "group", "window"})

SURE = 0.8  # act on it
MARGIN = 0.06  # ahead of every other name

DROP = re.compile(
    r"\s*[(\[][^)\]]{0,24}[)\]]\s*$"  # "Pause (k)", "Save (Ctrl+S)"
    r"|[…]|\.{3}|:\s*$"
)
_SAME = {
    # one word for what people write in two ways
    "wi fi": "wifi",
    "e mail": "email",
    "e mails": "emails",
    "full screen": "fullscreen",
    "log in": "signin",
    "login": "signin",
    "sign in": "signin",
    "log out": "signout",
    "logout": "signout",
    "sign out": "signout",
    "sign up": "signup",
    "okay": "ok",
    "colour": "color",
    "colours": "colors",
    "blue tooth": "bluetooth",
    "note pad": "notepad",
    "drop down": "dropdown",
    "pop up": "popup",
    "web site": "website",
    "recycle bin": "recyclebin",
    "trash": "recyclebin",
    "preferences": "settings",
    "options": "settings",
}
_SAME_RE = re.compile(r"\b(?:" + "|".join(sorted(map(re.escape, _SAME), key=len, reverse=True)) + r")\b")
_FILLER = frozenset("the a an my your this that its on of to for in into at me please and with".split())
# "budget" names budget.xlsx: nobody says what kind of file it is.
_FILE = re.compile(
    r"\.(?:docx?|xlsx?|pptx?|pdf|txt|rtf|csv|md|png|jpe?g|gif|bmp|webp|zip|rar|7z|mp3|wav|mp4|mkv|mov|exe|msi|lnk|html?)$",
    re.I,
)
# What a person calls a control, after its name, or before it.
_KIND_FIRST = re.compile(
    r"^(?:the\s+|my\s+|this\s+)?(?:chat|conversation|folder|file|document|page|tab|link|button|video|song|channel|contact)"
    r"\s+(?:with|called|named|of|for|from|about|titled)\s+(?=\S)",
    re.I,
)
_KIND = re.compile(
    r"\s+(?:button|link|tab|checkbox|check\s?box|switch|toggle|field|box|text\s?box|menu(?:\s+item)?|item|option|icon|key"
    r"|page|section|entry|row|list|slider|dropdown|folder|file|chat|conversation|channel|video|picture|image)$",
    re.I,
)


def plain(text: str) -> str:
    """The name as it is compared: lower case, no shortcut in brackets, no
    punctuation, one spelling."""
    s = unicodedata.normalize("NFKC", str(text)).lower().replace("&", " and ").replace("’", "'")
    while (cut := DROP.sub("", s)) != s:
        s = cut
    s = re.sub(r"(?<=\w)'(?=\w)", "", s)
    s = " ".join(re.sub(r"[^\w%+#.@]+|(?<!\w)\.|\.(?!\w)", " ", s.replace("_", " ")).split())
    return _SAME_RE.sub(lambda m: _SAME[m[0]], s)


def _stem(word: str) -> str:
    for end in ("ings", "ing", "ed", "es", "s"):
        if word.endswith(end) and len(word) - len(end) >= 3:
            return word[: -len(end)].rstrip("e")
    return word.rstrip("e") if len(word) > 3 else word


def key_words(text: str) -> list[str]:
    """The words that tell one name from another, in order, without endings."""
    return [_stem(w) for w in plain(text).split() if w not in _FILLER]


def close(said: str, name: str) -> float:
    """How well `name` (a control's) fits what was `said`, 0 to 1."""
    if _FILE.search(name) and not _FILE.search(said):
        return min(0.98, close(said, re.sub(r"[-_.]+", " ", _FILE.sub("", name))))
    a, b = plain(said), plain(name)
    if not a or not b:
        return 0.0
    if a == b:
        return 1.0
    aw, bw = key_words(a), key_words(b)
    if not aw or not bw:
        return 0.0
    if aw == bw:
        return 0.97
    if sorted(aw) == sorted(bw):
        return 0.94
    aset, bset = set(aw), set(bw)
    shared = len(aset & bset)
    if aset <= bset:
        # "dark" in "Dark mode": the more is left over, the less sure.
        left = len(bset) - shared
        first = 0.04 if bw[: len(aw)] == aw else 0.0
        return max(0.6, 0.9 - 0.04 * left) + first
    if bset <= aset:
        # "the anna chat" for "Anna": what was said says a little more.
        return max(0.5, 0.86 - 0.07 * (len(aset) - shared))
    ratio = difflib.SequenceMatcher(None, " ".join(aw), " ".join(bw)).ratio()
    if ratio >= 0.84 and min(len(a), len(b)) >= 4:
        return 0.6 + 0.3 * ratio  # one letter off: "personalisation", "setings"
    return 0.55 * (2 * shared / (len(aset) + len(bset)))


@dataclass(frozen=True)
class Found:
    n: int
    el: Mapping
    score: float

    @property
    def name(self) -> str:
        return element_name(self.el)


def _rows(table) -> Iterable[tuple[int, Mapping]]:
    return table.elements.items() if table is not None else ()


def ranked(said: Iterable[str], table, *, want: str = "press") -> list[Found]:
    """Every control that fits one of the names, best first.

    want: `press` (anything one can act on), `field` (something to type in)
    or `switch` (something that is on or off).
    """
    names = [s for s in said if s and s.strip()]
    out = []
    for n, el in _rows(table):
        role = element_role(el)
        if role in TEXTS or el.get("enabled") is False:
            continue
        if want == "field" and role not in FIELDS:
            continue
        own = element_name(el)
        if not own:
            continue
        best = max((close(name, own) for name in names), default=0.0)
        if best <= 0:
            continue
        if want == "switch":
            best += 0.05 if role in SWITCHES else -0.12
        elif want == "press" and role in FIELDS and role != "combobox":
            best -= 0.04  # a field is pressed only when nothing else has the name
        if el.get("layer"):
            best += 0.05  # an open menu or dialog is on top
        out.append(Found(n, el, round(best, 3)))
    out.sort(key=lambda f: -f.score)
    return out


def find(said: str | Iterable[str], table, *, want: str = "press") -> Found | None:
    """The one control meant, or None when nothing fits or two fit alike."""
    names = [said] if isinstance(said, str) else list(said)
    # "the save button", "the chat with Anna": with the kind, and without it.
    names += [_KIND.sub("", s) for s in names if _KIND.search(s)]
    names += [_KIND_FIRST.sub("", s) for s in names if _KIND_FIRST.search(s)]
    best = ranked(names, table, want=want)
    if not best or best[0].score < SURE:
        return None
    top = best[0]
    for other in best[1:]:
        if other.score <= top.score - MARGIN:
            break
        if plain(other.name) == plain(top.name):
            continue  # the same name twice: the first one is on top
        return None
    return top


def field(table, names: Iterable[str] = (), *, search: bool = False, only: bool = True) -> Found | None:
    """Where to type: the field by one of the names, else (with `search`) the
    search field of the app, else (with `only`) the only field there is."""
    if found := find(names, table, want="field"):
        return found
    fields = [
        Found(n, el, 1.0) for n, el in _rows(table) if element_role(el) in FIELDS and el.get("enabled") is not False
    ]
    if search:
        own = [f for f in fields if re.search(r"\b(search|find|look for|filter|want to play)\b", f.name, re.I)]
        # A browser's own bar searches the web, not the page.
        page = [f for f in own if not re.search(r"address|url", f.name, re.I)]
        return (page or own or [None])[0]
    if not only:
        return None
    boxes = [f for f in fields if element_role(f.el) not in ("combobox", "document")]
    # A browser calls the page itself a document: nothing can be typed there.
    page = is_browser(getattr(table, "app", None))
    documents = [f for f in fields if element_role(f.el) == "document" and not page]
    if len(documents) == 1 and all(element_dialog(f.el) for f in boxes):
        return documents[0]  # the other ones belong to a dialog that is open
    return boxes[0] if len(boxes) == 1 and not documents else None


def is_on(el: Mapping) -> bool | None:
    """Whether a switch is on, or None when the app does not say."""
    value = str(el.get("value") or "").strip().lower()
    if value in ("1", "on", "true", "checked", "selected", "yes"):
        return True
    if value in ("0", "off", "false", "unchecked", "no"):
        return False
    return None
