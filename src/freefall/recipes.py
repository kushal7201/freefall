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

from . import ground, instant, phrases, sites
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
    shut    close the app called `what`, when it is open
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


_PHOTO = re.compile(
    r"^(?:(?:take|click|snap|shoot)\s+(?:a|my|me\s+a|another)\s+(?:photo|picture|pic|selfie)(?:\s+(?:of\s+me|with\s+(?:the|my)\s+(?:camera|webcam)))?)$",
    re.I,
)


_KIND = r"(?:files?|documents?|folders?|pdfs?|photos?|pictures?|videos?|spreadsheets?|presentations?)"
_FIND_FILE = re.compile(
    rf"^(?:(?:find|search(?:\s+for)?|look\s+for|locate)\s+(?:me\s+)?|where\s+(?:is|are)\s+)(?:(?:the|a|an|all|all\s+the)\s+{_KIND}|(?:all\s+)?my\s+{_KIND}(?:\s+of)?|{_KIND}(?=\s+(?:called|named|about)\b))"
    r"\s+(?:(?:that\s+(?:is|are)\s+)?(?:called|named|titled|with\s+the\s+name|about)\s+)?(?!(?:in|on|from|here|i|that|of|with)\b)[\"'“]?(?P<name>[^\"'“”\\/:*?<>|]{2,60}?)[\"'”]?$",
    re.I,
)
_NO_FILE = re.compile(r"^(?:menu|tab|button|explorer|name|size|path|manager|type|option|icon)s?$", re.I)
_LAST_FILE = re.compile(
    r"^(?:open|show(?:\s+me)?|view|launch)\s+(?:the\s+|my\s+)?(?:last|latest|newest|most\s+recent|recent)\s+(?:(?P<what>download|screenshot)(?:ed\s+(?:file|document|thing|one))?|(?:file|document|thing|one)\s+(?:that\s+)?(?:i|we)\s+(?:just\s+)?(?P<what2>download)ed)$"
    r"|^(?:open|show(?:\s+me)?|view)\s+(?:the\s+|what\s+)(?:(?:file|document|thing)\s+)?(?:that\s+)?i\s+(?:just\s+|last\s+)?(?P<what3>download)ed$",
    re.I,
)
_CLOSE_ALL = re.compile(
    r"^(?:close|quit|exit|kill)\s+(?:all|everything|every)(?:\s+(?:of\s+)?(?:(?:my|the)\s+)?(?:open\s+)?(?:windows?|apps?|programs?))?$",
    re.I,
)
# "Close Chrome". "Close this window" and the app in front are instant (phrases.py).
_CLOSE_APP = re.compile(
    r"^(?:close|quit|exit|kill|end|terminate|shut(?:\s+down)?)\s+(?:the\s+|my\s+)?(?P<name>[\w][\w .+&'-]{1,40}?)(?:\s+(?:app|application|program|browser|window))?$",
    re.I,
)
_EMPTY_BIN = re.compile(r"^(?:empty|clear|clean)(?:\s+out)?\s+(?:the\s+|my\s+)?(?:recycle\s+bin|trash|bin)$", re.I)


_TOO_SMALL = re.compile(
    r"^(?:(?:the|this|my)\s+)?(?:text|font|letters|writing|words|page|everything)(?:\s+(?:here|on\s+(?:the|my|this)\s+\w+))?\s+(?:is|are|looks?)\s+(?:way\s+|much\s+)?too\s+(?:small|tiny)$"
    r"|^i\s+(?:can't|cannot|can\s+not|can\s+hardly)\s+(?:read|see)\s+(?:this|it|that|the\s+text|anything)(?:\s+(?:here|well|properly))?$",
    re.I,
)
_NO_SOUND = re.compile(
    r"^i\s+(?:can't|cannot|can\s+not|can\s+hardly)\s+hear\s+(?:anything|it|this|that|you|the\s+(?:video|music|sound|song))(?:\s+well)?$",
    re.I,
)


