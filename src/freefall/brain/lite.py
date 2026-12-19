"""What a small model that runs on this computer is asked, and how its answer
is read.

The full planner (prompt.py, loop.py) reads about 2,000 tokens and a
screenshot in every turn. A model of one billion parameters on a laptop
processor reads 30 to 60 tokens a second and sees no pictures, so one turn
would take a minute, and it would get the command grammar wrong. So it is
asked only for what it is good at, in a few words each time:

- `planning`   a request: the steps in plain words ("open Notepad", "click
               Save"). The brain finds what they name on the screen and does
               them (server/steps.py),
- `answering`  a question: the answer,
- `writing`    a text to be typed into an app, and `mail`, a draft.

A plan is asked for only when the request tells to do something (`acts`): a
small model makes steps of "good morning", too. A remark gets a reply.

Everything else it never sees: instant commands, jobs with known steps, sums,
days, small talk and what it cannot know (phrases.py, recipes.py, sums.py,
days.py, small_talk.py, lookup.py, this_pc.py).

All of it begins with the same words, `preamble`, so the model server reads
them once and keeps them. Only the last message is new.
"""

from __future__ import annotations

import re
from collections.abc import Sequence
from itertools import takewhile

from .. import ground, phrases
from ..commands import element_name, element_role
from ..platforms import resolve_platform
from ..recipes import Step
from ..spoken import wording
from ..types import Message

MOST_STEPS = 10
NAMES = 22  # names of controls told with a request
NAME_CHARS = 36
TASK_CHARS = 500
PLAN_TOKENS = 110
ANSWER_TOKENS = 360
WRITE_TOKENS = 360

TOO_HARD = (
    "The small model on this computer could not plan that. Ask for one step at a time, "
    "or pick a larger model in Settings > Model"
)

_OS = {"macos": "Mac", "windows": "Windows", "linux": "Linux"}

_SYSTEM = """You are Freefall, a helper on the user's {os} computer. The first word of a message says what to write.

Request: the steps to do it, one per line, 1 to 6 steps, only in these forms:
open NAME          an app, a folder, a website, or a page like Display settings
click NAME         a button, link, tab or item, by the name it shows
type TEXT          the text to write
press KEY          a key, like enter or ctrl+s
search TEXT        look something up
ask QUESTION       when only the user can know something
The steps start from the app in front. Do only what was asked, and nothing that sends, buys or deletes unless it was asked.

Question: the answer in plain words, short and correct. Say so when you do not know.

Write: only the text itself, nothing before or after it."""

# Worked examples, as earlier messages. A small model copies a pattern far
# better than it follows a rule.
_EXAMPLES = (
    (
        "Request: make a folder called Trips in my documents\nIn front: none",
        "open Documents\npress ctrl+shift+n\ntype Trips\npress enter",
    ),
    (
        "Request: find a blue backpack here\nIn front: Amazon - Google Chrome\nOn screen: Search Amazon, Cart, Deals",
        "click Search Amazon\ntype blue backpack\npress enter",
    ),
    (
        "Question: why is the sky blue?",
        "Air scatters blue light much more than red, so blue light reaches your eyes from every part of the sky.",
    ),
    (
        "Write: a thank you note to Sam for the flowers",
        "Dear Sam,\n\nThank you so much for the beautiful flowers. They made my day.\n\nWarm wishes",
    ),
    ("Request: turn on night light\nIn front: Google Chrome", "open Display settings\nclick Night light"),
)


def system_prompt(platform: str | None = None) -> str:
    return _SYSTEM.format(os=_OS[resolve_platform(platform)])


def preamble(platform: str | None = None) -> list[Message]:
    """What every request starts with, the same letters each time."""
    out = [Message("system", system_prompt(platform))]
    for asked, replied in _EXAMPLES:
        out += [Message("user", asked), Message("assistant", replied)]
    return out


def warm(platform: str | None = None) -> list[Message]:
    """A request that makes the server read and keep the part that stays. Its
    last message is about as long as one batch: a model with a running state
    (LFM, Granite H, Mamba) can only go back to a place the server saved, and
    it saves one a batch before the end."""
    return [*preamble(platform), Message("user", "Request: " + "open the folder " * 14)]


