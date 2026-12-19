"""Instant commands of a client that opens apps and sites and runs `system`
lines (capabilities `open` and `system`): what people ask a computer most,
matched without a model.

    volume, mute, brightness, music keys, windows, the desktop, a screenshot,
    lock, sleep, restart, shut down, sign out, the battery, timers
                                      -> system ...
    "what time is it", "what day is it"          -> answered by the brain
    open | launch | start | go to | switch to X  -> open "X", and for a known
                                      site its address when no app is called X
    search for X | look up X on YouTube | directions to X | weather in X
                                      -> open "https://..."
    copy, paste, save, redo, print, full screen, close tab, "press tab three times"
                                      -> press ...
    several of these in one sentence  -> one after the other

`match` gives the steps in order, or None. A request is split only when every
part is a command by itself, and anything unsure is None: the model gets the
whole request. The grammar every client has (instant.py) is asked last.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, replace

from . import instant, misheard, sites
from .act.keys import parse_combo
from .commands import MAX_TIMER_LABEL, MAX_TIMER_S, quote
from .instant import Intent, is_browser
from .open_links import SCHEME
from .platforms import resolve_platform
from .spoken import LEVEL, NUMBER, bare, leading_duration, number, percent, tight, trailing_duration, wording

MAX_REQUEST = 400  # characters: a longer request is a task
MAX_STEPS = 6
MAX_PRESSES = 20
MAX_QUERY = 150


@dataclass(frozen=True)
class Here:
    """What a phrase depends on besides its words."""

    can: frozenset[str]
    platform: str | None = None
    app: str | None = None  # the app input goes to
    last_scroll: tuple[float, int, int] | None = None
    now: float | None = None
    # Opened earlier in this sentence: an app that is no browser, or a site.
    opened: bool = False
    site: sites.Site | None = None


def match(
    text: str,
    *,
    can: frozenset[str] | set[str] = frozenset(),
    last_scroll: tuple[float, int, int] | None = None,
    now: float | None = None,
    platform: str | None = None,
    app: str | None = None,
) -> tuple[Intent, ...] | None:
    """The instant commands `text` asks for, in order, or None. `can`: which
    of `open` and `system` the client runs; with neither, only the grammar
    every client has."""
    here = Here(frozenset(can) & {"open", "system"}, platform, app, last_scroll, now)
    if not here.can:
        one = _common(text, here)
        return (one,) if one else None
    if not isinstance(text, str) or "\n" in text.strip():
        return None
    if len(text) <= MAX_REQUEST:
        s = wording(text)
        if steps := _whole(s, here) or _several(s, here):
            return steps
    one = _common(text, here)  # "type ..." may be long
    return (one,) if one and one.kind != "open" else None


def _common(text: str, here: Here) -> Intent | None:
    return instant.match(text, last_scroll=here.last_scroll, now=here.now, platform=here.platform, app=here.app)


# ------------------------------------------------------------------ one command


def _one(s: str, here: Here) -> Intent | None:
    t = tight(s)
    if not t:
        return None
    if "system" in here.can:
        if line := _system(t, here):
            return Intent("system", text=line)
        if what := _clock(t):
            return Intent("clock", text=what)
        if timer := _timer(s):
            return timer
    if found := _keys(t, here):
        return found
    if "open" in here.can and (found := _search(s, here) or _open(s, here)):
        return found
    if found := _write(s):
        return found
    one = _common(s, here)
    return one if one and one.kind != "open" else None


_MY = r"(?:(?:the|my|this|your) )?"
_VOLUME = (
    rf"{_MY}(?:(?:system|computer|pc|laptop|master|main|windows|speaker|sound|audio|music) )?"
    r"(?:volume(?: level)?|sound|audio|speakers?)"
)
_BRIGHTNESS = rf"{_MY}(?:(?:screen|display|monitor|laptop|computer) )?brightness(?: level)?"
_SCREEN = rf"{_MY}(?:screen|display|monitor)"
_BIT = r"(?:just )?(?:a (?:little |tiny )?bit|a little|a tad|a touch|a notch|slightly|some)(?: more)?"
_LOT = r"(?:a (?:whole )?lot|a ton|much|way)(?: more)?"
_TAIL = rf"(?: (?P<tail>(?:(?:by|to|at) )?{LEVEL}|(?:by )?(?:{_BIT}|{_LOT})|all the way|again|more))?"
_UP = frozenset("up raise increase boost lift higher more louder brighter brighten quiet low dark dim!".split())


def _level_forms(what: str, turned: str) -> list[re.Pattern[str]]:
    """How people move a level `what`. `turned`: what they also turn up and down."""
    turn = rf"(?:(?:turn|put|bring|crank|push|pump) {what}|(?:turn|crank|pump) (?:{turned}))"
    return [
        re.compile(p + "$")
        for p in (
            rf"{turn} (?:back |(?P<far>all the way ))?(?P<way>up|down){_TAIL}",
            rf"(?:turn|bring|crank|push|pump)(?: back)? (?P<way>up|down) (?:{what}|{turned}){_TAIL}",
            rf"(?P<way>raise|increase|boost|lift|lower|reduce|decrease|drop) {what}{_TAIL}",
            rf"{what} (?P<way>up|down|higher|lower){_TAIL}",
            rf"(?P<way>more|less) {what}",
            rf"(?:(?:set|put|change|make|adjust|turn|bring|get|keep) )?{what}(?: (?:to|at|on))? (?P<level>{LEVEL})",
            rf"(?:(?:set|put|turn) )?(?P<level>max|maximum|full|half|minimum|min) {what}",
        )
    ]


_LEVELS = {
    "volume": _level_forms(_VOLUME, rf"{_MY}music|it")
    + [
        re.compile(p + "$")
        for p in (
            rf"(?:(?:make|turn|play) (?:it|this|that|{_VOLUME}|{_MY}music) )?(?:(?P<much>{_BIT}|{_LOT}) )?"
            rf"(?P<way>louder|quieter|softer)(?: (?P<tail>{_BIT}|{_LOT}))?",
            rf"(?:(?:it|that|this|{_VOLUME}|{_MY}music)(?:'?s| is) )?(?:(?:way|much|a bit|a little) )?too (?P<way>loud|quiet|low)(?: (?:in )?here)?",
        )
    ],
    "brightness": _level_forms(_BRIGHTNESS, "(?!)")
    + [
        re.compile(p + "$")
        for p in (
            rf"(?:make {_SCREEN} )?(?:(?P<much>{_BIT}|{_LOT}) )?(?P<way>brighter|dimmer|darker)(?: (?P<tail>{_BIT}|{_LOT}))?",
            rf"(?P<way>brighten|dim|darken)(?: up)? {_SCREEN}{_TAIL}",
            rf"{_SCREEN}(?:'?s| is) (?:(?:way|much|a bit|a little) )?too (?P<way>bright|dark)",
        )
    ],
}
# Said of the screen, or of a picture being edited.
_VAGUE = frozenset({"darker"})


def _level(what: str, m: re.Match[str]) -> str | None:
    g = m.groupdict()
    if said := g.get("level"):
        n = percent(said)
        return None if n is None else f"{what} set {n}"
    way = "up" if g["way"] in _UP else "down"
    tail = g.get("tail") or g.get("much") or ""
    if tail == "all the way" or g.get("far"):
        return f"{what} set {100 if way == 'up' else 0}"
    if re.fullmatch(_BIT, tail.removeprefix("by ")):
        return f"{what} {way} 5"
    if re.fullmatch(_LOT, tail.removeprefix("by ")):
        return f"{what} {way} 25"
    if tail in ("", "more", "again"):
        return f"{what} {way} 10"
    how, _, said = tail.partition(" ")
    n = percent(said if how in ("by", "to", "at") else tail)
    if n is None:
        return None
    if how in ("to", "at") or (how != "by" and number(tail.removesuffix(" percent")) is None):
        return f"{what} set {n}"  # "up to 60", "up max"
    return f"{what} {way} {n}" if n else None


_PC = rf"{_MY}(?:computer|pc|laptop|machine|system|notebook|workstation|device)"
_TRACK = rf"{_MY}(?:music|song|track|video|audio|playback|movie|film|podcast|episode|show|player|media)"
_ONE_TRACK = r"(?:song|track|video|episode|tune)"
_WINDOW = rf"(?:{_MY}(?:current |active )?(?:window|app|application|program))"
_THIS = rf"(?: (?:{_WINDOW}|it|this|that))?"
_MUTED = rf"(?: (?:it|this|that|everything|all(?: sounds?)?|{_VOLUME}|{_PC}|{_MY}(?:music|video)))?"
_SHOT = r"(?:screen ?shot|screen ?capture|screen ?grab)"
_OF_SCREEN = (
    r"(?: of (?:it|this|that|(?:(?:the|my|this) )?(?:(?:entire|whole|full) )?(?:screen|desktop|display|page)))?"
)
_ALL_WINDOWS = r"(?:everything|all|all (?:of )?(?:(?:the|my|these) )?(?:open )?(?:windows|apps|programs))"
_OUT = r"(?:(?:sign|log)(?: me)? (?:out|off)|logout|logoff|signout)"
_HAVE = r"(?:do i|have i|is there|is|i)"

_PLAIN: list[tuple[re.Pattern[str], str]] = [
    (re.compile(f"(?:{pattern})$"), line)
    for pattern, line in (
        (rf"mute{_MUTED}|(?:turn|switch) off {_VOLUME}|(?:turn|switch) {_VOLUME} off|{_VOLUME} off", "mute on"),
        (rf"silence (?:{_PC}|{_VOLUME})", "mute on"),
        (rf"un ?mute{_MUTED}|(?:turn|switch)(?: back)? on {_VOLUME}", "mute off"),
        (rf"(?:turn|switch) {_VOLUME}(?: back)? on|{_VOLUME}(?: back)? on", "mute off"),
        (
            rf"(?:(?:play|go to|skip to|switch to) )?(?:the )?next {_ONE_TRACK}|(?:play|skip to) the next one",
            "media next",
        ),
        (rf"(?:skip|change)(?: (?:this|the|that|current))? (?:{_ONE_TRACK}|one)", "media next"),
        (
            rf"(?:(?:play|go(?: back)? to|back to|skip back to) )?(?:the )?(?:previous|last|prior) {_ONE_TRACK}"
            rf"|(?:go )?back (?:a|one) {_ONE_TRACK}",
            "media previous",
        ),
        (rf"stop (?:playing(?: {_TRACK})?|{_TRACK})|turn off {_MY}(?:music|radio)", "media stop"),
        (
            rf"(?:play|pause|resume|un ?pause)(?: (?:{_TRACK}|it|this|that|playing|playback))?|play ?pause"
            rf"|(?:continue|start|keep) (?:playing(?: {_TRACK})?|{_TRACK})|(?:press|hit) (?:play|pause)",
            "media play",
        ),
        (rf"(?:minimi[sz]e|hide) {_ALL_WINDOWS}", "desktop"),
        (r"(?:show|go to|go back to|see|view|reveal|back to)(?: me)? (?:the |my )?desktop", "desktop"),
        (rf"minimi[sz]e{_THIS}|hide {_WINDOW}", "window minimize"),
        (rf"maximi[sz]e{_THIS}", "window maximize"),
        (rf"restore {_WINDOW}|un ?maximi[sz]e{_THIS}|restore down", "window restore"),
        (rf"(?:close|quit|exit) {_WINDOW}", "window close"),
        (
            r"(?:switch|change|swap) (?:the )?(?:windows?|apps?)|alt tab"
            r"|(?:(?:go|switch|change|move)(?: back)? to )?(?:the |my )?(?:next|other|previous|last) (?:window|app)",
            "window next",
        ),
        (
            rf"(?:(?:take|grab|get|make|capture|do|snap|save)(?: me)? (?:an? |another |one )?(?:quick )?)?(?:{_SHOT} of {_WINDOW}"
            rf"|window {_SHOT})|capture {_WINDOW}|take an? (?:picture|photo) of {_WINDOW}",
            "window screenshot",
        ),
        (
            rf"(?:(?:take|grab|get|make|capture|do|snap|save)(?: me)? (?:an? |another |one )?(?:quick )?)?{_SHOT}{_OF_SCREEN}"
            rf"|{_SHOT} (?:it|this|that|{_SCREEN})|capture {_SCREEN}|take an? (?:picture|photo) of {_SCREEN}"
            r"|(?:(?:press|hit) )?print screen",
            "screenshot",
        ),
        (rf"lock(?: (?:{_PC}|{_SCREEN}|{_MY}desktop|windows))?|lock {_PC} down", "lock"),
        (rf"(?:put|send) (?:{_PC}|it|windows) to sleep|go to sleep|sleep(?: (?:{_PC}|mode))?|suspend {_PC}", "sleep"),
        (rf"(?:restart|reboot)(?: (?:{_PC}|windows))?|do a (?:restart|reboot)", "restart"),
        (
            rf"shut ?down(?: (?:{_PC}|windows))?|shut (?:{_PC}|windows) down|power (?:off|down)(?: {_PC})?"
            rf"|(?:turn|switch) off {_PC}|(?:turn|switch) {_PC} off",
            "shutdown",
        ),
        (rf"{_OUT}(?: of)? (?:{_PC}|windows|my windows account)", "signout"),
        (
            rf"(?:(?:what(?:'?s| is)|how(?:'?s| is)|check|show(?: me)?|tell me|get) )?{_MY}(?:(?:laptop|computer|pc) )?battery"
            r"(?: (?:level|status|percentage|percent|life|charge|health|left|remaining|at|doing|like))*"
            rf"|how much (?:battery|charge|power)(?: life)? (?:{_HAVE}(?: have| got)?(?: left| remaining)?|left|remaining)"
            rf"|(?:is {_PC}|am i|is {_MY}battery) (?:charging|plugged in)",
            "battery",
        ),
    )
]
_SNAP = re.compile(
    rf"(?:(?:snap|dock|tile)(?: (?:{_WINDOW}|it|this|that))?|(?:move|put|send|pin|push) {_WINDOW}|window)"
    r"(?: (?:to|on|onto))?(?: the)? (left|right)(?: (?:side|half|edge))?(?: of (?:the |my )?screen)?$"
)
# In a call these mean the microphone or the meeting, not the computer.
_MEETINGS = re.compile(r"\b(?:zoom|teams|webex|skype|discord|meet|facetime|slack)\b", re.I)
_BARE_MUTE = re.compile(r"(?:un ?)?mute(?: (?:it|this|that))?$")


# "Set the volume to thirty" is also heard as "two thirty", and that is
# written "230" or "two hundred thirty".
_TWO = re.compile(
    r"^(?P<what>(?:(?:set|put|change|make|adjust|turn|bring|get|keep) .*)?\b(?:volume|brightness))"
    r" (?:two hundred(?: and)? |two |2 ?)(?P<level>\d{1,2}|[a-z]+(?:[ -][a-z]+)?)(?P<rest>%| percent)?$"
)


def _system(t: str, here: Here) -> str | None:
    """What follows `system` for the phrase, or None."""
    if (two := _TWO.match(t)) and percent(two["level"]) is not None:
        t = f"{two['what']} to {two['level']}"
    if _BARE_MUTE.match(t) and here.app and _MEETINGS.search(here.app):
        return None
    for what, forms in _LEVELS.items():
        for form in forms:
            if m := form.match(t):
                if m.groupdict().get("way") in _VAGUE and "screen" not in t and "display" not in t:
                    return None
                return _level(what, m)
    for pattern, line in _PLAIN:
        if pattern.match(t):
            return line
    if m := _SNAP.match(t):
        return f"window {m[1]}"
    # "log out" on a web page is the site's, so there only with "of Windows".
    if re.fullmatch(_OUT, t) and not is_browser(here.app):
        return "signout"
    if here.app and re.fullmatch(rf"(?:close|quit|exit) (?:the )?{re.escape(here.app.lower())}", t):
        return "window close"
    return None


_TIME = re.compile(
    r"(?:(?:what(?:'?s| is)|tell me|check|show me|give me) )?(?:the )?(?:current |exact )?time(?: is it| it is)?"
    r"|what time (?:is it|it is|do you have)|do you (?:know|have) (?:what time it is|the time)$"
)
_DATE = re.compile(
    r"(?:what(?:'?s| is)|tell me|check|give me) (?:the )?(?:(?:day|date)(?: is)?(?: it)?(?: today)?|today'?s? (?:day|date))"
    r"|what (?:day|date)(?: of the (?:week|month))? (?:is it|is today|it is)(?: today)?|what(?:'?s| is) today"
    r"|(?:today'?s|the|current) date|date today"
)


def _clock(t: str) -> str | None:
    if t != "time" and _TIME.fullmatch(t):
        return "time"
    return "date" if _DATE.fullmatch(t) else None


_SET = r"(?:(?:set|start|create|make|begin|give\s+me|put|run|add)(?:\s+up)?\s+)?(?:me\s+)?(?:(?:an?|the|another|my)\s+)?(?:new\s+)?"
_TIMER_FOR = re.compile(rf"{_SET}(?:countdown\s+)?(?:timer|countdown)\s+(?:(?:for|of|to)\s+)?(.+)$", re.I)
_LONG_TIMER = re.compile(rf"{_SET}(.+?)[\s-]+(?:countdown\s+)?timer(?:\s+(.+))?$", re.I)
_REMIND = re.compile(
    r"(?:(remind|alert|notify|ping)\s+me|(wake)\s+me(?:\s+up)?|(?:set|give|create|add)\s+(?:me\s+)?(?:a|another)\s+(reminder))\b\s*(.*)$",
    re.I,
)
_IN_REMIND = re.compile(r"in\s+(.+?),?\s+(?:remind|alert|notify)\s+me\s*(.*)$", re.I)
_LABEL = re.compile(r"(?:,\s*)?(?:for|to|about|that|called|named|labell?ed|saying|of)\s+(.+)$", re.I)
_NO_TIMER = re.compile(
    r"(?:cancel|stop|clear|delete|remove|kill|turn off|end|dismiss|forget)(?: (?:the|my|all|that|this|all the|all my))?"
    r"(?: \S+ (?:minute|hour|second))? (?:timers?|reminders?|countdown)$"
)


def _timer(s: str) -> Intent | None:
    """Timers and reminders after a length of time; the words after "to" or
    "for" are the label."""
    s = s.rstrip(" .!?")
    if _NO_TIMER.match(tight(s)):
        return Intent("system", text="timer cancel")
    rest, label = None, ""
    if m := _TIMER_FOR.match(s):
        rest = m[1]
    elif m := _LONG_TIMER.match(s):
        rest = f"{m[1]} {m[2] or ''}"
    elif m := _IN_REMIND.match(s):
        rest, label = f"{m[1]} {m[2]}", "Reminder"
    elif m := _REMIND.match(s):
        label = "Wake up" if m[2] else "Reminder"
        rest = m[4]
        if before := trailing_duration(" " + rest):  # "to call Sam in ten minutes"
            return _start_timer(before[1], before[0].strip(), label)
        rest = re.sub(r"^(?:in|for|after)\s+", "", rest, flags=re.I)
    if rest is None:
        return None
    if (found := leading_duration(rest)) is None:
        # "a timer for five" is five minutes.
        n = number(rest) if not label else None
        return _start_timer(int(n * 60), "", "") if n and n <= 180 else None
    return _start_timer(found[0], found[1], label)


def _start_timer(seconds: int, after: str, label: str) -> Intent | None:
    after = re.sub(r"^(?:from now|time)\b\s*", "", after.strip(), flags=re.I)
    if after:
        m = _LABEL.match(after)
        if m is None:
            return None
        label = m[1].strip(" .!?\"'“”")
        label = label[:1].upper() + label[1:]
    if seconds > MAX_TIMER_S:
        return Intent("sorry", text="A timer can run for 24 hours at most.")
    if len(label) > MAX_TIMER_LABEL:
        label = label[: MAX_TIMER_LABEL - 1].rsplit(" ", 1)[0] + "…"
    return Intent("system", text=f"timer {seconds}" + (f" {quote(label)}" if label.isprintable() and label else ""))


# ------------------------------------------------------------------------- keys

_PICKED = r"(?: (?:it|this|that|these|the selection|selection|(?:the |this )?(?:selected )?text))?"
_FILE = r"(?:(?:the|this|my) )?(?:file|document|doc|page)"
_OF_PAGE = r"(?: of (?:the |this )?(?:page|document|file|list))?"
_KEYS = {
    name: re.compile(f"(?:{pattern})$")
    for name, pattern in {
        "copy": rf"copy{_PICKED}",
        "paste": r"paste(?: (?:it|this|that|here|it here|the text|text))?",
        "cut": rf"cut{_PICKED}",
        "select_all": r"(?:select|highlight) (?:all|everything)(?: (?:of )?the text| text)?",
        "save": rf"save(?: (?:it|this|that|(?:my |the )?changes|my work|{_FILE}))?",
        "redo": r"redo(?: (?:it|this|that))?",
        "print": rf"print(?: (?:it|this|that|{_FILE}))?",
        "new_window": r"(?:(?:open|create|make) )?(?:a |another )?new window|open another window",
        "full_screen": (
            r"(?:(?:go|go to|enter|exit|leave|close|quit|toggle|turn on|turn off|make it|make this|switch to) )?full ?screen(?: mode)?"
        ),
        "zoom_reset": (
            r"(?:reset|restore) (?:the )?zoom|zoom reset|(?:set (?:the )?)?zoom (?:to )?100 percent"
            r"|(?:actual|normal|original|default) (?:size|zoom)"
        ),
        "top": rf"(?:scroll|go|jump|move)(?: all the way)?(?: back)?(?: up)? to (?:the )?(?:very )?top{_OF_PAGE}|scroll all the way up",
        "bottom": (
            rf"(?:scroll|go|jump|move)(?: all the way)?(?: down)? to (?:the )?(?:very )?(?:bottom|end){_OF_PAGE}"
            r"|scroll all the way down"
        ),
        "new_document": r"(?:(?:open|create|make|start) )?(?:a |another )?new (?:document|doc|file|note)",
        "new_folder": r"(?:(?:create|make|add) )?(?:a |another )?new folder|(?:create|make) (?:a|another) folder",
        "refresh": r"refresh(?: (?:this|the) (?:folder|window|page))?",
        "close_tab": r"close (?:(?:the|this|my) )?(?:current )?tab",
        "reopen_tab": (
            r"(?:re ?open|restore|bring back)(?: (?:the|my|that))?(?: (?:last|previous|recently))?(?: closed)? tab|undo close tab"
        ),
        "address_bar": r"(?:go to|focus(?: on)?|select|click(?: on)?) (?:the )?(?:address|url|search) bar",
        "private_window": r"(?:(?:open|start) )?(?:an? )?(?:new )?(?:incognito|private|inprivate)(?: window| tab| mode)?",
        "bookmark": r"bookmark (?:it|this|(?:this|the) (?:page|site))",
        "history": r"(?:open|show)(?: me)? (?:(?:the|my) )?(?:browser |browsing )?history",
    }.items()
}
_PC_KEYS = {
    "copy": "control+c",
    "paste": "control+v",
    "cut": "control+x",
    "select_all": "control+a",
    "save": "control+s",
    "redo": "control+y",
    "print": "control+p",
    "new_window": "control+n",
    "full_screen": "f11",
    "zoom_reset": "control+0",
    "top": "control+home",
    "bottom": "control+end",
    "new_document": "control+n",
    "new_folder": "control+shift+n",
    "refresh": "f5",
    "close_tab": "control+w",
    "reopen_tab": "control+shift+t",
    "address_bar": "control+l",
    "private_window": "control+shift+n",
    "bookmark": "control+d",
    "history": "control+h",
}
_MAC_KEYS = {
    "redo": "cmd+shift+z",
    "full_screen": "control+cmd+f",
    "top": "cmd+up",
    "bottom": "cmd+down",
    "refresh": "cmd+r",
    "history": "cmd+y",
}
# In another app these keys do something else, or nothing.
_IN_BROWSERS = frozenset("close_tab reopen_tab address_bar private_window bookmark history".split())
_FOLDERS = re.compile(r"(?:file|windows) explorer|finder|files", re.I)
_NTH = {w: n for n, w in enumerate("first second third fourth fifth sixth seventh eighth".split(), 1)}
_TAB_N = re.compile(
    rf"(?:(?:go|switch|jump) to )?(?:the )?(?:tab (?:number )?(?P<n>{NUMBER})|(?P<nth>{'|'.join(_NTH)}|last) tab)$"
)


def _keys(t: str, here: Here) -> Intent | None:
    mac = resolve_platform(here.platform) == "macos"
    browser = is_browser(here.app)
    folders = bool(here.app and _FOLDERS.fullmatch(here.app.strip()))
    for name, pattern in _KEYS.items():
        if not pattern.match(t):
            continue
        if (name in _IN_BROWSERS and not browser) or (name in ("new_folder", "refresh") and not folders):
            break
        if name == "new_document" and browser:
            break
        chord = _MAC_KEYS.get(name, _PC_KEYS[name].replace("control", "cmd")) if mac else _PC_KEYS[name]
        if name == "redo" and here.platform == "linux":
            chord = "control+shift+z"
        if name == "private_window" and "firefox" in (here.app or "").lower():
            chord = chord.replace("+n", "+p")
        return Intent("press", keys=tuple(chord.split("+")))
    if browser and (m := _TAB_N.match(t)):
        n = 9 if m["nth"] == "last" else _NTH.get(m["nth"] or "") or int(number(m["n"]) or 0)
        # ctrl+9 is the last tab, whatever its number.
        if 1 <= n <= 8 or m["nth"] == "last":
            return Intent("press", keys=("cmd" if mac else "control", str(n)))
        return None
    return _press(t, here, mac)


_PRESS = re.compile(
    rf"(press|hit|tap|push)(?: on)?(?: the)? (.+?)(?: (?:keys?|button))?(?: (once|twice|thrice|{NUMBER} times))?$"
)
# Keys as people say them, for parse_combo.
_SAID_KEYS = (
    (re.compile(r"\bpage (up|down)\b"), r"page\1"),
    (re.compile(r"\b(?:arrow (up|down|left|right)|(up|down|left|right) arrow)\b"), r"\1\2"),
    (re.compile(r"\bspace ?bar\b"), "space"),
    (re.compile(r"\bback space\b"), "backspace"),
    (re.compile(r"\bcaps ?lock\b"), "capslock"),
    (re.compile(r"\bwindows?(?: key)?\b"), "win"),
    (re.compile(r"\b(?:f|function) (\d{1,2})\b"), r"f\1"),
    (re.compile(r"\s+(?:and|plus)\s+|\+"), " "),
)
# Shortcuts of Windows itself never reach an app in Background mode; the
# client has a command for what they do.
_WINDOWS_CHORDS = {
    frozenset({"cmd", "d"}): "desktop",
    frozenset({"cmd", "m"}): "desktop",
    frozenset({"cmd", "l"}): "lock",
    frozenset({"cmd", "up"}): "window maximize",
    frozenset({"cmd", "down"}): "window minimize",
    frozenset({"cmd", "left"}): "window left",
    frozenset({"cmd", "right"}): "window right",
    frozenset({"cmd", "shift", "s"}): "screenshot",
    frozenset({"option", "tab"}): "window next",
    frozenset({"option", "f4"}): "window close",
}
_WINDOWS_APPS = {
    frozenset({"cmd", "e"}): "File Explorer",
    frozenset({"cmd", "i"}): "Settings",
    frozenset({"control", "shift", "escape"}): "Task Manager",
}


def _press(t: str, here: Here, mac: bool) -> Intent | None:
    m = _PRESS.match(t)
    if m is None:
        return None
    said = m[2]
    for pattern, name in _SAID_KEYS:
        said = pattern.sub(name, said)
    words = said.split()
    keys = parse_combo("+".join(words)) if 0 < len(words) <= 5 else None
    if keys is None or (m[1] != "press" and all(len(k) == 1 for k in keys)):
        return None  # "hit 5" and "tap a" are no keys people name that way
    times = {"once": 1, "twice": 2, "thrice": 3}.get(m[3] or "once") or int(number(m[3].removesuffix(" times")) or 0)
    if not 1 <= times <= MAX_PRESSES:
        return None
    chord = frozenset(keys)
    if chord == {"control", "option", "forwarddelete"} and resolve_platform(here.platform) == "windows":
        return Intent("sorry", text="Windows takes Ctrl+Alt+Delete only from the keyboard. Press it yourself.")
    if not mac and times == 1:
        if "system" in here.can and (line := _WINDOWS_CHORDS.get(chord)):
            return Intent("system", text=line)
        if "open" in here.can and (app := _WINDOWS_APPS.get(chord)):
            return Intent("open", text=app)
    return Intent("press", keys=tuple(keys), count=times)


# "write" mostly asks for something to be written, so only plain words in
# quotes or a few that cannot be a subject are typed as they are.
_WRITE = re.compile(r"write\s+(.+)$", re.I | re.S)
_SUBJECTS = re.compile(
    r"\b(?:me|us|him|her|them|back|down|out|up|it|about|something|anything|poems?|e-?mails?|letters?|essays?|stor(?:y|ies)"
    r"|haikus?|songs?|lyrics|code|scripts?|programs?|functions?|ideas?|lists?|notes?|summar(?:y|ies)|repl(?:y|ies)|messages?"
    r"|paragraphs?|sentences?|reports?|articles?|posts?|tweets?|captions?|python|javascript|html|sql)\b",
    re.I,
)


def _write(s: str) -> Intent | None:
    m = _WRITE.match(s)
    if m is None or (instant._quoted(m[1]) is None and (_SUBJECTS.search(m[1]) or len(m[1].split()) > 6)):
        return None
    return instant.match("type " + m[1])


# --------------------------------------------------------- web searches and maps

_WEB = re.compile(r"(?:on\s+)?(?:the\s+)?(?:web|internet|net)|online", re.I)
_COUNTED = re.compile(r"(?:the\s+)?(?:first|second|third|fourth|fifth|last|next|previous|top|same)\b", re.I)
# Words that point at something on the screen: nothing to look up.
_POINTING = re.compile(r"(?:it|this|that|these|those|him|her|them|something|anything|here|at\b.*)$", re.I)
_LOCAL = re.compile(r"\b(?:on|in|inside|within|through)\s+(?:this|that|here|my|the\s+(?:current|open|same))\b", re.I)
_NEXT_COMMAND = re.compile(
    r"\b(?:and|then)\s+(?:then\s+|also\s+)?(?:open|close|click|play|type|press|hit|send|scroll|go\s+to|save|download|copy"
    r"|paste|tell\s+me|show\s+me|give\s+me|read|email|message|select|pick|choose|turn|lock|mute|take\s+a|buy|order"
    r"|summari[sz]e|translate|reply|log\s+in|sign|submit|post|share|print|switch|search|find\s+the|add\s+(?:it|the|this))\b",
    re.I,
)
# Apps with a search of their own: "search for the invoice" means in there.
_OWN_SEARCH = re.compile(
    r"\b(?:mail|outlook|thunderbird|gmail|explorer|finder|files|spotify|itunes|music|whatsapp|telegram|signal|messenger"
    r"|slack|discord|teams|notion|obsidian|onenote|evernote|keep|steam|store|photos|settings|code|studio)\b",
    re.I,
)


def _query(q: str) -> str | None:
    """What to search for, cleaned, or None when it is no plain query."""
    q = re.sub(r"\s+for\s+me$", "", q.strip(" .!?,"), flags=re.I)
    q = instant._quoted(q) or q
    if not q or len(q) > MAX_QUERY or not any(c.isalnum() for c in q) or _POINTING.match(q):
        return None
    return None if _NEXT_COMMAND.search(q) or _LOCAL.search(q) else q


def _engine(name: str) -> sites.Site | None:
    """Where to search: a site with a search page, or the web."""
    name = re.sub(r"^(?:on|in|through|using|with)\s+", "", name.strip(" ."), flags=re.I)
    if _WEB.fullmatch(name):
        return sites.site("google")
    if re.fullmatch(r"(?:the\s+)?maps?", name, re.I):
        return sites.site("google maps")
    found = sites.site(name)
    return found if found and found.search else None


def _searched(where: sites.Site | None, q: str | None) -> Intent | None:
    q = _query(q) if q else None
    if where is None or q is None or (url := sites.fill(where.search, q=q)) is None:
        return None
    return Intent("open", text=url, said=f"search {where.name} for “{q}”")


def _on(text: str) -> tuple[str, sites.Site | None] | None:
    """ "lofi beats on YouTube" -> ("lofi beats", YouTube). The site is None
    for an app or site that cannot be searched with an address."""
    m = re.match(r"(.+)\s+(?:(?:on|in|using|with)\s+(.+)|(online))$", text.rstrip(" .!?"), re.I)
    if m is None:
        return None
    where = _engine(m[2] or m[3])
    return (m[1], where) if where or sites.site(m[2]) or _name(m[2]).lower() in APPS else None


_SEARCH_FOR = re.compile(r"(?:search|look|browse|shop)(?:\s+up)?\s+for\s+(.+)$", re.I)
_SEARCH_IN = re.compile(r"(?:(?:do|run)\s+an?\s+(.+?)\s+search|(?:search|check|look)\s+(.+?))\s+for\s+(.+)$", re.I)
_LOOK_UP = re.compile(r"(?:look|search)\s+up\s+(.+)$|look\s+(.+?)\s+up(\s+(?:on\s+.+|online))?$", re.I)
_GOOGLE = re.compile(r"google\s+(?:for\s+|up\s+)?(.+)$", re.I)
_FIND_ON = re.compile(r"(?:find|play|watch|get|put\s+on|show\s+me|search)\s+(.+)$", re.I)
_SITE_SEARCH = re.compile(r"(.+?)\s+search\s+(?:for\s+)?(.+)$", re.I)
_PICTURES = re.compile(
    r"(?:search|look|find|show\s+me|get\s+me|look\s+up)(?:\s+for)?(?:\s+some)?\s+(?:images|pictures|photos|pics)\s+of\s+"
    r"(?!(?:my|our|me|us)\b)(.+)$",
    re.I,
)
_SEARCH_BARE = re.compile(
    r"search\s+(?!(?:this|that|these|those|my|our|the|in|on|within|through|inside|for|up|here|all|every|it|each)\b)(.+)$",
    re.I,
)
_ROUTE = re.compile(
    r"(?:(?:get|give|show|find)\s+)?(?:me\s+)?(?:the\s+)?(?:driving\s+|walking\s+)?(?:directions?|route)\s+"
    r"(?:from\s+(?P<a>.+?)\s+to\s+(?P<b>.+)|to\s+(?P<to>.+?)(?:\s+from\s+(?P<start>.+))?)$",
    re.I,
)
_WHEN = r"(?:today|tomorrow|tonight|(?:for )?(?:this|the) week(?:end)?|next week|on (?:mon|tues|wednes|thurs|fri|satur|sun)day)"
_WEATHER = re.compile(
    r"(?:(?:what(?:'?s| is| will)|how(?:'?s| is| will)|show me|check|tell me|get|give me) )?(?:the )?(?:current |local )?weather"
    rf"(?: (?:forecast|report|like|going to be|be|be like))*(?: (?P<w1>{_WHEN}))?(?: (?:in|for|at|near) (?P<place>.+?))?(?: (?P<w2>{_WHEN}))?"
    rf"|(?P<rain>(?:will it|is it going to) (?:rain|snow)(?: {_WHEN})?(?: in .+?)?(?: {_WHEN})?)$"
)


def _search(s: str, here: Here) -> Intent | None:
    s = s.rstrip(" .!?")
    if m := _ROUTE.match(s):
        to, start = _query(m["b"] or m["to"]), m["a"] or m["start"] or ""
        url = sites.directions(to, start.strip()) if to and (not start or _query(start)) else None
        return Intent("open", text=url, said=f"open directions to “{to}”") if url else None
    if (m := _WEATHER.fullmatch(tight(s))) and (m["place"] is None or _query(m["place"])):
        q = m["rain"] or " ".join(w for w in ("weather", m["place"], m["w1"] or m["w2"]) if w)
        where = f" in {m['place'].title()}" if m["place"] else ""
        url = sites.fill("https://www.google.com/search?q={q}", q=q)
        return Intent("open", text=url, said=f"open the weather{where}") if url else None
    if m := _PICTURES.match(s):
        found = _on(m[1]) or (m[1], sites.site("google images"))
        return _searched(found[1], found[0])
    if m := _SEARCH_FOR.match(s):
        if found := _on(m[1]):
            return _searched(found[1], found[0])
        return _searched(_here_search(here), m[1])
    if m := _SEARCH_IN.match(s):
        return _searched(_engine(m[1] or m[2]), m[3])
    if m := _LOOK_UP.match(s):
        text = m[1] or f"{m[2]}{m[3] or ''}"
        found = _on(text)
        return _searched(found[1], found[0]) if found else _searched(sites.site("google"), text)
    if (m := _GOOGLE.match(s)) and not sites.site(s) and _name(s).lower() not in APPS:
        return _searched(sites.site("google"), m[1])
    if (m := _FIND_ON.match(s)) and (found := _on(m[1])):
        return None if _COUNTED.match(m[1]) else _searched(found[1], found[0])
    if (m := _SITE_SEARCH.match(s)) and (where := _engine(m[1])):
        return _searched(where, m[2])
    if m := _SEARCH_BARE.match(s):
        return _searched(_here_search(here), m[1])
    return None


_LOOKS_IT_UP = re.compile(
    r"(?:(?:google|search|search for|look up|check|find) (?:it|that|this)(?: up)?|look (?:it|that|this) up|(?:search|check|ask|try) (?:on )?(?:the )?"
    r"(?:web|internet|google)(?: for (?:it|that|this))?)(?: (?:on|in|with) (?:the )?(?:web|internet|google|net)| online)?"
)


def looks_it_up(text: str) -> bool:
    """ "Google it", "look that up": the question before, on the web."""
    return bool(_LOOKS_IT_UP.fullmatch(tight(text)))


def look_up(what: str) -> Intent | None:
    """A web search for `what`, as it is."""
    what = " ".join(what.split()).strip(" .!")
    url = sites.fill(sites.site("google").search, q=what[:MAX_QUERY]) if what else None
    return Intent("open", text=url, said=f"search the web for “{what[:60]}”") if url else None


def _here_search(here: Here) -> sites.Site | None:
    """Where a bare "search for X" looks: the site just opened, else the web;
    None in an app that has a search of its own."""
    if here.site:
        return here.site if here.site.search else None
    if here.opened or (here.app and not is_browser(here.app) and _OWN_SEARCH.search(here.app)):
        return None
    return sites.site("google")


# ----------------------------------------------------------------- apps and places

# Names nobody uses for anything else. Others are opened after "open" and
# "launch" too, and tried first after "start" and "switch to".
APPS = frozenset(
    """notepad|notepad++|note pad|calculator|calc|paint|ms paint|paint 3d|wordpad|microsoft word|ms word|excel
    |microsoft excel|ms excel|powerpoint|power point|microsoft powerpoint|outlook|onenote|one note|microsoft teams|teams
    |chrome|google chrome|edge|microsoft edge|firefox|mozilla firefox|brave|opera|vivaldi|safari|browser|web browser
    |file explorer|windows explorer|explorer|task manager|control panel|device manager|command prompt|cmd|powershell
    |power shell|terminal|windows terminal|snipping tool|snip and sketch|alarms and clock|movies and tv|microsoft store
    |vs code|vscode|visual studio code|visual studio|spotify|vlc|vlc media player|zoom|skype|slack|discord|telegram
    |whatsapp|signal|steam|epic games|obs|obs studio|photoshop|illustrator|premiere pro|lightroom|blender|unity|figma
    |notion|obsidian|itunes|media player|windows media player|xbox|acrobat|adobe acrobat|adobe reader|7 zip|7zip|winrar
    |pycharm|intellij|android studio|eclipse|sublime text|postman|docker|docker desktop|git bash|github desktop|onedrive
    |dropbox|claude|chatgpt|cursor|audacity|gimp|inkscape|libreoffice|thunderbird|evernote|capcut|davinci resolve
    |geforce experience|razer synapse|anydesk|teamviewer|putty|filezilla|qbittorrent|utorrent""".replace("\n", "")
    .replace("    ", "")
    .split("|")
)
PLACES = frozenset(
    "downloads|documents|pictures|videos|recycle bin|trash|this pc|my computer|this computer|desktop folder|music folder"
    "|home folder".split("|")
)
_OPEN = re.compile(r"(?:open(?:\s+up)?|launch|fire\s+up)\s+(.+)$", re.I)
# Said of a name these open it; "go to" and "show me" only for names known here.
_TRY = re.compile(r"(?:start(?:\s+up)?|switch(?:\s+over)?\s+to|bring\s+up|pull\s+up)\s+(.+)$", re.I)
_GO = re.compile(
    r"(?:go\s+to|take\s+me\s+to|navigate\s+to|visit|head\s+to|show\s+me|load|run|browse\s+to)\s+(.+)$", re.I
)
_FIRST = re.compile(
    r"(?:first|second|third|fourth|fifth|last|next|previous|latest|recent|newest|other|another|top|bottom|new|this|that|these"
    r"|those|more|all|same|selected|current|attached|following|every|each|any)\b",
    re.I,
)
_PART = re.compile(
    r"\b(?:links?|results?|buttons?|menu|attachments?|dropdown|sidebar|popup|dialog|door|doors)\b"
    r"|\S\s+(?:tab|message|e-?mail|video|image|picture|article|post|page|document|file|chat|conversation|thread|item|option"
    r"|section|window|one)$",
    re.I,
)
_NOT_STARTED = re.compile(
    r"\b(?:over|again|up|off|on|out|here|there|now|later|recording|typing|listening|working|playing|reading|writing|talking"
    r"|dictat\w+|streaming|sharing|downloading|uploading|scanning|counting|mode|view|games?|meetings?|calls?|timers?|stopwatch"
    r"|downloads?|uploads?|slides?|slideshow|presentation|page|screens?|monitors?|lines?|step|level|chapter|videos?|songs?"
    r"|music|user|account|profile|language|layout|class|test|exam|day|cars?|engine|fire|chat|work|everything|pc|laptop"
    r"|english|hindi|spanish|french|german|settings|mail|email|calendar|photos|files|maps|clock|camera|contacts|notes|home"
    r"|inbox|search|process|service|server|computer)\b",
    re.I,
)
# "open notepad type hello": the next command, not the name.
_SAID_AFTER = re.compile(r"\S\s+(?:type|write|search|press|click|close|play|then)\b", re.I)
_DRIVE = re.compile(r"[a-z]:(?:[\\/][^<>\"|?*]*)?$", re.I)


def _name(text: str) -> str:
    """The name in "the Notepad app", as it was said."""
    s = re.sub(r"^(?:the|my)\s+", "", text.strip(" .!?"), flags=re.I)
    return re.sub(r"\s+(?:app|application|program)$", "", s, flags=re.I)


# Parts of Windows that are ordinary words: known after "open", not alone.
_ORDINARY_NAMES = frozenset(
    "settings|camera|photos|clock|calendar|maps|store|mail|sticky notes|voice recorder|sound recorder|phone link|your phone|xbox|paint|word"
    "|clipchamp|feedback hub|media player|start menu|notification center|action center".split("|")
)


def knows(name: str) -> bool:
    """`name` is an app, a folder or a site known here."""
    return _known(name) is not None or _name(name).lower() in _ORDINARY_NAMES or "://" in name


def _known(text: str) -> Intent | None:
    """`text` when it is the name of an app, folder or site known here."""
    name = _name(text)
    if (browser := re.fullmatch(r"(chrome|brave|firefox|edge|opera|vivaldi|safari)\s+browser", name, re.I)) is not None:
        return Intent("open", text=browser[1])
    folder = re.sub(r"\s+folder$", "", name, flags=re.I)
    if name.lower() in PLACES or folder.lower() in PLACES:
        return Intent("open", text=folder)
    said = text.strip(" .!?")
    web = re.search(r"\s(?:web\s?site|site|web\s?page|home\s?page)$", said, re.I)
    found = sites.site(said) or sites.site(name)
    if found:
        # No app is called "Google", and one that only has it in its name is
        # another app.
        if web or found.name.startswith("Google"):
            return Intent("open", text=found.url, said=f"open {found.name}")
        return Intent("open", text=found.name, site=found.url)
    return Intent("open", text=name) if name.lower() in APPS else None


def _open(s: str, here: Here) -> Intent | None:
    m = _OPEN.match(s)
    how = "open" if m else ""
    if m is None and (m := _TRY.match(s)):
        how = "try"
    if m is None and (m := _GO.match(s)):
        how = "go"
    if m is None:
        # A name on its own asks for the app: "Notepad.", "YouTube".
        found = _known(s)
        return found if found and not _PLACE_WORD.match(s) else None
    rest = bare(m[1])
    quoted = instant._quoted(m[1].rstrip(" .!"))
    if url := sites.address(quoted or rest.rstrip(" !")):
        return Intent("open", text=url, said=f"open {re.sub(r'^https?://(?:www[.])?', '', url).rstrip('/')}")
    if found := _known(quoted or rest):
        return found
    # "Open Brave Brother": a name nobody has, one letter or sound beside one.
    if (
        how == "open"
        and quoted is None
        and (meant := misheard.app(re.sub(r"^(?:that|this)\s+", "", _name(rest), flags=re.I)))
    ):
        return _known(meant) or Intent("open", text=meant)
    if how == "go":
        return None
    name = re.sub(
        r"\s+(?:app|application|program|folder)$", "", re.sub(r"^(?:the|my)\s+", "", rest, flags=re.I), flags=re.I
    )
    name = (quoted or name).strip(" !").removesuffix(".").strip()
    if how == "open" and (_DRIVE.fullmatch(name) or SCHEME.match(name)):
        return Intent("open", text=name)  # an address of another kind: instant.plan says why not
    bad = (
        not name
        or len(name) > instant.MAX_OPEN_CHARS
        or len(name.split()) > 4
        or ". " in name
        or (quoted is None and _SAID_AFTER.search(name))
        or not instant._OPEN_NAME.match(name)
        or instant._ARTICLE.match(name)
        or (quoted is None and (instant._TASKY.search(name) or _FIRST.match(name) or _PART.search(name)))
        or name.lower() in {"tab", "window", "it", "up", "menu", "file", "link", "app"}
    )
    if bad:
        return None
    if how == "open":
        return Intent("open", text=name)
    return None if _NOT_STARTED.search(name) or len(name.split()) > 3 else Intent("open", text=name, maybe=True)


# Places and sites that are ordinary words: not on their own.
_PLACE_WORD = re.compile(
    r"(?:(?:the|my)\s+)?(?:documents|pictures|videos|trash|this|x|wiki|signal|unity|steam|cursor|edge|opera|brave|explorer"
    r"|eclipse|teams|zoom|slack|outlook|browser|terminal|notion|explorer|claude|gemini|messenger|safari)\b",
    re.I,
)

# ------------------------------------------------------------ several in a sentence

_THEN = re.compile(
    r"(?:\s*[,;.]\s*|\s+)(?:and\s+)?(?:then|after\s+that|afterwards)\b\s*,?\s*|\s*;\s*|(?<=[\w\"”])[.!]\s+(?=\w)", re.I
)
_AND = re.compile(r"\s*,\s*(?:and\s+|also\s+)?|\s+(?:and|&)\s+(?:also\s+)?|\s+(?=(?:type|write|press)\s+\S)", re.I)
_SITE_AND_SEARCH = re.compile(
    r"(?:open(?:\s+up)?|launch|go\s+to|visit|start|switch\s+to)\s+(?P<site>.+?)(?:\s*,\s*|\s+)(?:and\s+then\s+|and\s+|then\s+)"
    r"(?P<verb>search(?:\s+it)?(?:\s+up)?(?:\s+for)?|look(?:\s+up|\s+for)|find|play|watch)\s+(?P<q>.+)$",
    re.I,
)
_FREE = re.compile(r"(?:type|write|search|look|google|remind|find)\b", re.I)


def _whole(s: str, here: Here) -> tuple[Intent, ...] | None:
    """The request as one command, or as a few words that are one: "open
    YouTube and search for lofi", "open Notepad and Calculator"."""
    if one := _one(s, here):
        return (one,)
    if "open" not in here.can:
        return None
    if (m := _SITE_AND_SEARCH.match(s)) and (where := _engine(m["site"])):
        watched = m["verb"].lower() in ("find", "play", "watch")
        if watched and (where.name not in ("YouTube", "Netflix") or _COUNTED.match(m["q"])):
            return None
        if one := _searched(where, m["q"]):
            return (one,)
    if m := _OPEN.match(s.rstrip(" .!?")):
        named = [_known(part) for part in _AND.split(m[1])]
        if 1 < len(named) <= MAX_STEPS and all(named):
            return tuple(n for n in named if n)
    return None


