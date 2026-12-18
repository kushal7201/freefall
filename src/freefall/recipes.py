"""Jobs people ask for that take a few steps and always the same ones.

    "turn on dark mode"                   -> open the page of Settings, pick Dark
    "write a poem about rain in Notepad"  -> open it, let the model write, type
    "save this as meeting notes"          -> the Save as dialog, the name, Save
    "play lofi beats"                     -> YouTube, the first result
    "uninstall Spotify"                   -> its page, its entry, Uninstall (asks)

A step names what it works on the way a person would ("press Dark"); the
runner (server/steps.py) finds it on the screen with `ground`. So a job needs
no model to plan it, works in a small model's reach, and takes seconds.

Pure: `match` only reads the request. Anything unsure is None.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from functools import lru_cache
from importlib import resources
from urllib.parse import quote

from . import ground, sites
from .commands import MAX_TIMER_S, element_dialog
from .instant import is_browser
from .spoken import wording


@dataclass(frozen=True)
class Step:
    """One thing to do.

    open    `what`: an app, a folder, a page of Settings or an address
    press   a control by one of `names`
    switch  turn the control by one of `names` on or off (`on`)
    fill    type `text` into the field by one of `names` ("search": the
            search field), in place of what is there
    type    type `text` where one writes in the app
    key     press `what` ("ctrl+s")
    scroll  `what`: up or down
    pick    press the first result that has words of `what`
    system  a `system` line
    write   let the model write `what`, then type it
    mail    let the model write an email that says `what` to `text`, and open
            it as a draft
    close   close the dialog the job worked in, unless it says something
    look    nothing is left to do but to show: `what` is said
    """

    do: str
    what: str = ""
    names: tuple[str, ...] = ()
    text: str = ""
    on: bool = True
    optional: bool = False  # go on when it is not there
    sure: bool = False  # key: Enter here searches or names something, it sends nothing
    then: str = ""  # the last step: what was done, in place of every step of it


def writes(steps: tuple[Step, ...]) -> bool:
    """A model is needed for the words of it."""
    return any(step.do in ("write", "mail") for step in steps)


def shows(steps: tuple[Step, ...]) -> bool:
    """It only brings the user to the right place."""
    return len(steps) == 2 and steps[0].do == "open" and steps[1].do == "look"


# ---------------------------------------------------------- pages of Settings


@dataclass(frozen=True)
class Page:
    name: str
    also: tuple[str, ...]
    has: tuple[str, ...]

    @property
    def open(self) -> str:
        return f"{self.name} settings" if "settings" not in self.name.lower() else self.name


@lru_cache(maxsize=1)
def pages() -> tuple[Page, ...]:
    """The pages of Windows Settings the client opens by name."""
    try:
        rows = json.loads(resources.files(__package__).joinpath("settings_pages.json").read_text(encoding="utf-8"))
    except (OSError, ValueError, ModuleNotFoundError):
        return ()
    return tuple(Page(r["name"], tuple(r.get("also") or ()), tuple(r.get("has") or ())) for r in rows)


def page_with(switch: str) -> tuple[Page, str] | None:
    """The page with a switch of this name, and the name it has there."""
    best: tuple[float, Page, str] | None = None
    for page in pages():
        for has in page.has:
            score = ground.close(switch, has)
            if score >= 0.9 and (best is None or score > best[0]):
                best = (score, page, has)
    return (best[1], best[2]) if best else None


_PAGE_VERB = re.compile(
    r"^(?:(?:how (?:do|can) i|where (?:do|can) i|i want to|help me)\s+)?"
    r"(?:change|set|adjust|choose|pick|customi[sz]e|configure|edit|manage|add|connect|pair|check|make|increase|decrease"
    r"|reduce|set up|update|find|see|show me|show)\b",
    re.I,
)


# "How do I change the font here?" is about the app, not about Windows.
_IN_THE_APP = re.compile(
    r"\b(?:here|(?:in|on|of|for)\s+(?:this|the)\s+(?:app|program|document|doc|file|page|site|website|sheet|text|slide|chat|email))\b"
    r"|\bin\s+(?:word|excel|powerpoint|notepad|chrome|outlook|gmail|whatsapp|youtube)\b",
    re.I,
)


def page_for(request: str) -> Page | None:
    """The page where `request` is done: every word of one of its phrases is
    in the request, the longest phrase first."""
    said = set(ground.key_words(request))
    best: tuple[int, Page] | None = None
    for page in pages():
        for phrase in (page.name, *page.also):
            need = set(ground.key_words(phrase))
            if need and need <= said and (best is None or len(need) > best[0]):
                best = (len(need), page)
    return best[1] if best else None


# ------------------------------------------------------------------ the jobs

_ON = r"(?:turn|switch) on|enable|activate|start using|use"
_OFF = r"(?:turn|switch) off|disable|deactivate|stop using"
_SWITCH = re.compile(
    rf"^(?:(?P<on>{_ON})|(?P<off>{_OFF}))\s+(?:the\s+|my\s+)?(?P<what>[\w][\w '&+/-]{{1,50}})$"
    r"|^(?:turn|switch)\s+(?:the\s+|my\s+)?(?P<what2>[\w][\w '&+/-]{1,50}?)\s+(?P<way>on|off)$",
    re.I,
)
_DARK = re.compile(
    r"^(?:(?:turn|switch|change|go|set)\s+(?:(?:my|the|this)\s+)?(?:windows|computer|pc|laptop|screen|theme|everything|it)?\s*"
    r"(?:on|to|into|over\s+to)?\s*|enable\s+|activate\s+|use\s+)?(?:the\s+)?(?P<way>dark|light)\s+(?:mode|theme)(?:\s+on)?$",
    re.I,
)
_NOT_DARK = re.compile(
    r"^(?:turn\s+off|switch\s+off|disable|exit|leave)\s+(?:the\s+)?(?P<way>dark|light)\s+(?:mode|theme)$"
    r"|^(?:turn|switch)\s+(?:the\s+)?(?P<way2>dark|light)\s+(?:mode|theme)\s+off$",
    re.I,
)


def _dark(s: str) -> tuple[Step, ...] | None:
    if m := _NOT_DARK.match(s):
        dark = (m["way"] or m["way2"]).lower() == "light"
    elif m := _DARK.match(s):
        dark = m["way"].lower() == "dark"
    else:
        return None
    return (
        Step("open", "Colors settings"),
        Step("press", names=("Choose your color", "Choose your mode", "Choose your default app mode")),
        Step("press", names=("Dark" if dark else "Light",)),
    )


def _switch(s: str) -> tuple[Step, ...] | None:
    m = _SWITCH.match(s)
    if not m:
        return None
    what = (m["what"] or m["what2"]).strip()
    on = bool(m["on"]) if m["what"] else m["way"].lower() == "on"
    found = page_with(what)
    if found is None:
        return None
    page, name = found
    return (Step("open", page.open), Step("switch", names=(name,), on=on))


_UPDATES = re.compile(
    r"^(?:check(?:\s+for)?|look\s+for|get|install|download|update)\s+(?:(?:the|any|new|latest|available)\s+)*"
    r"(?:windows|system|computer|pc|laptop|software)?\s*updates?$|^update\s+(?:(?:my|the)\s+)?(?:windows|computer|pc|laptop)$"
    r"|^is\s+(?:windows|my\s+(?:pc|computer|laptop))\s+up\s+to\s+date$",
    re.I,
)
_UNINSTALL = re.compile(
    r"^(?:uninstall|remove)\s+(?:the\s+)?(?:app\s+|program\s+)?(?P<what>[\w][\w .&+'-]{1,60})$", re.I
)


def _settings(s: str) -> tuple[Step, ...] | None:
    if found := _dark(s) or _switch(s):
        return found
    if _UPDATES.match(s):
        return (Step("open", "Windows Update settings"), Step("press", names=("Check for updates",), optional=True))
    if (m := _UNINSTALL.match(s)) and s.lower().startswith("uninstall"):
        app = re.sub(r"\s+(?:app|application|program)$", "", m["what"].strip(), flags=re.I)
        return (
            Step("open", "Apps & features settings"),
            Step("fill", names=("Search this list", "Search apps"), text=app),
            Step("press", names=(app,)),
            Step("press", names=("Uninstall",), then=f"Windows is uninstalling {app}"),
        )
    if not _PAGE_VERB.match(s) or len(s) > 90 or _IN_THE_APP.search(s):
        return None
    if page := page_for(_PAGE_VERB.sub("", s, count=1)):
        return (Step("open", page.open), Step("look", "Here is where you change that."))
    return None


# Where one writes, by the names people say.
_EDITORS = (
    r"notepad|note\s?pad|wordpad|word\s?pad|(?:microsoft\s+)?word|(?:microsoft\s+)?excel|sticky\s+notes?|one\s?note|notion"
    r"|google\s+docs?|a\s+(?:new\s+)?(?:word\s+)?document|a\s+(?:new\s+)?(?:text\s+file|note)|paint|powerpoint"
)
_PLACE = rf"(?:a\s+new\s+|the\s+|my\s+)?(?P<app>{_EDITORS})"
_THING = (
    r"(?:(?:\w+[-\s]+){0,4}?)(?:poem|haiku|story|joke|essay|paragraph|letter|article|list|note|plan|recipe|speech|song|email"
    r"|message|summary|review|post|blog|script|report|description|outline|agenda|schedule|ideas?|names?|tips?|facts?"
    r"|questions?|sentences?|lines?|quotes?|toast|invitation|reminder|reasons?|steps|caption|bio|story|text)\b"
)
_WRITE_IN = re.compile(
    rf"^(?:write|draft|compose|create|make|put|add|generate)\s+(?P<what>.+?)\s+(?:in|into|on|to|inside|using)\s+{_PLACE}$",
    re.I,
)
_OPEN_WRITE = re.compile(
    r"^(?:open|start|launch)\s+(?:the\s+)?(?P<app>[\w][\w .+-]{1,40}?)(?:\s+app)?(?:\s+and\s+then|\s+and|\s+then|,)\s+"
    r"(?:write|draft|compose|create|make|generate)\s+(?P<what>.+)$",
    re.I,
)
_WRITE_HERE = re.compile(
    r"^(?:write|draft|compose|create|make|put|add|generate)\s+(?P<what>.+?)\s+(?:here|in\s+(?:here|this(?:\s+\w+)?))$",
    re.I,
)


def composes(what: str) -> bool:
    """`what` is something to come up with, not the very words to type."""
    return bool(re.match(rf"(?:me\s+)?(?:an?|some|the|two|three|four|five|ten|\d+|my)?\s*{_THING}", what, re.I))


_APP_FOR = {"a new document": "Word", "a document": "Word", "word document": "Word"}


def _app_name(said: str) -> str:
    s = " ".join(said.lower().split())
    if re.search(r"document$", s):
        return "Word"
    if re.search(r"(?:text file|note)$", s) and "notes" not in s and "one" not in s:
        return "Notepad"
    return {"note pad": "Notepad", "word pad": "WordPad", "one note": "OneNote"}.get(s, said.strip())


def _write(s: str) -> tuple[Step, ...] | None:
    if m := _WRITE_IN.match(s) or _OPEN_WRITE.match(s):
        if composes(m["what"]):
            return (Step("open", _app_name(m["app"])), Step("write", m["what"].strip()))
        return None  # the words themselves: an instant command types them
    if (m := _WRITE_HERE.match(s)) and composes(m["what"]):
        return (Step("write", m["what"].strip()),)
    return None


_SAVE_AS = re.compile(
    r"^save\s+(?:(?:this|it|the|my)\s*(?:file|document|doc|note|notes|page|text)?\s+)?as\s+(?:an?\s+)?[\"']?(?P<name>[^\"'\\/:*?<>|]{1,100}?)[\"']?"
    r"(?:\s+(?:in|to|on)\s+(?:the\s+|my\s+)?(?P<where>desktop|documents|downloads|pictures)(?:\s+folder)?)?$",
    re.I,
)
_OFFICE = re.compile(r"\b(?:word|excel|powerpoint|publisher|visio)\b", re.I)


def _save_as(s: str, app: str | None) -> tuple[Step, ...] | None:
    m = _SAVE_AS.match(s)
    if not m:
        return None
    name = m["name"].strip()
    where = (m["where"] or "").capitalize()
    then = f"Saved as “{name}”" + (f" in {where}" if where else "")
    return (
        Step("key", "f12" if app and _OFFICE.search(app) else "ctrl+shift+s"),
        Step("fill", names=("File name",), text=f"%USERPROFILE%\\{where}\\{name}" if where else name),
        Step("press", names=("Save",), then=then),
    )


_FOLDER = re.compile(
    r"^(?:make|create|add|new)\s+(?:me\s+)?(?:an?\s+)?(?:new\s+)?folder\s+(?:called|named|with\s+the\s+name|titled)\s+"
    r"[\"']?(?P<name>[^\"'\\/:*?<>|]{1,80}?)[\"']?(?:\s+(?:in|on|inside|under)\s+(?:the\s+|my\s+)?(?P<where>[\w][\w -]{1,40}?)(?:\s+folder)?)?$",
    re.I,
)
_RENAME = re.compile(
    r"^rename\s+(?:this|it|that|the\s+selected|the)\s*(?:file|folder|item)?\s+(?:to|as)\s+[\"']?(?P<name>[^\"'\\/:*?<>|]{1,100}?)[\"']?$",
    re.I,
)
_REPLACE = re.compile(
    r"^(?:find\s+and\s+)?replace\s+(?:every|all|each|the\s+words?|the)?\s*[\"']?(?P<old>.{1,80}?)[\"']?\s+(?:with|by)\s+[\"']?(?P<new>.{1,80}?)[\"']?"
    r"(?:\s+(?:in|here|everywhere|throughout)\b.*)?$",
    re.I,
)


def _enter(then: str) -> Step:
    """Enter that ends the naming of something."""
    return Step("key", "return", sure=True, then=then)


def _files(s: str, app: str | None) -> tuple[Step, ...] | None:
    explorer = bool(app and re.search(r"\b(?:file\s+)?explorer\b", app, re.I))
    if m := _FOLDER.match(s):
        where = m["where"]
        if not where and not explorer:
            where = "Desktop"
        head = (Step("open", where[0].upper() + where[1:]),) if where and where.lower() not in ("here", "this") else ()
        name = m["name"].strip()
        then = f"Made the folder “{name}”" + (f" in {where[0].upper()}{where[1:]}" if head else "")
        return (*head, Step("key", "ctrl+shift+n"), Step("type", text=name), _enter(then))
    if (m := _RENAME.match(s)) and explorer:
        name = m["name"].strip()
        return (Step("key", "f2"), Step("type", text=name), _enter(f"Renamed it to “{name}”"))
    if (m := _REPLACE.match(s)) and app and re.search(r"\b(?:word|notepad|wordpad|excel|writer)\b", app, re.I):
        return (
            Step("key", "ctrl+h"),
            Step("fill", names=("Find what", "Find"), text=m["old"].strip()),
            Step("fill", names=("Replace with", "Replace"), text=m["new"].strip()),
            Step("press", names=("Replace All", "Replace all")),
            Step("close", then=f"Replaced every “{m['old'].strip()}” with “{m['new'].strip()}”"),
        )
    return None


_MAIL = re.compile(
    r"^(?:(?:write|draft|compose|send|create)\s+(?:me\s+)?(?:an?\s+)?(?:quick\s+|short\s+|polite\s+|formal\s+)?(?:e-?mail|mail)|e-?mail|mail)\s+"
    r"(?:to\s+)?(?P<to>[\w.+-]+@[\w-]+(?:\.[\w-]+)+|(?:my\s+)?[\w][\w .'-]{0,40}?)?\s*,?\s*"
    r"(?:(?P<how>about|saying(?:\s+that)?|that\s+says|telling\s+(?:them|him|her)(?:\s+that)?|to\s+say(?:\s+that)?|asking(?:\s+(?:them|him|her))?"
    r"|regarding|to\s+ask|for|that|explaining|inviting\s+(?:them|him|her))\s+)(?P<what>.+)$",
    re.I,
)


def _mail(s: str) -> tuple[Step, ...] | None:
    m = _MAIL.match(s)
    if not m or not m["what"]:
        return None
    to = (m["to"] or "").strip()
    how = " ".join(m["how"].lower().split())
    what = m["what"].strip()
    ask = f"{how} {what}" if how in ("about", "regarding", "asking", "for", "explaining") else f"saying that {what}"
    if to and "@" not in to:
        ask = f"to {to} {ask}"
    return (Step("mail", ask, text=to if "@" in to else ""),)


def mail_link(to: str, subject: str, body: str) -> str:
    """A draft in the mail app; it is never sent."""
    return f"mailto:{to}?subject={quote(subject)}&body={quote(body)}"


_PLAY = re.compile(
    r"^(?:play|put\s+on|listen\s+to|watch)\s+(?:me\s+)?(?:some\s+|the\s+(?:song|video|track)\s+|a\s+)?(?P<what>.+?)"
    r"(?:\s+(?:on|from|in|with)\s+(?P<where>you\s?tube(?:\s+music)?|spotify))?$",
    re.I,
)
# "play the music", "play it": the key on the keyboard.
_PLAYER = re.compile(
    r"^(?:it|this|that|music|the\s+music|my\s+music|(?:the|this)\s+(?:song|video|track|movie)|something|a\s+(?:song|video)|next|previous"
    r"|the\s+next.*|the\s+previous.*|video|song|songs|videos|again|one)$",
    re.I,
)


def _play(s: str, app: str | None) -> tuple[Step, ...] | None:
    m = _PLAY.match(s)
    if not m or _PLAYER.match(m["what"].strip()) or len(m["what"]) > 100:
        return None
    what = m["what"].strip()
    where = (m["where"] or "").lower().replace(" ", "")
    if not where and s.lower().startswith("watch"):
        where = "youtube"
    if where == "spotify" or (not where and app and "spotify" in app.lower()):
        return (
            Step("open", "Spotify"),
            Step("fill", names=("search", "What do you want to play?"), text=what),
            Step("key", "return", sure=True),
            Step("pick", what),
        )
    site = sites.site("YouTube Music" if where == "youtubemusic" else "YouTube")
    address = sites.fill(site.search, q=what) if site else None
    return (Step("open", address), Step("pick", what)) if address else None


_MESSENGERS = re.compile(r"\b(?:whats\s?app|telegram|signal|messenger|teams|slack|discord|instagram)\b", re.I)
_MESSAGE = re.compile(
    r"^(?:(?:tell|message|text|whats\s?app|ping|dm)|(?:send|write)\s+(?:a\s+)?(?:message|text|whats\s?app)\s+to)\s+(?:to\s+)?(?P<rest>.+?)"
    r"(?:\s+(?:on|in|via|over|using|through)\s+(?P<app>whats\s?app|telegram|signal|messenger|teams|slack|discord|instagram))?$",
    re.I,
)
_WHO_WHAT = re.compile(
    r"^(?P<who>(?:my\s+)?[\w'-]+(?:\s+(?!I\b)(?-i:[A-Z])[\w'-]*)?|.{1,40}?)\s*(?:\s+that|\s+saying(?:\s+that)?|\s+to\s+say(?:\s+that)?|:)?\s+"
    r"(?P<what>(?:i\b|i'|we\b|we'|the\b|my\b|our\b|he\b|she\b|they\b|it\b|it'|there\b|please\b|can\b|could\b|don't\b|do\b|happy\b|hi\b|hello\b"
    r"|hey\b|thank|sorry\b|good\b|yes\b|no\b|ok\b|see\b|call\b|meet\b|are\b|is\b|what\b|when\b|where\b|how\b|let\b|let's\b|you\b|your\b|\").*)$",
    re.I,
)


_REPLY = re.compile(
    r"^(?:reply|answer|respond|write\s+back)\s+(?:(?:to\s+)?(?:him|her|them|this|it)\s+)?(?:that|saying(?:\s+that)?|with)\s+(?P<what>.+)$",
    re.I,
)


def _reply(s: str, app: str | None) -> tuple[Step, ...] | None:
    """An answer in the conversation that is open. A mail is only written: its
    Reply button opens a draft."""
    m = _REPLY.match(s)
    if not m:
        return None
    what = m["what"].strip(" \"'")
    what = what[0].upper() + what[1:]
    if app and _MESSENGERS.search(app):
        return (
            Step("fill", names=_MESSAGE_FIELD, text=what),
            Step("key", "return", then=f"Sent “{what}”"),
        )
    if app and (is_browser(app) or re.search(r"\b(?:mail|outlook|thunderbird)\b", app, re.I)):
        then = "The reply is written. Read it, then send it yourself"
        return (Step("press", names=("Reply",)), Step("type", text=what, then=then))
    return None


_MESSAGE_FIELD = ("Type a message", "Message", "Write a message", "Type a reply", "Reply")


def _message(s: str, app: str | None, table) -> tuple[Step, ...] | None:
    m = _MESSAGE.match(s)
    here = bool(app and _MESSENGERS.search(app))
    if not m or not (m["app"] or here):
        return None
    rest = m["rest"].strip()
    who = what = ""
    # The name of a chat that shows beats any guess where the name ends.
    words = rest.split()
    for n in range(min(4, len(words) - 1), 0, -1):
        if ground.find(" ".join(words[:n]), table) is not None:
            while n > 1 and words[n - 1].lower() in ("that", "saying", "to", "and"):
                n -= 1
            who, what = " ".join(words[:n]), " ".join(words[n:])
            break
    if not who:
        if not (split := _WHO_WHAT.match(rest)):
            return None
        who, what = split["who"].strip(), split["what"].strip()
    what = re.sub(r"^(?:that|saying(?:\s+that)?|to\s+say(?:\s+that)?)\s+", "", what, flags=re.I).strip(" \"'")
    if not what:
        return None
    what = what[0].upper() + what[1:]
    steps = []
    if m["app"] and not (here and m["app"].lower().replace(" ", "") in app.lower().replace(" ", "")):
        steps.append(Step("open", m["app"]))
    return (
        *steps,
        Step("chat", who),
        Step("fill", names=_MESSAGE_FIELD, text=what),
        Step("key", "return", then=f"Sent to {who}: “{what}”"),
    )


_FIND_HERE = re.compile(
    r"^(?:search(?:\s+for)?|look\s+for|find)\s+(?P<what>.+?)\s+(?:here|on\s+(?:this|the)\s+(?:page|site|website|app)|in\s+(?:this|the)\s+(?:app|site|list|folder|window))$"
    r"|^search\s+(?:here|(?:this|the|my)\s+(?:page|site|website|app|list|folder|window|chat|chats|mail|e-?mails?|inbox|files?))\s+for\s+(?P<what2>.+)$",
    re.I,
)
_FILL = re.compile(
    r"^(?:(?:type|write|put|enter)\s+[\"']?(?P<text>.+?)[\"']?\s+(?:in|into)\s+(?:the\s+)?(?P<field>[\w][\w '-]{1,40}?)(?:\s+(?:field|box|bar|input))"
    r"|fill\s+(?:in\s+)?(?:the\s+|my\s+)?(?P<field2>[\w][\w '-]{1,40}?)(?:\s+(?:field|box))?\s+(?:with|as)\s+[\"']?(?P<text2>.+?)[\"']?)$",
    re.I,
)


_COOKIES = re.compile(
    r"^(?:(?P<no>reject|decline|refuse|deny|dismiss|no|block)|(?P<yes>accept|allow|agree\s+to))\s+(?:all\s+)?(?:the\s+|these\s+)?cookies$",
    re.I,
)
_SEARCH_APP = re.compile(r"^(?:search(?:\s+for)?|look\s+(?:for|up))\s+(?P<what>.+)$", re.I)


def _in_app(s: str, app: str | None, table) -> tuple[Step, ...] | None:
    if m := _FIND_HERE.match(s):
        what = (m["what"] or m["what2"]).strip(" \"'")
        return (Step("fill", names=("search",), text=what), Step("key", "return", sure=True))
    if m := _COOKIES.match(s):
        no = (
            "Reject all",
            "Decline all",
            "Reject",
            "Decline",
            "Only necessary cookies",
            "Necessary cookies only",
            "Refuse all",
        )
        return (Step("press", names=no if m["no"] else ("Accept all", "Accept", "Allow all", "Agree")),)
    # In an app with a search field of its own, a search is meant for it. In a
    # browser it is the web's (phrases.py).
    if (m := _SEARCH_APP.match(s)) and app and not is_browser(app) and getattr(table, "app", None) == app:
        if re.search(r"\b(?:on|in)\s+(?:the\s+)?(?:web|internet|google|youtube|\w+\.com)$|\bonline$", s, re.I):
            return None
        if (found := ground.field(table, search=True)) and re.search(r"search|find|play", found.name, re.I):
            return (Step("fill", names=("search",), text=m["what"].strip(" \"'")), Step("key", "return", sure=True))
    if m := _FILL.match(s):
        name, text = (m["field"], m["text"]) if m["field"] else (m["field2"], m["text2"])
        if re.fullmatch(r"(?:it|(?:this|that|the|these)\b.*|form|everything|all)", name.strip(), re.I):
            return None  # a whole form: more than one field
        return (Step("fill", names=(name.strip(),), text=text),)
    return None


_CLOCK = re.compile(
    r"^(?:(?:set|create|make)\s+(?:an?\s+)?(?:alarm|reminder|timer)|wake\s+me(?:\s+up)?|alarm)\s+(?:for|at)\s+(?P<at>.+?)(?:\s+(?:to|for|called|named)\s+(?P<label>.+))?$"
    r"|^remind\s+me\s+at\s+(?P<at2>.+?)\s+(?:to|about|that)\s+(?P<label2>.+)$"
    r"|^remind\s+me\s+(?:to|about)\s+(?P<label3>.+?)\s+at\s+(?P<at3>[\d:.]+\s*(?:am|pm|a\.m\.|p\.m\.)?|noon|midnight)$",
    re.I,
)
_TIME = re.compile(
    r"^(?:(\d{1,2})(?:[:.](\d{2}))?\s*(am|pm|a\.m\.|p\.m\.|o'?clock)?|(noon|midnight))(?:\s+(today|tonight|tomorrow(?:\s+morning)?))?$",
    re.I,
)


def _alarm(s: str, now: tuple[int, int, int] | None) -> tuple[Step, ...] | None:
    """An alarm at a time of day, as a timer until then. `now`: hour, minute
    and second on the user's clock."""
    m = _CLOCK.match(s)
    if not m or now is None:
        return None
    at = (m["at"] or m["at2"] or m["at3"]).strip()
    label = (m["label"] or m["label2"] or m["label3"] or "").strip()
    t = _TIME.match(at)
    if not t:
        return None
    if t[4]:
        hour, minute = (12, 0) if t[4].lower() == "noon" else (0, 0)
        half = "fixed"
    else:
        hour, minute = int(t[1]), int(t[2] or 0)
        half = (t[3] or "").lower().replace(".", "")
        if hour > 23 or minute > 59 or (half in ("am", "pm") and not 1 <= hour <= 12):
            return None
        if half == "pm" and hour < 12:
            hour += 12
        elif half == "am" and hour == 12:
            hour = 0
    here = now[0] * 3600 + now[1] * 60 + now[2]
    tomorrow = bool(t[5] and "tomorrow" in t[5].lower())
    left = hour * 3600 + minute * 60 - here
    morning = s.lower().startswith("wake")  # nobody asks to be woken at half past six in the evening
    if half in ("", "oclock", "o'clock") and not (tomorrow or morning) and left <= 0 < left + 12 * 3600 and hour < 12:
        left += 12 * 3600  # "at 5", said in the afternoon
        hour += 12
    if tomorrow or left <= 0:
        left += 24 * 3600
    if not 1 <= left <= MAX_TIMER_S:
        return None
    clock = f"{hour % 24:02d}:{minute:02d}"
    name = re.sub(r"[\"\\\r\n]", "", label)[:60] or f"Alarm {clock}"
    return (
        Step("system", f'timer {left} "{name}"'),
        Step("look", f"I will tell you at {clock}, as long as this computer is awake and Freefall is open."),
    )