def _ask(text: str, platform: str | None = None) -> list[Message]:
    return [*preamble(platform), Message("user", text)]


def _line(text: object, limit: int) -> str:
    s = " ".join(str(text).split())
    return s if len(s) <= limit else s[: limit - 1].rstrip() + "…"


_EVERY_WINDOW = frozenset({"minimize", "maximize", "restore", "close", "system"})


def names_on_screen(table, task: str, limit: int = NAMES) -> list[str]:
    """What the app shows, by name: what the request names first, then from
    the top of the window down. One of each."""
    if table is None:
        return []
    wanted = set(ground.key_words(task))
    ranked, seen = [], set(_EVERY_WINDOW)
    for place, el in enumerate(table.elements.values()):
        name = element_name(el)
        if len(name) < 2 or el.get("enabled") is False or element_role(el) in ground.TEXTS:
            continue
        key = ground.plain(name)
        if not key or key in seen:
            continue
        seen.add(key)
        hits = len(wanted & set(ground.key_words(name)))
        ranked.append((-3 * hits - (4 if el.get("layer") else 0), place, name))
    keep = sorted(ranked)[:limit]
    return [_line(name, NAME_CHARS) for _, _, name in sorted(keep, key=lambda k: k[1])]


# "it", "that one", "again": the request leans on the one before.
_REFERS = re.compile(
    r"\b(?:it|its|that|this|those|these|them|there|again|same|instead|too|also|one|he|she|they)\b", re.I
)


def planning(
    task: str, *, app: str | None = None, table=None, earlier: Sequence[tuple] = (), platform: str | None = None
) -> list[Message]:
    """`earlier`: (request, result, ...) of the tasks before, oldest first."""
    lines = [f"Request: {_line(task, TASK_CHARS)}"]
    lines.append(f"In front: {_line(app, 50) if app else 'none'}")
    if shown := names_on_screen(table, task):
        lines.append("On screen: " + ", ".join(shown))
    if earlier and _REFERS.search(task):
        lines.append(f"Just before: {_line(earlier[-1][0], 80)}. {_line(earlier[-1][1], 100)}")
    return _ask("\n".join(lines), platform)


_RECIPE = re.compile(r"^(?:an?\s+|the\s+)?(?:(?:\w+\s+)?recipes?\s+(?:for|of)\s+(.+)|([\w' -]{3,40}?)\s+recipe)$", re.I)
# The answer depends on the app one is in: "how do I freeze the top row here?"
_IN_APP = re.compile(r"\b(?:here|this app|this program|in this)\b|^how (?:do|can|would|should) (?:i|you|we)\b", re.I)


# About the user themself: "what should I cook tonight?"
_OF_ME = re.compile(r"\b(?:i|i'm|me|my|mine|we|us|our)\b", re.I)


def answering(
    question: str,
    earlier: Sequence[tuple] = (),
    platform: str | None = None,
    app: str | None = None,
    known: Sequence[str] = (),
) -> list[Message]:
    """`earlier`: (question, answer) pairs, oldest first. The last one is told
    as the conversation it was: "and of New Zealand?" means nothing alone.
    `known`: what the user told about themself."""
    out = preamble(platform)
    if earlier and (len(question.split()) <= 6 or _REFERS.search(question)):
        asked, said = earlier[-1][0], earlier[-1][1]
        out += [Message("user", f"Question: {_line(asked, 200)}"), Message("assistant", _line(said, 400))]
    s = question.strip()[:TASK_CHARS]
    # Said first, as a person would: after the question the model takes it
    # for something to type.
    mine = _line("; ".join(known), 240).strip(" .") + ". " if known and _OF_ME.search(question) else ""
    if is_question(s):
        asked = f"Question: {mine}{s}"
    elif m := _RECIPE.match(wording(s).strip(" .!?")):
        asked = f"Write: a simple recipe for {m[1] or m[2]}: the ingredients, then the steps"
    elif talks(s):
        # As a question of its own it is taken for something to do.
        asked = f'Question: I say to you: "{_line(s, TASK_CHARS)}". What do you say back?'
    else:
        asked = f"Question: {mine}Tell me: {s}"
    if app and _IN_APP.search(question):
        asked += f"\nIn front: {_line(app, 50)}"
    return [*out, Message("user", asked)]