def _trouble(s: str, app: str | None) -> tuple[Step, ...] | None:
    """What people say when they cannot read or hear something."""
    if _TOO_SMALL.match(s):
        if app and is_browser(app):
            return (
                Step("key", "ctrl+="),
                Step("key", "ctrl+=", then="Made the page larger. Say “zoom out” to go back"),
            )
        return (Step("open", "Text size settings"), Step("look", "Here you make the text of every app larger."))
    if _NO_SOUND.match(s):
        louder = "Turned the sound on and up. Still nothing? Say “open sound settings” to see where it plays"
        return (Step("system", "mute off"), Step("system", "volume up 20", then=louder))
    return None


def _running(name: str) -> str | None:
    """The app called `name`, when that is the name of one."""
    said = " ".join(name.lower().split())
    if said in phrases.APPS or said in _APP_ALONE:
        return _APP_ALONE.get(said, name.strip())
    site = sites.site(said)
    return site.name if site else None


def _places(s: str) -> tuple[Step, ...] | None:
    """Files by their name, the newest one, and what is better done by hand."""
    if m := _LAST_FILE.match(s):
        what = (m["what"] or m["what2"] or m["what3"]).lower()
        return (Step("open", f"my last {what}", then=f"Opened your last {what}"),)
    if (m := _FIND_FILE.match(s)) and not _NO_FILE.match(m["name"]):
        name = re.sub(r"\s+(?:file|document|folder)$", "", m["name"].strip(), flags=re.I)
        return (Step("open", f"files called {name}", then=f"Looking for “{name}” in your folders"),)
    if (m := _CLOSE_APP.match(s)) and (name := _running(m["name"])):
        return (Step("shut", name),)
    if _CLOSE_ALL.match(s):
        tip = (
            "I close one window at a time, so nothing unsaved is lost. Say “close this window”, or “show the desktop” "
            "to put all of them away."
        )
        return (Step("look", tip),)
    if _EMPTY_BIN.match(s):
        tip = "Look through it once. “Empty Recycle Bin” at the top deletes all of it for good."
        return (Step("open", "Recycle Bin"), Step("look", tip))
    return None


def _photo(s: str) -> tuple[Step, ...] | None:
    if not _PHOTO.match(s):
        return None
    return (
        Step("open", "Camera"),
        Step("press", names=("Take Photo", "Take a photo"), then="Took a photo. It is in your Pictures"),
    )


_APP_ALONE = {
    "settings": "Settings",
    "windows settings": "Settings",
    "files": "File Explorer",
    "file explorer": "File Explorer",
    "store": "Microsoft Store",
    "app store": "Microsoft Store",
    "notes": "Sticky Notes",
    "sticky notes": "Sticky Notes",
    "word": "Word",
    "brave": "Brave",
    "edge": "Microsoft Edge",
    "outlook": "Outlook",
    "teams": "Microsoft Teams",
    "zoom": "Zoom",
    "slack": "Slack",
    "mail": "Mail",
    "email": "Mail",
    "emails": "Mail",
    "inbox": "Mail",
    "photos": "Photos",
    "calendar": "Calendar",
    "maps": "Maps",
    "camera": "Camera",
    "clock": "Alarms & Clock",
    "alarms": "Alarms & Clock",
    "documents": "Documents",
    "pictures": "Pictures",
    "videos": "Videos",
    "music": "Music",
}


def bare_app(text: str) -> str | None:
    """The app or folder whose name is all that was said ("calendar", "my
    photos"), where no control of the app in front has that name."""
    s = re.sub(r"^(?:the|my)\s+|\s+(?:app|folder)$", "", wording(text).strip(" .!?").lower())
    return _APP_ALONE.get(s)