def _after(step: Intent, here: Here) -> Here:
    """What the next part of the sentence finds: the app just opened."""
    if step.kind != "open":
        return here
    name = step.text.lower()
    browser = bool(step.said or (step.site and name not in APPS)) or is_browser(name) or name.endswith("browser")
    return replace(
        here, app="chrome" if browser else step.text, opened=not browser, site=sites.opened(step.site or step.text)
    )


def _several(s: str, here: Here) -> tuple[Intent, ...] | None:
    """The request split into commands, or None when any part is not one."""
    steps: tuple[Intent, ...] = ()
    parts = [p for p in _THEN.split(s) if p.strip()]
    for part in parts:
        part = wording(part)
        more = (_whole(part, here) if len(parts) > 1 else None) or _split(part, here)
        if more is None:
            return None
        steps += more
        for step in more:
            here = _after(step, here)
    return steps if 1 < len(steps) <= MAX_STEPS else None


def _split(s: str, here: Here) -> tuple[Intent, ...] | None:
    """Split at "and" and commas. A part as long as it can be comes first, so
    "search for salt and pepper, and lock the computer" is two commands."""
    cuts = [(m.start(), m.end()) for m in _AND.finditer(s)]
    if not cuts or len(cuts) > 8:
        return None
    for start, end in reversed(cuts):
        head, tail = s[:start], s[end:]
        if not head.strip() or not tail.strip() or (first := _whole(head, here)) is None:
            continue
        # After words to type or look up, one more word may belong to them.
        if len(tail.split()) == 1 and _FREE.match(head):
            return None
        then = here
        for step in first:
            then = _after(step, then)
        rest = _whole(wording(tail), then) or _split(wording(tail), then)
        if rest is not None:
            return first + rest
    return None