def writing(what: str, platform: str | None = None) -> list[Message]:
    what = re.sub(r"^me\s+", "", what.strip(), flags=re.I)
    return _ask(f"Write: {_line(what, TASK_CHARS)}", platform)


def mail(what: str, platform: str | None = None) -> list[Message]:
    return _ask(
        f"Write: a short, friendly email {_line(what, TASK_CHARS)}. The first line is the subject, then an empty "
        "line, then the email. No address and no placeholders.",
        platform,
    )


def mail_parts(reply: str) -> tuple[str, str]:
    """(subject, body) of a written email."""
    lines = reply.strip().splitlines()
    first = lines[0] if lines else ""
    first = re.sub(r"^\W*(?:subject|betreff|asunto|objet)\W*\s*", "", first, flags=re.I).strip(' *"')
    body = "\n".join(lines[1:]).strip()
    if not body or len(first) > 90:
        return "", reply.strip()
    # "[Your Name]" in a draft is worse than no name.
    return first, re.sub(r"\s*\[[^\]\n]{2,40}\]", "", body).strip()


# ------------------------------------------------------------ what is asked

_ASKS = re.compile(
    r"^(?:(?:so|and|but|ok(?:ay)?|hey|well)[, ]+)?(?:what|what's|whats|who|who's|whos|whom|whose|when|when's|where"
    r"|where's|why|which|how|how's|is|are|was|were|am|do|does|did|has|have|had|should|would|will|can|could|may|might)\b",
    re.I,
)
# A request in the form of a question ("can you open Notepad").
_REQUEST = re.compile(r"^(?:can|could|would|will)\s+you\s+(?:please\s+|just\s+)?", re.I)
_TELLS = re.compile(
    r"^(?:tell\s+me|explain|describe|define|compare|suggest|recommend|give\s+me|list|name|teach\s+me|translate"
    r"|help\s+me\s+(?:understand|with|think)|summari[sz]e|rewrite|rephrase|correct|fix|solve|brainstorm|think\s+of"
    r"|come\s+up\s+with|imagine|pretend)\b",
    re.I,
)
# Something to write that names no place to write it in.
_WRITES = re.compile(r"^(?:write|draft|compose|make\s+up|create|generate)\b", re.I)
_THING = re.compile(
    r"\b(?:poem|story|joke|essay|paragraph|sentences?|haiku|song|limerick|summary|captions?|tweet|bio|slogan|riddle"
    r"|quote|messages?|reply|email|letter|speech|toast|list|plan|recipe|ideas?|names?|titles?|notes?|review"
    r"|description|text|itinerary|schedule|quiz)\b",
    re.I,
)
_DOES = re.compile(
    r"\b(?:open|click|press|type|scroll|close|play|launch|save|go\s+to|turn\s+(?:on|off)|switch|rename|copy|paste"
    r"|minimi[sz]e|maximi[sz]e|delete|download|install|send|enable|disable|upload|print|drag|select)\b",
    re.I,
)
_PLACE = re.compile(
    r"\b(?:in|into|on|to)\s+(?:a\s+new\s+|the\s+|my\s+|this\s+|a\s+)?(?:note\s?pad|word|excel|paint|docs?|documents?"
    r"|file|folder|page|box|field|chat|whatsapp|gmail|outlook|browser|chrome|edge|app|window|desktop|here|slack|teams"
    r"|telegram|discord|editor)\b|\bhere\b",
    re.I,
)


def is_question(task: str) -> bool:
    """The user wants words back, not something done on the computer."""
    s = " ".join(task.split())
    if m := _REQUEST.match(s):
        s = s[m.end() :]
    elif _ASKS.match(s):
        return True
    if _TELLS.match(s):
        return not (_PLACE.search(s) and _DOES.search(s))
    if _WRITES.match(s):
        return bool(_THING.search(s)) and not _PLACE.search(s)
    return s.endswith("?") and not _DOES.match(s)