_SLIDES = re.compile(r"\b(?:power\s?point|impress|keynote|slides)\b", re.I)
_SLIDE_KEYS = (
    (r"(?:(?:go\s+to|show|move\s+to)\s+)?(?:the\s+)?next\s+slide", "pagedown", "Next slide"),
    (
        r"(?:(?:go\s+(?:back\s+)?to|show|move\s+to)\s+)?(?:the\s+)?(?:previous|last)\s+slide|(?:go\s+)?back\s+(?:a|one)\s+slide",
        "pageup",
        "Previous slide",
    ),
    (
        r"(?:start|begin|play|run|launch)\s+(?:the\s+|my\s+)?(?:slide\s?show|presentation)(?:\s+from\s+the\s+(?:start|beginning))?|present(?:\s+this)?",
        "f5",
        "The slide show runs",
    ),
    (
        r"(?:start|begin|play|run)\s+(?:the\s+|my\s+)?(?:slide\s?show|presentation)\s+(?:from\s+)?(?:here|this\s+slide)",
        "shift+f5",
        "The slide show runs from here",
    ),
    (
        r"(?:stop|end|exit|close|leave)\s+(?:the\s+|my\s+)?(?:slide\s?show|presentation)",
        "escape",
        "Ended the slide show",
    ),
)
_LOOKS = re.compile(
    r"^(?:make\s+(?:it|this|that|the\s+(?:text|selection|title|word|line|sentence)|selected\s+text)\s+(?P<a>bold|italic|underlined?)"
    r"|(?P<b>bold|italici[sz]e|underline)(?:\s+(?:it|this|that|the\s+(?:text|selection)|selected\s+text))?)$",
    re.I,
)


def _format(s: str, app: str | None) -> tuple[Step, ...] | None:
    """Slides, and how selected text looks."""
    if app and _SLIDES.search(app):
        for pattern, keys, then in _SLIDE_KEYS:
            if re.fullmatch(pattern, s, re.I):
                return (Step("key", keys, then=then),)
    if (m := _LOOKS.match(s)) and app and not re.search(r"\bnote\s?pad\b(?!\+)", app, re.I):
        look = (m["a"] or m["b"]).lower()[0]
        # Ctrl+U in a browser shows the source of the page.
        if look == "u" and is_browser(app):
            return None
        return (Step("key", f"ctrl+{look}", then={"b": "Bold", "i": "Italic", "u": "Underlined"}[look]),)
    return None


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
            # "about" says little: "find something about taxes".
            if need and need != {"about"} and need <= said and (best is None or len(need) > best[0]):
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


def _in_settings(dark: bool) -> tuple[Step, ...]:
    """Dark mode where the client cannot switch it itself."""
    return (
        Step("open", "Colors settings"),
        Step("press", names=("Choose your color", "Choose your mode", "Choose your default app mode")),
        Step("press", names=("Dark" if dark else "Light",)),
    )


def _dark(s: str) -> tuple[Step, ...] | None:
    if m := _NOT_DARK.match(s):
        return _in_settings((m["way"] or m["way2"]).lower() == "light")
    if m := _DARK.match(s):
        return _in_settings(m["way"].lower() == "dark")
    return None


def direct(steps: tuple[Step, ...], capabilities: frozenset[str] | set[str]) -> tuple[Step, ...]:
    """The same job with what this client does by itself, without opening
    Settings for it."""
    if "system.theme" in capabilities:
        for dark in (True, False):
            long = _in_settings(dark)
            for i in range(len(steps) - len(long) + 1):
                if steps[i : i + len(long)] == long:
                    now = Step("system", f"theme {'dark' if dark else 'light'}", then=steps[i + len(long) - 1].then)
                    return direct((*steps[:i], now, *steps[i + len(long) :]), capabilities)
    return steps