def match(
    text: str,
    *,
    app: str | None = None,
    table=None,
    now: tuple[int, int, int] | None = None,
    can: frozenset[str] | set[str] = frozenset(),
    first: bool = False,
) -> tuple[Step, ...] | None:
    """The steps of the job `text` asks for, or None.

    `app`: the app worked in; `table`: its controls; `can`: what the client
    runs (`open`, `system`). `first`: only the jobs that go further than the
    instant command with the same words (phrases.py): "play X" plays it, and
    a search is for the app one is in. The others are asked for after those.
    """
    if not isinstance(text, str) or "\n" in text.strip() or len(text) > 400 or "open" not in can:
        return None
    s = wording(text).strip(" .!?")
    if not s:
        return None
    if first:
        return _in_app(s, app, table) or _play(s, app)
    if "system" in can and (found := _alarm(s, now)):
        return found
    return (
        _settings(s)
        or _write(s)
        or _save_as(s, app)
        or _files(s, app)
        or _mail(s)
        or _reply(s, app)
        or _message(s, app, table)
    )


# ------------------------------------------------ the control a request names

_PRESSES = re.compile(r"^(?:click|tap|press|select|choose|hit|pick)(?:\s+on)?\s+(?:the\s+)?(?P<what>.+)$", re.I)
_GOES = re.compile(
    r"^(?:open|go(?:\s+back)?\s+to|show(?:\s+me)?|take\s+me\s+to|switch\s+to|bring\s+up|view|see|check|start|create|add|make"
    r"|use|insert|apply|display|expand|get|play|read|set|change|enter|join|give\s+me)\s+(?:the\s+|my\s+|an?\s+)?(?P<what>.+)$",
    re.I,
)
# What to write, to look for or to say: the words are no control.
_WORDY = re.compile(
    r"^(?:write|type|search|find|look|tell|send|message|ask|e-?mail|call|remind|draw|book|buy|order|delete|remove|rename|move"
    r"|copy|drag|translate|replace|fill|put|say)\b",
    re.I,
)
_SEVERAL = re.compile(r"(?:\b(?:and|then|after\s+that)\b|,)\s+(?:\w+\s+){0,2}\w+", re.I)
_MOST_NAMED = 9  # words: a longer request says more than a name