# Something to do starts with one of these, or has one of `_DOES` in it.
_ACTS = re.compile(
    r"^(?:open|close|quit|exit|click|double[- ]?click|right[- ]?click|press|tap|hit|push|type|write|enter|scroll|play|pause|stop|start|launch"
    r"|run|save|go|show|find|search|look|google|turn|switch|toggle|set|change|make|create|new(?!\s+(?:york|delhi|zealand|jersey|mexico|orleans|year)\b)"
    r"|add|delete|remove|erase|rename|move|copy|cut"
    r"|paste|undo|redo|select|deselect|highlight|mark|download|upload|install|uninstall|update|upgrade|send|reply|respond|forward|tell"
    r"|message|text|e-?mail|mail|call|dial|book|order|buy|pay|reserve|print|scan|share|post|publish|check|uncheck|tick|untick|clear|empty"
    r"|clean|fill|put|take|get|fetch|bring|pick|choose|drag|drop|resize|zoom|rotate|crop|connect|disconnect|pair|join|leave|record|capture"
    r"|insert|format|bold|underline|center|align|sort|filter|merge|split|combine|export|import|extract|compress|unzip|zip|sign|log|lock"
    r"|unlock|mute|unmute|enable|disable|activate|deactivate|allow|block|unblock|follow|unfollow|like|unlike|subscribe|unsubscribe|pin"
    r"|unpin|archive|star|flag|snooze|schedule|remind|view|browse|visit|navigate|expand|collapse|refresh|reload|restart|reboot|reset"
    r"|resume|skip|sync|restore|minimi[sz]e|maximi[sz]e|hide|unhide|snap|swap|replace|edit|draw|paint|use|try|accept|reject|decline"
    r"|approve|submit|apply|finish|complete|attach|eject|increase|decrease|raise|lower|reduce|dim|brighten|adjust|configure|manage"
    r"|organi[sz]e|group|ungroup|tag)\b",
    re.I,
)
# Told, not asked: "I am bored", "my name is Anna", "it is my birthday".
_TALKS = re.compile(
    r"^(?:i|i'm|i've|i'd|i'll|im|ive|we|we're|we've|you|you're|he|she|they|it|it's|its|that|that's|this|there|there's|my|our|your|his|her|their"
    r"|today|everyone|nobody|everything|nothing|life|let's|lets)\b",
    re.I,
)


def talks(task: str) -> bool:
    """Something told, to be answered as a person would."""
    return bool(_TALKS.match(wording(task)))


def acts(task: str) -> bool:
    """The request tells to do something. Only then may a plan of a small
    model run: it turns "good morning" into "open Display settings", too."""
    s = wording(task).strip(" .!?")
    if not s or talks(s):
        return False
    return bool(_ACTS.match(s) or _DOES.search(s))


# ----------------------------------------------------- reading what it wrote

_LEAD = re.compile(r"^\s*(?:[-*•>]+\s+|(?:step\s*)?\d+\s*[.):]\s*|(?:steps?|answer|output|reply)\s*:\s*)+", re.I)
# "click Save (or press ctrl+s)": what a model adds to a step.
_NOTE = re.compile(
    r"\s*(?:\((?:or|if|e\.g|for example|optional|wait|then|to|in|on|this|it|you|the)\b[^)]*\)|//.*|\s#\s.*)\s*$", re.I
)
_VERB = re.compile(
    r"^(?P<verb>open|launch|start|go\s+to|navigate\s+to|visit|switch\s+to|click|double[- ]?click|tap|select|choose|pick"
    r"|hit|press|push|check|uncheck|toggle|expand|type|write|enter|input|search|google|look\s+up|scroll|ask|turn\s+on"
    r"|turn\s+off|switch\s+on|switch\s+off|enable|disable|activate|deactivate|set|done|finish(?:ed)?)\b\s*:?\s*"
    r"(?P<rest>.*)$",
    re.I | re.S,
)
_QUOTED = re.compile(r"^([\"'“‘`])(.*?)([\"'”’`])\s*(?P<after>.*)$", re.S)
_STOPS = re.compile(
    r"^\s*(?:alternatively|note\b|or:|question:|request:|write:|choose:|explanation|these steps|this will|i hope|let me)",
    re.I,
)
_OPENS = frozenset({"open", "launch", "start", "go to", "navigate to", "visit", "switch to"})
_ON = frozenset({"turn on", "switch on", "enable", "activate", "check"})
_OFF = frozenset({"turn off", "switch off", "disable", "deactivate", "uncheck"})
# "type hello in the document": where one writes anyway.
_SOMEWHERE = re.compile(
    r"^(?:new\s+)?(?:document|note\s?pad|word|file|page|text|note|window|app|editor|chat|it|here)$", re.I
)