def _switch(s: str) -> tuple[Step, ...] | None:
    m = _SWITCH.match(s)
    if not m:
        return None
    what = (m["what"] or m["what2"]).strip()
    on = bool(m["on"]) if m["what"] else m["way"].lower() == "on"
    found = page_with(what)
    if found is None:
        # "Turn on the hotspot": its switch has a name nobody says.
        if " ".join(ground.key_words(what)) in {" ".join(ground.key_words(b)) for b in _BARE} and (
            page := page_for(what)
        ):
            return (Step("open", page.open), Step("look", f"Here you turn {what} {'on' if on else 'off'}."))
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


_PAGE = re.compile(
    r"^(?:(?:the|my|windows)\s+)*(?P<what>[\w][\w &/-]{1,40}?)\s+(?:settings?|preferences|options)(?:\s+(?:page|in\s+windows))?$",
    re.I,
)
# A switch of Windows said on its own: "Bluetooth", "night light".
_BARE = (
    "bluetooth|wifi|vpn|hotspot|mobile hotspot|night light|blue light filter|airplane mode|flight mode|battery saver"
    "|focus assist|do not disturb|clipboard history|nearby sharing"
).split("|")
_TROUBLE = re.compile(
    r"^(?:(?:my|the)\s+)?(?P<what>[\w][\w &/-]{1,30}?)\s+(?:(?:is|are)\s+not|isn't|aren't|not|does\s+not|doesn't|do\s+not|don't|did\s+not|won't|will\s+not|can't|cannot|stopped|keeps?)"
    r"\s+(?:work(?:ing)?|connect(?:ing|ed)?|turn(?:ing)?\s+on|show(?:ing)?(?:\s+up)?|found|detected|print(?:ing)?|disconnecting|dropping|respond(?:ing)?)(?:\s+(?:anymore|any\s+more|now|today|properly|again))?$"
    r"|^(?:fix|troubleshoot|repair)\s+(?:my\s+|the\s+)?(?P<what2>[\w][\w &/-]{1,30}?)(?:\s+(?:problems?|issues?|connection))?$"
    r"|^(?:there\s+is\s+|i\s+have\s+|i\s+hear\s+|i\s+get\s+)?no\s+(?P<what3>sound|audio|internet|wi-?fi|bluetooth|network)(?:\s+(?:on|in|from)\s+(?:my|this|the)\s+\w+)?$"
    r"|^(?:problems?|trouble|issues?)\s+with\s+(?:my\s+|the\s+)?(?P<what4>[\w][\w &/-]{1,30})$",
    re.I,
)
# What people call the part, where the page has another name for it.
_PART_PAGE = {
    "mic": "microphone",
    "speaker": "sound",
    "speakers": "sound",
    "internet": "network",
    "keyboard": "typing",
    "screen": "display",
}


# "Is Bluetooth on?": the page says it. A model can only guess.
_IS_ON = re.compile(
    r"^(?:is|are)\s+(?:my\s+|the\s+)?(?P<what>[\w][\w &/-]{1,40}?)\s+(?:(?:turned|switched)\s+)?(?:on|off|enabled|disabled|active)(?:\s+(?:or\s+off|right\s+now|now))?$",
    re.I,
)