def named(text: str, table) -> Step | None:
    """The step for a request that names a control of the app in front
    ("subscribe to this channel", "make the title bold"), or None."""
    s = wording(text).strip(" .!?")
    if not s or table is None:
        return None
    # "yes", "don't save": the answer to a dialog that is open.
    if len(s.split()) <= 3 and (found := ground.find(s, table)) is not None and found.score >= 0.97:
        if element_dialog(found.el) or found.el.get("layer"):
            return Step("press", names=(found.name,))
    if m := _PRESSES.match(s):
        found = ground.find(m["what"], table)
        if found is not None or not _SEVERAL.search(m["what"]):
            return Step("press", names=(found.name if found else m["what"].strip(" \"'"),))
        return None
    if len(s.split()) > _MOST_NAMED or _SEVERAL.search(s) or _WORDY.match(s):
        return None
    if m := _SWITCH.match(s):
        what = (m["what"] or m["what2"]).strip()
        on = bool(m["on"]) if m["what"] else m["way"].lower() == "on"
        if (found := ground.find(what, table, want="switch")) is not None:
            return Step("switch", names=(found.name,), on=on)
        found = ground.find(what, table) if on else None
        return Step("press", names=(found.name,)) if found else None
    if (m := _GOES.match(s)) and (found := ground.find(m["what"], table)) is not None:
        return Step("press", names=(found.name,))
    # A control whose whole name is in the request: the longest one.
    said = ground.key_words(s)
    best: list[tuple[int, str]] = []
    for el in table.elements.values():
        name = ground.element_name(el)
        words = ground.key_words(name)
        if not words or ground.element_role(el) in ground.TEXTS | ground.FIELDS or el.get("enabled") is False:
            continue
        if len(ground.plain(name)) >= 4 and _inside(words, said) and 3 * len(words) >= len(said):
            best.append((len(words), name))
    best.sort(key=lambda b: -b[0])
    names = {ground.plain(b[1]) for b in best if b[0] == best[0][0]} if best else set()
    return Step("press", names=(best[0][1],)) if len(names) == 1 else None


def _inside(words: list[str], said: list[str]) -> bool:
    """`words` are in `said`, one after the other."""
    return any(said[i : i + len(words)] == words for i in range(len(said) - len(words) + 1))