# The forms of the prompt, written out instead of filled in.
_FORM = re.compile(r"^(?:open|click|type|press|search|ask)\s+(?:NAME|TEXT|KEY|QUESTION)\b")


def ended(line: str) -> bool:
    """The steps are over: what follows is talk."""
    return bool(_STOPS.match(line))


def unsure(text: str, question: str) -> bool:
    """An answer that is a line of a plan ("search recipe for pancakes"): the
    model has nothing to say. How something is done is told in such lines."""
    if re.match(r"^\W*(?:how|where|what (?:keys?|shortcut|do i (?:press|click)))\b", question, re.I):
        return False
    lines = [line.strip() for line in text.strip().splitlines() if line.strip()]
    plan = [bool(_FORM.match(line) or re.match(r"(?:open|click|type|press|search|ask)\s+\S", line)) for line in lines]
    return bool(lines) and len(lines) <= 4 and all(plan) and all(len(line) <= 80 for line in lines)


def _bare(text: str) -> tuple[str, str]:
    """(the argument without its quotes, what stood after them)."""
    s = text.strip()
    if m := _QUOTED.match(s):
        return m[2], m["after"].strip()
    return s.strip("`"), ""


def steps(line: str) -> list[Step]:
    """The steps one line of a plan stands for; [] when it is none."""
    s = _NOTE.sub("", _LEAD.sub("", line.strip().strip("`")).strip()).strip()
    if not s or _STOPS.match(s) or _FORM.match(s):
        return []
    m = _VERB.match(s)
    if not m:
        return _instant(s)
    verb = re.sub(r"[-\s]+", " ", m["verb"].lower())
    rest = m["rest"].strip()
    if verb in ("done", "finish", "finished", "set"):
        return [] if verb != "set" else _instant(s)
    if not rest:
        return [Step("key", "return")] if verb == "enter" else _instant(s)
    if verb in _OPENS:
        name = _bare(rest)[0].strip(" .")
        name = re.sub(
            r"^(?:the|your|my)\s+|\s+(?:app|application|program|window|web\s?site|folder)$", "", name, flags=re.I
        )
        return [Step("open", name)] if name and len(name) <= 120 else []
    if verb in _ON or verb in _OFF:
        name = _name(rest)
        return [Step("switch", names=(name,), on=verb in _ON)] if name else []
    if verb in ("type", "write", "enter", "input"):
        return _typing(rest)
    if verb in ("search", "google", "look up"):
        what = re.sub(r"^(?:for|the\s+web\s+for)\s+", "", _bare(rest)[0].strip(), flags=re.I).strip(" .")
        return [Step("search", what)] if what else []
    if verb == "scroll":
        way = re.match(r"(up|down)", rest, re.I)
        return [Step("scroll", way[1].lower())] if way else []
    if verb == "ask":
        what = re.sub(r"^the\s+user\s+", "", _bare(rest)[0], flags=re.I).strip()
        return [Step("ask", what[0].upper() + what[1:])] if len(what) > 3 else []
    name = _name(rest)
    if not name:
        return []
    if verb in ("press", "hit", "push") and (found := _instant(f"press {name}")):
        return found
    return [Step("press", names=(name,))]


def _name(rest: str) -> str:
    name, after = _bare(rest)
    if after and not re.match(r"(?:button|link|tab|field|option|icon|menu|item|in|on|from|and|to)\b|[,.]", after, re.I):
        name = f"{name} {after}"
    name = re.sub(r"^(?:on\s+)?(?:the\s+|your\s+)?", "", name.strip(), flags=re.I)
    name = re.sub(r"\s+(?:in|from|on|at)\s+the\s+.*$", "", name, flags=re.I)
    return name.strip(" .\"'")[:80]