def _page(s: str) -> tuple[Step, ...] | None:
    """A page of Settings by its name, and the page of what does not work."""
    if (m := _IS_ON.match(s)) and (page := page_with(m["what"])) is not None:
        return (Step("open", page[0].open), Step("look", f"Here Windows shows whether {page[1]} is on."))
    plain = " ".join(ground.key_words(s))
    if plain in {" ".join(ground.key_words(b)) for b in _BARE} and (page := page_for(s)):
        return (Step("open", page.open), Step("look", "Here is where you change that."))
    if m := _PAGE.match(s):
        what = m["what"].strip()
        page = page_for(what)
        if page and set(ground.key_words(what)) <= {w for p in (page.name, *page.also) for w in ground.key_words(p)}:
            return (Step("open", page.open),)
        return None
    if m := _TROUBLE.match(s):
        what = (m["what"] or m["what2"] or m["what3"] or m["what4"]).strip().lower()
        if page := page_for(_PART_PAGE.get(what, what)):
            tip = (
                "Here are its settings. Windows can also look for the problem itself: say “open troubleshoot settings”."
            )
            return (Step("open", page.open), Step("look", tip))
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
    rf"^(?P<verb>write|type|draft|compose|create|make|put|add|generate)\s+(?P<what>.+?)\s+(?:in|into|on|to|inside|using)\s+{_PLACE}$",
    re.I,
)
_OPEN_WRITE = re.compile(
    r"^(?:open|start|launch)\s+(?:the\s+|an?\s+(?:new\s+|blank\s+|empty\s+)+)?(?P<app>[\w][\w .+-]{1,40}?)(?:\s+app)?(?:\s+and\s+then|\s+and|\s+then|,)\s+"
    r"(?:write|draft|compose|create|make|generate)\s+(?P<what>.+)$",
    re.I,
)
_WRITE_HERE = re.compile(
    r"^(?:write|draft|compose|create|make|put|add|generate)\s+(?P<what>.+?)\s+(?:here|in\s+(?:here|this(?:\s+\w+)?))$",
    re.I,
)


def composes(what: str) -> bool:
    """`what` is something to come up with, not the very words to type."""
    return bool(re.match(r"(?:something\s+|a\s+few\s+lines\s+)?about\s+\w", what, re.I)) or bool(
        re.match(rf"(?:me\s+)?(?:an?|some|the|two|three|four|five|ten|\d+|my)?\s*{_THING}", what, re.I)
    )


# "write hello in Notepad": words to type as they are. Anything that could be
# a subject is left to the model.
_SUBJECT = re.compile(
    r"^(?:an?|some|the|my|our|me|us|about|how|why|what|when|where|who|something|anything|all)\b|\b(?:about|for|explaining|describing|code|program"
    r"|function|table|html|css|python|java\w*|sql|lyrics|words?|paragraphs?|lines?)\b",
    re.I,
)


def _literal(what: str) -> str | None:
    """The words in "write hello world in Notepad", or None."""
    s = what.strip()
    if quoted := instant._quoted(s):
        return quoted
    s = re.sub(r"^(?:the\s+)?(?:words?|text)\s+(?=\S)", "", s, flags=re.I)
    return s if s and len(s.split()) <= 12 and not _SUBJECT.search(s) else None


_APP_FOR = {"a new document": "Word", "a document": "Word", "word document": "Word"}


def _app_name(said: str) -> str:
    s = " ".join(said.lower().split())
    if re.search(r"document$", s):
        return "Word"
    if re.search(r"(?:text file|note)$", s) and "notes" not in s and "one" not in s:
        return "Notepad"
    return {"note pad": "Notepad", "word pad": "WordPad", "one note": "OneNote"}.get(s, said.strip())