def _typing(rest: str) -> list[Step]:
    text, after = _bare(rest)
    text = text.replace("\\n", "\n").replace("\\t", "\t")
    into = re.match(r"(?:in|into|inside|to)\s+(?:the\s+)?(.{2,50}?)(?:\s+(?:field|box|bar|window))?\W*$", after, re.I)
    if into and not _SOMEWHERE.match(into[1]):
        return [Step("fill", names=(into[1],), text=text)]
    return [Step("type", text=text)] if text.strip() else []


def _instant(s: str) -> list[Step]:
    """Anything the instant commands know: "save", "maximize the window",
    "press ctrl+s"."""
    out = []
    for i in phrases.match(s, can={"open", "system"}) or ():
        if i.kind == "system":
            out.append(Step("system", i.text))
        elif i.kind == "press":
            out.extend([Step("key", "+".join(i.keys))] * i.count)
        elif i.kind == "open":
            out.append(Step("open", i.text))
        elif i.kind == "scroll":
            out.append(Step("scroll", "down" if (i.dy or i.pages) > 0 else "up"))
        else:
            return []
    return out


_WRITING_APPS = re.compile(
    r"note|word|docs?|document|wordpad|excel|sheet|mail|slides|powerpoint|paint|editor|code", re.I
)
# Adding these to what was asked makes it no other request.
_GLUE = frozenset("new page settings search text file name title list item entry today date".split())


def _from_request(text: str, task: str) -> bool:
    """`text` is made of the words of the request, give or take one."""
    words = [w for w in ground.key_words(text) if w not in _GLUE]
    said = set(ground.key_words(task))
    return not words or sum(w in said for w in words) * 2 >= len(words)


def sensible(plan: Sequence[Step], task: str, app: str | None = None) -> list[Step]:
    """The plan as far as it can be believed. A small model fills the gaps of
    what it does not know: it types words nobody said, or presses Enter where
    nothing was typed. A plan is cut before the first such step; what is left
    of it must do more than open something nobody asked for."""
    out: list[Step] = []
    typed = False
    place = bool(app and _WRITING_APPS.search(app))  # one writes here anyway
    for step in plan[:MOST_STEPS]:
        if step.do == "open":
            place, typed = bool(_WRITING_APPS.search(step.what)), False
        elif step.do == "press":
            # A field that was pressed is there to be typed in.
            place, typed = True, False
            if len(step.names[0].split()) > 6:
                break  # a sentence, not a name
        elif step.do in ("type", "fill"):
            if not (place or step.do == "fill") or not _from_request(step.text, task):
                break
            typed = True
        elif step.do == "key" and step.what in ("return", "enter"):
            if not typed:
                continue
        elif step.do == "search" and not _from_request(step.what, task):
            break
        out.append(step)
    if [s.do for s in out] == ["open"] and len(plan) > 1 and not _from_request(out[0].what, task):
        return []
    return out


def clean(text: str) -> str:
    """A written text without what small models put around it."""
    s = text.strip()
    s = re.sub(r"^```\w*\n(.*?)\n?```$", r"\1", s, flags=re.S).strip()
    s = re.sub(r"^(?:sure|certainly|of course|here(?:'s| is| are))\b[^\n]{0,80}:\s*\n+", "", s, flags=re.I)
    s = re.sub(r"\n+(?:let me know|feel free|i hope (?:this|that|you))\b[^\n]*$", "", s, flags=re.I).strip()
    if len(s) > 1 and s[0] == s[-1] and s[0] in "\"'" and s[0] not in s[1:-1]:
        s = s[1:-1]
    # A form of the prompt, and what came after it, is no part of a text.
    s = "\n".join(takewhile(lambda line: not _FORM.match(line.strip()), s.splitlines()))
    # Two spaces at the end of a line are Markdown for a line break.
    return re.sub(r"[ \t]+$", "", s, flags=re.M).strip()