def _write(s: str) -> tuple[Step, ...] | None:
    if m := _WRITE_IN.match(s):
        app, what, verb = Step("open", _app_name(m["app"])), m["what"].strip(), m["verb"].lower()
        if composes(what):
            return (app, Step("write", what))
        words = instant._quoted(what) or what if verb == "type" else _literal(what)
        if words and verb in ("type", "write", "put", "add"):
            return (app, Step("type", text=words))
        return (app, Step("write", what)) if verb in ("write", "draft", "compose", "generate") else None
    if (m := _OPEN_WRITE.match(s)) and composes(m["what"]):
        return (Step("open", _app_name(m["app"])), Step("write", m["what"].strip()))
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
_NEW_TAB = re.compile(
    r"^(?:(?:open|make|create|start|get|give\s+me)\s+)?(?:me\s+)?(?:an?(?:other)?\s+|the\s+)?(?:new\s+)?(?:browser\s+)?tab$",
    re.I,
)
_NEW_FOLDER = re.compile(
    r"^(?:make|create|add|new)\s+(?:me\s+)?(?:an?\s+)?(?:new\s+)?folder(?:\s+(?:in|on|inside|under)\s+(?:the\s+|my\s+)?(?P<where>[\w][\w -]{1,40}?)(?:\s+folder)?)?$|^new\s+folder$",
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
    if _NEW_TAB.match(s) and "tab" != s.lower() and not (app and is_browser(app)):
        return (Step("open", "browser"), Step("key", "ctrl+t", then="Opened a new tab"))
    if m := _NEW_FOLDER.match(s):
        where = (
            m["where"] if m["where"] and m["where"].lower() not in ("here", "this") else "" if explorer else "Desktop"
        )
        head = (Step("open", where[0].upper() + where[1:]),) if where else ()
        return (*head, Step("key", "ctrl+shift+n", then="Made a new folder. Type its name and press Enter"))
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
    r"^(?:play|put\s+on|listen\s+to|hear|watch)\s+(?:me\s+)?(?:some\s+|the\s+(?:song|video|track)\s+|a\s+)?(?P<what>.+?)"
    r"(?:\s+(?:on|from|in|with)\s+(?P<where>you\s?tube(?:\s+music)?|spotify))?$",
    re.I,
)
# "play the music", "play it": the key on the keyboard.
_PLAYER = re.compile(
    r"^(?:it|this|that|music|the\s+music|my\s+music|(?:the|this)\s+(?:song|video|track|movie)|something|a\s+(?:song|video)|next|previous"
    r"|the\s+next.*|the\s+previous.*|video|song|songs|videos|again|one)$",
    re.I,
)


# Nothing named, but not "play": that is the key of what is already there.
_ANY_MUSIC = re.compile(
    r"^(?:play|put\s+on|listen\s+to|hear)\s+(?:me\s+)?(?:some|any|a\s+few|nice|good)\s+(?:music|songs?|tunes?)$", re.I
)


# "Open a YouTube tutorial for an AI engineer course", "show me videos about
# gardening", "YouTube lofi beats".
_KINDS = (
    r"tutorials?|videos?|lectures?|lessons?|courses?|classes|class|trailers?|playlists?|documentar(?:y|ies)|podcasts?|reviews?|interviews?"
    r"|songs?|movies?|films?|shorts|clips?|episodes?|highlights"
)
_SHOWS = (
    r"(?P<verb>open(?:\s+up)?|show|find|search(?:\s+for)?|get|give|start|play|watch|put\s+on|look\s+(?:for|up)|see)"
)
_SOME = r"(?:me\s+)?(?:(?P<one>an?|one|the)\s+|some\s+|any\s+|a\s+few\s+)?(?:(?:good|best|nice|new|latest|short|full|free)\s+)*"
_TUBE = r"you\s?tube"
_ABOUT = r"(?:for|on|of|about|to|by|from|explaining|regarding|related\s+to|with|called|named|titled)"
_VIDEO = (
    # a YouTube tutorial for X; a tutorial about X (on YouTube)
    re.compile(
        rf"^{_SHOWS}\s+{_SOME}(?:{_TUBE}\s+(?P<kind>{_KINDS})|(?P<kind2>tutorials?|videos?|lectures?|documentar(?:y|ies)|trailers?))\s+{_ABOUT}\s+"
        rf"(?P<what>.+?)(?:\s+(?:on|from|in)\s+{_TUBE})?$",
        re.I,
    ),
    # an X tutorial on YouTube
    re.compile(rf"^{_SHOWS}\s+{_SOME}(?P<what>.+?)\s+(?P<kind>{_KINDS})\s+(?:on|from|in)\s+{_TUBE}$", re.I),
    # X on YouTube; find and play have their own rules
    re.compile(rf"^(?P<verb>open|show|see|get|start)\s+{_SOME}(?P<what>.+?)\s+(?:on|from|in)\s+{_TUBE}$", re.I),
    # (open) YouTube X
    re.compile(rf"^(?P<verb>(?:open\s+|go\s+to\s+)?){_TUBE}\s+(?:for\s+)?(?P<what>.+)$", re.I),
)
_NO_VIDEO = re.compile(
    r"^(?:and\b|then\b|,|(?:app|website|web\s?site|site|settings?|studio|music|premium|kids|history|home(?:\s?page)?|page|channel|account|subscriptions?|library"
    r"|shorts|in|on|with|please|now|here|it|this|that|is|not|search|type|write|play|app\s.*|in\s.*)$)",
    re.I,
)


def _videos(s: str) -> tuple[Step, ...] | None:
    """Videos about something: the results, and for one video the first that fits."""
    for pattern in _VIDEO:
        m = pattern.match(s)
        if not m:
            continue
        found = m.groupdict()
        what = re.sub(r"^(?:an?|the)\s+", "", found["what"].strip(" .,"), flags=re.I)
        if not what or len(what) > 100 or _NO_VIDEO.match(what) or _PLAYER.match(what):
            return None
        kind = (found.get("kind") or found.get("kind2") or "").lower()
        words = set(ground.key_words(what))
        tell = kind and not kind.startswith(("video", "clip")) and not set(ground.key_words(kind)) <= words
        query = f"{what} {kind}" if tell else what
        one = (
            kind
            and not kind.endswith("s")
            and found["verb"].lower().split()[0] in ("open", "play", "watch", "start", "put")
        )
        address = sites.fill(sites.site("YouTube").search, q=query)
        if address is None:
            return None
        then = f"Here is what YouTube has for “{query}”"
        return (Step("open", address), Step("pick", query)) if one else (Step("open", address, then=then),)
    return None


_OPEN_AND_PLAY = re.compile(
    rf"^(?:open|go\s+to|launch|start)\s+{_TUBE}\s*(?:,|\band\b|\bthen\b)\s*(?:then\s+)?(?:play|watch|start|put(?:\s+on)?)\s+(?P<what>.+)$",
    re.I,
)


def _play(s: str, app: str | None) -> tuple[Step, ...] | None:
    if m := _OPEN_AND_PLAY.match(s):
        s = f"play {m['what']} on YouTube"
    if found := _videos(s):
        return found
    if _ANY_MUSIC.match(s):
        s = "play popular music mix"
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
_VIA = r"whats\s?app|telegram|signal|messenger|teams|slack|discord|instagram"
_MESSAGE = re.compile(
    r"^(?:(?:tell|message|text|whats\s?app|ping|dm|msg)|(?:send|write|drop)\s+(?:an?\s+)?(?:message|text|msg|dm|note)\s+to)\s+(?:to\s+)?(?P<rest>.+)$",
    re.I,
)
# The app, wherever it stands in the request.
_ON_APP = re.compile(
    rf"\s+(?:on|in|via|over|using|through|from)\s+(?:my\s+|the\s+)?(?P<app>{_VIA})(?:\s+(?:app|group|chat))?\b", re.I
)
_OPEN_APP = re.compile(
    rf"^(?:(?:open|go\s+to|start|launch|use)\s+(?:my\s+|the\s+)?(?P<app>{_VIA})(?:\s+app)?(?:\s*,?\s*(?:and\s+)?then\s+|\s*,\s*|\s+and\s+)"
    rf"|(?:in|on|using)\s+(?P<app2>{_VIA})\s*,?\s+)(?P<rest>.+)$",
    re.I,
)
_APP_MESSAGE = re.compile(
    rf"^(?:send|write|drop)\s+(?:an?\s+)?(?P<app>{_VIA})(?:\s+(?:message|text|msg))?\s+to\s+(?P<rest>.+)$", re.I
)
# "send hi to mom", "send mom a message saying hi"
_SEND_TO = re.compile(
    r"^(?:send|say|write)\s+[\"'“]?(?P<what>.+?)[\"'”]?\s+to\s+(?P<who>(?:my\s+)?[\w'-]+(?:\s+[\w'-]+){0,2})$", re.I
)
_SEND_A = re.compile(
    r"^(?:send|write|drop)\s+(?P<who>(?:my\s+)?[\w'-]+(?:\s+(?!an?\b)[\w'-]+)?)\s+(?:an?\s+)?(?:message|text|msg|note)\s*(?:,|:|\bsaying\b(?:\s+that)?|\bthat\b|\band\s+say\b|\bto\s+say\b)\s*(?P<what>.+)$",
    re.I,
)
_NO_MESSAGE = re.compile(
    r"^(?:an?\s+)?(?:message|text|msg|photo|picture|file|video|image|document|location|contact|this|it|that|these)\b",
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


def _who_what(rest: str, table) -> tuple[str, str] | None:
    """(who, what) of "mom I am late"."""
    if said := re.match(r"(?P<who>.{1,40}?)\s+(?:saying|that\s+says)(?:\s+that)?\s+(?P<what>.+)$", rest, re.I):
        return said["who"], said["what"]
    # The name of a chat that shows beats any guess where the name ends.
    words = rest.split()
    for n in range(min(4, len(words) - 1), 0, -1):
        if ground.find(" ".join(words[:n]), table) is not None:
            while n > 1 and words[n - 1].lower() in ("that", "saying", "to", "and"):
                n -= 1
            return " ".join(words[:n]), " ".join(words[n:])
    split = _WHO_WHAT.match(rest)
    return (split["who"].strip(), split["what"].strip()) if split else None


def _message(s: str, app: str | None, table) -> tuple[Step, ...] | None:
    """A message to somebody, with the app named anywhere in the request, or
    sent from the messenger one is in."""
    via = ""
    if m := _OPEN_APP.match(s):
        via, s = m["app"] or m["app2"], m["rest"].strip()
    elif m := _APP_MESSAGE.match(s):
        via, s = m["app"], f"message {m['rest'].strip()}"
    elif m := re.match(rf"({_VIA})\s+(?=\S+\s+\S)", s, re.I):  # "WhatsApp mom that I am late"
        via, s = m[1], "message " + s[m.end() :]
    if (m := _ON_APP.search(s)) and not via:
        via, s = m["app"], s[: m.start()] + s[m.end() :]
    here = bool(app and _MESSENGERS.search(app))
    if not (via or here):
        return None
    found = None
    if m := _SEND_A.match(s):
        found = (m["who"], m["what"])
    elif (m := _SEND_TO.match(s)) and not _NO_MESSAGE.match(m["what"]):
        found = (m["who"], m["what"])
    elif m := _MESSAGE.match(s):
        found = _who_what(m["rest"].strip(), table)
    if not found:
        return None
    who = found[0].strip()
    what = re.sub(r"^(?:that|saying(?:\s+that)?|to\s+say(?:\s+that)?)\s+", "", found[1].strip(), flags=re.I).strip(
        " \"'“”"
    )
    if not who or not what or who.lower() in ("me", "you", "it", "them", "everyone"):
        return None
    what = what[0].upper() + what[1:]
    steps = []
    if via and not (here and via.lower().replace(" ", "") in app.lower().replace(" ", "")):
        steps.append(Step("open", "WhatsApp" if via.lower().replace(" ", "") == "whatsapp" else via))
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
        return _places(s) or _in_app(s, app, table) or _play(s, app)
    if "system" in can and (found := _alarm(s, now)):
        return found
    return (
        _settings(s)
        or _page(s)
        or _trouble(s, app)
        or _photo(s)
        or _write(s)
        or _save_as(s, app)
        or _files(s, app)
        or _format(s, app)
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
    if re.fullmatch(r"(?:log|sign)\s+me\s+in", s, re.I):
        s = "click sign in"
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
