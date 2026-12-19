"""Carry out a job step by step on the live screen (recipes.py), and the short
plans of a small model that runs on this computer (brain/lite.py).

A step says what a person would: "press Dark", "type this into File name".
Here it is found among the controls of the app worked in (`ground`), sent as
one ordinary command line, and the next step waits until the screen shows
what came of it. So every line still goes through the safety gate, the mode,
the confirmations and the client's own checks, like a line any model wrote.

When a step cannot be done the job ends there and says what is missing. It
never presses something that only might be right.
"""

from __future__ import annotations

import asyncio
import re
import time
from collections.abc import Iterable
from dataclasses import replace

from .. import ground, instant_words, notes, recipes, sites, small_talk, text_tools, this_pc
from ..act.keys import parse_combo
from ..brain import lite
from ..brain.loop import RunResult
from ..commands import MAX_TYPE_CHARS, element_dialog, element_name, element_role, quote_in_line
from ..instant import is_browser
from ..providers.base import ProviderError
from ..providers.ollama_local import OllamaLocal, in_words
from ..recipes import Step
from ..redact import error_text
from ..safety.acting import AgentActing
from ..safety.gate import plain_line
from .dispatch import WINDOWS_DRIVE_TYPE_CHARS

SETTLE_S = 2.2  # the client sends its last picture of a line 2 s after it
OPENED_S = 12.0  # a window that just opened fills itself
FILLS_S = 3.0  # it shows controls, but not yet the one to write in
SHOWS_S = 5.5  # anything else a step waits for
ASKS_S = 1.6  # "Replace the file?" comes up after Save
LOOKS = 2  # times the page is scrolled to find something
LEARNS_S = 1.5  # the app sends its memory again


UNSURE = "I do not know that well enough. Say “google it” and I look it up."


class Stuck(Exception):
    """A step that cannot be done; the message is for the user."""


class Elsewhere(Exception):
    """What was asked is no job of steps: `go` does it, as the same task."""

    def __init__(self, go):
        super().__init__("elsewhere")
        self.go = go


class Doer:
    """Runs steps as task `t` of session `s`."""

    def __init__(self, s, t, *, user: bool, decider=None, provider=None):
        self.s, self.t = s, t
        self.user, self.decider = user, decider
        self.provider = provider  # the model that writes and chooses, or None
        self.did: list[str] = []  # in words, for the note
        self.dry = s.mode == "dry-run"
        self.timings: list = []
        self._opened = False  # the last step brought another window
        self._dialogs: set[str] = set()  # open when the last button in one was pressed
        self._seq = -1  # the newest frame when the last line ran

    # ------------------------------------------------------------ the screen

    async def table(self, *, newer: bool = False):
        """The controls of the app worked in, of a picture taken after the
        last step (`newer`: of one taken after the table we looked at)."""
        s = self.s
        if not s.has_elements:
            return None
        after = self._seq
        seen = s.elements.latest
        if newer and seen is not None:
            after = max(after, seen.frame_seq)
        end = time.monotonic() + SETTLE_S + 0.6
        while (left := end - time.monotonic()) > 0:
            t = s.elements.latest
            if t is not None and t.frame_seq > after:
                return t
            if not await s.ring.wait_for(lambda f, a=after: f.seq > a, min(left, SETTLE_S)):
                break
            await s.elements.wait_for(s.ring.newest().seq, 1, 1, timeout=0.6)
            await asyncio.sleep(0.02)
        return s.elements.latest

    async def line(self, text: str, *, table=None, vouched: bool = False) -> object:
        """One command line, through everything a model's line goes through.
        Returns what the client says came of it."""
        from .instants import refusal, reason
        from .session import NoModel

        s = self.s
        b = s.brain(decider=self.decider, model=NoModel())
        b.users_own_lines = self.user
        newest = s.ring.newest()
        self._seq = newest.seq if newest else -1
        await b.raw([text], vouched=vouched, table=table)
        self.timings += b.timings
        bad = next((m for m in b.timings if m.extra.get("error") or m.extra.get("verdict") == "deny"), None)
        if bad is not None:
            error = bad.extra.get("error")
            if error and error.startswith("stale_target"):
                raise _Again
            raise Stuck(reason(error)[1] if error else refusal(b, text))
        if not b.timings:
            raise Stuck("It was stopped")
        self._opened = False
        return b.last_result

    # ------------------------------------------------------------- the steps

    async def do(self, step: Step) -> None:
        for _ in range(3):
            try:
                await getattr(self, "_" + step.do)(step)
                return
            except _Again:
                await self.table(newer=True)  # the app changed between the look and the press
        raise Stuck("The screen keeps changing. Try again when it is quiet")

    async def _open(self, step: Step) -> None:
        what = step.what
        if self.dry:
            return self.say(f"open {self._shown(what)}")
        known = sites.site(what)
        try:
            done = await self.line(f"open {quote_in_line(what)}", vouched=self.user and bool(sites.address(what)))
        except Stuck:
            if known is None:
                raise
            done = await self.line(f"open {quote_in_line(known.url)}", vouched=self.user)
        self._opened = True
        opened = getattr(done, "opened_app", None)
        self.say(f"Opened {opened if opened and '://' not in what else self._shown(what)}")

    async def _shut(self, step: Step) -> None:
        """Close an app by its name: to the front, then the window closes (the
        gate asks first). One that is not open is not started for it."""
        if self.dry:
            return self.say(f"close {step.what}")
        tab = False
        if self.s.same_computer:
            found = await asyncio.to_thread(this_pc.has_window, step.what)
            if found is None:
                raise Stuck(f"{step.what} is not open")
            title, program = found
            # A page in a browser: its tab, not all the others too.
            tab = is_browser(program) and not is_browser(step.what)
            if tab:
                step = replace(step, what=this_pc._program(program))
        await self._open(Step("open", step.what))
        await self.table()
        if tab:
            await self._key(Step("key", "ctrl+w"))
            self.did[-2:] = ["Closed the tab"]
            return
        await self._system(Step("system", "window close"))
        self.did[-2:] = [f"Closed {self._shown(step.what)}"]

    async def _press(self, step: Step) -> None:
        if self.dry:
            return self.say(f"press {step.names[0]}")
        if (key := _key(step.names[0])) and len(step.names) == 1:
            table = await self.table()
            if ground.find(step.names, table) is None:
                return await self._key(Step("key", key))
        found, table = await self.find(step.names, optional=step.optional)
        if found is None:
            return
        self._dialogs = _dialogs(table) if element_dialog(found.el) else set()
        await self.line(f"press #{found.n}", table=table)
        self.say(f"Pressed {instant_words.short(found.name, 40)}")

    async def _switch(self, step: Step) -> None:
        way = "on" if step.on else "off"
        if self.dry:
            return self.say(f"turn {way} {step.names[0]}")
        found, table = await self.find(step.names, want="switch")
        name = instant_words.short(found.name, 40)
        now = ground.is_on(found.el)
        if now is step.on:
            return self.say(f"{name} is already {way}")
        await self.line(f"press #{found.n}", table=table)
        self.say(f"Turned {way} {name}")

    async def _fill(self, step: Step) -> None:
        if self.dry:
            return self.say(f"type “{instant_words.short(step.text)}” into {step.names[0]}")
        search = "search" in step.names
        names = [n for n in step.names if n != "search"]
        end = time.monotonic() + (OPENED_S if self._opened else SHOWS_S)
        table = await self.table()
        while (found := ground.field(table, names, search=search, only=not names)) is None and time.monotonic() < end:
            table = await self.table(newer=True)
        if found is None and not search:
            # It goes by another name, and is the only one. Never a document:
            # a file name would end up in the user's text.
            found = ground.field(table)
            if found is not None and element_role(found.el) == "document":
                found = None
        if found is None:
            raise Stuck(f"I could not find where to type {step.names[0] if names else 'the search'}")
        await self.line(
            f"type #{found.n} {quote_in_line(step.text)}", table=table, vouched=self._plain(found, step.text)
        )
        self.say(f"Typed “{instant_words.short(step.text)}”")

    async def _type(self, step: Step) -> None:
        text = step.text
        if self.dry:
            return self.say(f"type “{instant_words.short(text)}”")
        if not await self.writes(text):
            for part in _parts(text, self._longest()):
                await self.line(f"type {quote_in_line(part)}")
        self.say(f"Typed “{instant_words.short(text)}”")

    async def writes(self, text: str) -> bool:
        """Type into the place one writes in, by its name. False: there is
        none, or more than one and no word on which has the keyboard."""
        new = self._opened
        table = await self.table()
        place = self.focused(table)
        if place is None and new:
            # A new window: its one place to write, once it shows. Some apps
            # name none (a game); then the keys go where the keyboard is.
            began = time.monotonic()
            while (place := ground.field(table)) is None:
                filled = table is not None and len(table.elements) > 0
                if time.monotonic() - began > (FILLS_S if filled else OPENED_S):
                    break
                table = await self.table(newer=True)
        if place is None:
            return False
        for part in _parts(text, self._longest()):
            if place is None:
                raise Stuck("The place to write went away")
            await self.line(f"type #{place.n} {quote_in_line(part)}", table=table, vouched=self._plain(place, part))
            if part is not text:
                table = await self.table()
                place = self.same(place, table)
        return True

    async def _key(self, step: Step) -> None:
        if self.dry:
            return self.say(f"press {_chord(step.what)}")
        if self._opened:
            await self.table()  # its window is there; the keys need it to listen
        await self.line(f"press {step.what}", vouched=self.user and step.sure)
        self.say(f"Pressed {_chord(step.what)}")

    async def _scroll(self, step: Step) -> None:
        if self.dry:
            return self.say(f"scroll {step.what}")
        await self._roll(-1 if step.what == "up" else 1)
        self.say(f"Scrolled {step.what}")

    async def _system(self, step: Step) -> None:
        does, did = instant_words._system(step.what)
        if self.dry:
            return self.say(does)
        done = await self.line(f"system {step.what}", vouched=self.user)
        self.say(getattr(done, "text", "") or did)

    async def _pick(self, step: Step) -> None:
        if self.dry:
            return self.say(f"press the first result for {step.what}")
        end = time.monotonic() + OPENED_S
        table = await self.table()
        while (found := first_result(step.what, table)) is None and time.monotonic() < end:
            table = await self.table(newer=True)
        if found is None:
            raise Stuck("The results are open, but I could not tell which one is the first")
        await self.line(f"press #{found.n}", table=table)
        self.say(f"Opened {instant_words.short(found.name, 70)}")

    async def _chat(self, step: Step) -> None:
        """The conversation with somebody in a messenger."""
        if self.dry:
            return self.say(f"open the chat with {step.what}")
        end = time.monotonic() + (OPENED_S if self._opened else SETTLE_S)
        table = await self.table()
        while (found := ground.find(step.what, table)) is None and time.monotonic() < end:
            table = await self.table(newer=True)
        if found is None and (search := ground.field(table, search=True)) is not None:
            await self.line(f"type #{search.n} {quote_in_line(step.what)}", table=table)
            table = await self.table()
            end = time.monotonic() + SHOWS_S
            while (found := _not_field(step.what, table)) is None and time.monotonic() < end:
                table = await self.table(newer=True)
        if found is None:
            raise Stuck(f"I could not find a chat with {step.what}")
        await self.line(f"press #{found.n}", table=table)
        self.say(f"Opened the chat with {instant_words.short(found.name, 40)}")

    async def _write(self, step: Step) -> None:
        if self.dry:
            return self.say(f"write {step.what}")
        text = await self.ask_model(lite.writing(step.what), "writes the text")
        await self._type(Step("type", text=text))
        self.did[-1:] = [f"Wrote {instant_words.short(step.what, 70)}"]

    async def _mail(self, step: Step) -> None:
        if self.dry:
            return self.say(f"write a draft of an email {step.what}")
        reply = await self.ask_model(lite.mail(step.what), "writes the email")
        subject, body = lite.mail_parts(reply)
        await self.line(f"open {quote_in_line(_fitting_mail(step.text, subject, body))}")
        self.say("The draft is open in your mail app. Read it, then send it yourself")

    async def _close(self, step: Step) -> None:
        if self.dry:
            return
        if question := await self.asks():
            raise Question(question)  # "Cannot find “rain”"
        table = await self.table()
        found = ground.find(("Cancel", "Close"), table)
        self._dialogs = set()  # nothing is asked when a dialog closes
        if found is not None and element_dialog(found.el):
            await self.line(f"press #{found.n}", table=table)

    async def _look(self, step: Step) -> None:
        self.say(step.what or step.text)

    async def _ask(self, step: Step) -> None:
        raise Question(step.what)

    async def _search(self, step: Step) -> None:
        """A model's "search X": in the app when it has a place for it, else
        on the web."""
        table = None if self.dry else await self.table()
        if not is_browser(self.s.working_app) and ground.field(table, search=True) is not None:
            await self._fill(Step("fill", names=("search",), text=step.what))
            return await self._key(Step("key", "return", sure=True))
        if (link := sites.fill(sites.site("Google").search, q=step.what)) is None:
            raise Stuck("That is too long to search for")
        await self._open(Step("open", link))
        self.did[-1:] = [f"Searched for {instant_words.short(step.what)}"]

    async def asks(self) -> str:
        """What the app asks now that a button of a dialog was pressed, and
        how to answer ("Replace it?"), or ""."""
        if not self._dialogs:
            return ""
        end = time.monotonic() + ASKS_S
        table = await self.table()
        while True:
            for text in _dialogs(table) - self._dialogs:
                if question := _question(text, table):
                    return f"{self.s.working_app or 'The app'} asks: {question}"
            if not _dialogs(table) or time.monotonic() > end:
                return ""
            table = await self.table(newer=True)

    # --------------------------------------------------------------- helpers

    def say(self, text: str) -> None:
        self.did.append(text)

    @staticmethod
    def _shown(what: str) -> str:
        site = sites.opened(what) if "://" in what else None
        return site.name if site else instant_words.short(what)

    def _longest(self) -> int:
        s = self.s
        return WINDOWS_DRIVE_TYPE_CHARS if s.mode == "drive" and s.platform == "windows" else MAX_TYPE_CHARS

    async def find(self, names: Iterable[str], *, want: str = "press", optional: bool = False):
        """(the control, its table), waiting for it and scrolling to it."""
        names = tuple(names)
        end = time.monotonic() + (OPENED_S if self._opened else SHOWS_S)
        table = await self.table()
        looked = 0
        while True:
            if (found := ground.find(names, table, want=want)) is not None:
                return found, table
            if time.monotonic() >= end:
                if optional:
                    return None, table
                if looked < LOOKS and len(getattr(table, "elements", ())) >= 8:
                    looked += 1
                    end = time.monotonic() + SETTLE_S
                    await self._roll(1)
                else:
                    raise Stuck(f"I could not find “{instant_words.short(names[0], 40)}”{self._where()}")
            table = await self.table(newer=True)

    def _where(self) -> str:
        app = self.s.working_app
        return f" in {app}" if app else " on the screen"

    async def _roll(self, way: int) -> None:
        frame = self.s.ring.newest()
        if frame is None:
            raise Stuck("There is no picture of the screen")
        await self.line(f"scroll {frame.width // 2} {frame.height // 2} 0 {way * round(frame.height * 0.6)}")

    def _plain(self, place: ground.Found, text: str) -> bool:
        """What the user asked to have written is only text there: a line
        break sends nothing in a document, and there is none anywhere else.
        The rules on what may be typed at all still hold."""
        return self.user and (element_role(place.el) == "document" or plain_line(text))

    def focused(self, table) -> ground.Found | None:
        """The place one writes in: where the keyboard is, when the client
        says so, else the only one the app has."""
        focus = self.s.state.get("ax_focus")
        if isinstance(focus, dict) and table is not None:
            title, role = str(focus.get("title") or ""), str(focus.get("role") or "")
            same = [
                ground.Found(n, el, 1.0)
                for n, el in table.elements.items()
                if element_role(el) == role and element_name(el) == title and role in ground.FIELDS
            ]
            if len(same) == 1:
                return same[0]
        return ground.field(table)

    @staticmethod
    def same(place: ground.Found, table) -> ground.Found | None:
        for n, el in table.elements.items() if table is not None else ():
            if element_role(el) == element_role(place.el) and element_name(el) == place.name:
                return ground.Found(n, el, 1.0)
        return None

    async def ask_model(self, messages, doing: str, most: int = lite.WRITE_TOKENS, stop: tuple[str, ...] = ()) -> str:
        """The model's answer. `doing`: for the code's reader, what for."""
        if self.provider is None:
            raise Stuck("This needs a model. Pick one in Settings > Model")
        await self.s.label("Thinking")
        more = {"stop": stop} if stop and isinstance(self.provider, OllamaLocal) else {}
        text = ""
        async for chunk in self.provider.stream(messages, images=[], max_tokens=most, **more):
            text += chunk
        text = lite.clean(text)
        if not text:
            raise ProviderError("the model wrote nothing")
        return text


class _Again(Exception):
    """The control changed under the line: look again."""


class Question(Exception):
    """The job needs a word from the user."""


DO_YOU_MEAN = "Do you mean “{}”? Say yes, or say it in other words."


def _key(name: str) -> str | None:
    """ "enter", "ctrl+s": a key, not the name of a control."""
    s = re.sub(r"\s*\+\s*", "+", name.strip().lower())
    s = re.sub(r"^(?:the\s+)|\s+key$", "", s)
    if not re.fullmatch(r"[\w+\-=\[\];',./\\`]+", s) or (len(s) == 1 and s.isalnum()):
        return None
    return s if parse_combo(s) else None


def _chord(line: str) -> str:
    return instant_words.keys(tuple(parse_combo(line) or (line,)))


def _parts(text: str, most: int) -> list[str]:
    """`text` in pieces a line may carry, cut between words."""
    out = []
    while len(text) > most:
        cut = max(text.rfind("\n", 0, most), text.rfind(" ", 0, most))
        cut = cut + 1 if cut > most // 2 else most
        out.append(text[:cut])
        text = text[cut:]
    return [*out, text] if text else out


def _fitting_mail(to: str, subject: str, body: str) -> str:
    """The draft's address, cut where an `open` line ends."""
    from ..commands import MAX_OPEN_CHARS

    link = recipes.mail_link(to, subject, body)
    while len(link) > MAX_OPEN_CHARS and body:
        body = body[: max(0, len(body) - max(8, (len(link) - MAX_OPEN_CHARS) // 3))].rstrip()
        link = recipes.mail_link(to, subject, body)
    return link


_NO_RESULT = re.compile(
    r"^(?:home|search|menu|guide|filters?|settings|sign in|share|shorts|subscriptions|library|history|explore|images|videos|news|maps"
    r"|more|tools|next|previous|back|skip.*|cart|account.*|notifications?|create|upload|close)$",
    re.I,
)


def first_result(words: str, table) -> ground.Found | None:
    """The first link or entry of a page of results about `words`."""
    if table is None:
        return None
    wanted = set(ground.key_words(words))
    best = None
    for n, el in table.elements.items():
        name = element_name(el)
        if element_role(el) not in ("link", "row", "cell", "button") or len(name) < 8 or _NO_RESULT.match(name.strip()):
            continue
        if re.search(r"\b(?:sponsored|advert(?:isement)?)\b", name, re.I):
            continue
        shared = len(wanted & set(ground.key_words(name))) / max(1, len(wanted))
        # The whole title, not the word in a chip or a suggestion.
        if shared >= 0.5 and ground.close(words, name) < 0.97 and (best is None or shared > best.score + 0.34):
            best = ground.Found(n, el, shared)
    return best


def _dialogs(table) -> set[str]:
    return {text for el in table.elements.values() if (text := element_dialog(el))} if table is not None else set()


_FRAME_BUTTONS = frozenset({"close", "minimize", "maximize", "restore", "help", "system"})


def _question(dialog: str, table) -> str:
    """A dialog's words and its answers: "“Replace it?” Say yes or no"."""
    here = [el for el in table.elements.values() if element_dialog(el) == dialog]
    if any(element_role(el) in ground.FIELDS for el in here):
        return ""  # a window to fill in
    answers = [
        element_name(el)
        for el in here
        if element_role(el) == "button"
        and el.get("enabled") is not False
        and ground.plain(element_name(el)) not in _FRAME_BUTTONS | {""}
    ]
    if not 1 <= len(answers) <= 4:
        return ""
    words = " ".join(element_name(el) for el in here if element_role(el) in ("text", "statictext")) or dialog
    said = [f"“{instant_words.short(ground.DROP.sub('', name), 30)}”" for name in answers]
    ways = said[0] if len(said) == 1 else f"{', '.join(said[:-1])} or {said[-1]}"
    return f"“{instant_words.short(' '.join(words.split()), 150)}” Say {ways}."


def _not_field(name: str, table) -> ground.Found | None:
    """The entry by this name, not the search field that now holds it."""
    for f in ground.ranked([name], table):
        if element_role(f.el) not in ground.FIELDS and f.score >= ground.SURE:
            return f
    return None


async def _planned(doer: Doer, s, t) -> tuple[Step, ...]:
    """The steps for a request nobody knew: the control it names when there is
    one, else what the small model writes and can be believed. () when it
    tells to do nothing: it gets an answer instead."""
    wanted = s.wants(t)
    table = await doer.table() if not doer.dry else s.elements.latest
    if (known := recipes.named(wanted, table)) is not None:
        return (known,)
    if (said := small_talk.nothing_open(wanted) or small_talk.unfinished(wanted)) is not None:
        return (Step("look", said),)
    if doer.provider is None:
        raise Stuck("This needs a model. Pick one in Settings > Model")
    if (app := recipes.bare_app(wanted)) is not None:
        return (Step("open", app),)
    if not lite.acts(wanted) and not in_words(doer.provider.model):
        return ()
    app = s.working_app
    asked = lite.planning(wanted, app=app, table=table, earlier=s.history, platform=s.platform)
    text = await doer.ask_model(asked, "plans it", lite.PLAN_TOKENS, stop=("\n\n",))
    if lite.wants_words(text):
        return ()
    if lite.is_unclear(text):
        raise Stuck(lite.NOT_CLEAR.format(instant_words.short(t.title, 80)))
    lines = []
    for line in text.splitlines():
        if lite.ended(line):
            break
        if line.strip():
            lines.append(lite.line_for(line, wanted))
    if len(lines) == 1 and (go := _elsewhere(s, t, lines[0], wanted)) is not None:
        raise Elsewhere(go)
    if lines and ground.plain(re.sub(r"^(?:write|type|ask|search)\s+", "", lines[0], flags=re.I)) == ground.plain(
        wanted
    ):
        raise Stuck(lite.NOT_CLEAR.format(instant_words.short(t.title, 80)))  # only the request again
    plan = tuple(step for line in lines for step in lite.steps(line, app))
    good = lite.sensible(merge(plan), wanted, app)
    if not good:
        if lite.only_said(wanted, lines[0] if lines else ""):
            return ()  # words back
        # It may still be what was meant, in words the request does not have.
        if len(lines) == 1 and plan and (guess := lite.guess(lines[0], plan, app)):
            s.guessed(guess)
            raise Question(DO_YOU_MEAN.format(guess))
        raise Stuck(lite.NOT_CLEAR.format(instant_words.short(t.title, 80)))
    return tuple(good)


def _elsewhere(s, t, line: str, wanted: str):
    """What does the one thing the model understood, when that is no job of
    steps: a note, a fact about this computer, a text about what shows, a sum,
    something to write."""
    from . import texts

    if s.same_computer and (ask := notes.match(line)) is not None and lite.from_request(line, wanted):
        return lambda: note(s, t, ask)
    if s.same_computer and (ask := this_pc.match(line)) is not None:
        return lambda: fact(s, t, ask)
    if s.has_text and (ask := text_tools.match(line, "")) is not None:
        return lambda: texts.run(s, t, ask)
    if (found := s.worked_out(line)) is not None:
        return lambda: said(s, t, found)
    if re.match(r"write\b", line, re.I) and recipes.match(line, app=s.working_app, can=s.instant_can) is None:
        s.reword(t, line)
        return lambda: answer(s, t, s._small)
    return None


async def _keep_promise(s, t, text: str, user: bool, provider) -> bool:
    """The model said "let me open YouTube" instead of doing it. What it names
    is done, when it is what was asked for."""
    if (said := lite.promise(text)) is None or s.mode == "guide":
        return False
    app, can = s.working_app, s.instant_can
    steps = (
        recipes.match(said, app=app, table=s.elements.latest, can=can, first=True)
        or tuple(lite.known(said, app))
        or recipes.match(said, app=app, can=can)
        or tuple(lite.steps(said, app))
    )
    if not steps or len(lite.sensible(steps, s.wants(t), app)) != len(steps):
        return False
    await run(s, t, tuple(steps), user=user, provider=provider)
    return True


async def run(s, t, steps: tuple[Step, ...] | None, *, user: bool = False, decider=None, provider=None) -> None:
    """Do `steps` as task `t` of session `s`; None: the model says which."""
    from .session import acting_code, failure_message, slow_local_hint, with_hint

    doer = Doer(s, t, user=user, decider=decider, provider=provider)
    status, code, problem = "done", "steps", ""
    words = False  # the request wants words, not steps
    try:
        await s.publish_tasks()
        async with asyncio.timeout(s.cfg.max_seconds):
            await s.fresh(allow_held=True)
            if steps is None:
                await s.label("Thinking")
                steps = await _planned(doer, s, t)
                words = not steps
            steps = recipes.direct(steps, s.capabilities)
            for step in steps:
                await doer.do(step)
            if question := await doer.asks():
                raise Question(question)
        if not words:
            done = steps[-1].then if steps and steps[-1].then and not doer.dry else _sentence(doer.did)
            s.tasks.note(f"Dry run: would {', then '.join(doer.did)}" if doer.dry else done, t.id)
            s.remember(t, done)
            last = steps[-1] if steps else None
            if last is not None and last.do in ("look", "mail") and not doer.dry:
                await s.emit("say", text=doer.did[-1])
    except Elsewhere as exc:
        return await exc.go()
    except Question as exc:
        s.asked.add(t.id)
        s.tasks.note(str(exc), t.id)
        s.remember(t, f"asked: {exc}")
        await s.emit("say", text=str(exc))
    except Stuck as exc:
        status, problem = "stopped", str(exc)
    except AgentActing as exc:
        status, code, problem = "stopped", acting_code(exc), str(exc)
    except TimeoutError:
        status = code = "timeout"
        problem = with_hint("Task exceeded its time limit", slow_local_hint(s.cfg, s.platform))
    except asyncio.CancelledError:
        await s._cancelled_job(t)
        raise
    except ProviderError as exc:
        status = code = "error"
        name = str(getattr(provider, "name", "") or "the model")[:80]
        problem = failure_message(RunResult("error", error=error_text(exc), failed_model=name))
    except Exception as exc:
        status = "error"
        await s.task_crashed(t, exc)
    if problem:
        problem = problem if problem.endswith((".", "!", "?")) else problem + "."
        if doer.did:
            problem = f"{_sentence(doer.did)}. Then it stopped: {problem}"
        s.stopped.add(t.id)
        s.tasks.note(problem[:300], t.id)
        s.remember(t, f"not finished; {problem}")
        await s.emit("error", code=code, message=problem[:300])
    elif words:
        return await answer(s, t, provider)
    await _over(s, t, status, "steps", len(doer.timings))


async def answer(s, t, provider) -> None:
    """Answer a question with the small model: the card grows as it writes."""
    from . import texts
    from .session import NoModel, failure_message, slow_local_hint, with_hint

    status = code = "done"
    problem = ""
    try:
        await s.publish_tasks()
        await s.label("Thinking")
        async with asyncio.timeout(s.cfg.max_seconds):
            b = s.brain(model=NoModel())
            b.task, b.users_own_lines = t.title, True
            card = texts._Card(s, b)
            known = small_talk.told(s.memory)
            wanted = s.wants(t)
            asked = lite.answering(wanted, s.answers, s.platform, s.working_app, known)
            for messages in (asked, lite.asked_again(asked)):
                text, cut = await texts.write(
                    provider,
                    messages,
                    lite.ANSWER_TOKENS,
                    card,
                    hold=lambda draft: (
                        lite.wants_words(draft) or lite.unsure(draft, wanted) or lite.promise(draft) is not None
                    ),
                )
                text = lite.clean(text)
                if not lite.wants_words(text):
                    break
            else:
                text = ""
            if lite.promise(text) is not None:
                if await _keep_promise(s, t, text, not s.previewing, provider):
                    return
                text, cut = lite.NOT_CLEAR.format(instant_words.short(t.title, 80)), False
            if not text or lite.unsure(text, wanted):
                text, cut = UNSURE, False
            text += " …" if cut and not text.endswith((".", "!", "?")) else ""
            s.answered(t.title, text)
            shown = text.removesuffix(" …") + ("…" if text.endswith(" …") else "")
            if not card.draws or await card.show(shown) is not None:
                await s.emit("say", text=shown)
        s.remember(t, text)
        s.tasks.note(instant_words.short(text, 200), t.id)
    except TimeoutError:
        status = code = "timeout"
        problem = with_hint("Task exceeded its time limit", slow_local_hint(s.cfg, s.platform))
    except asyncio.CancelledError:
        await s._cancelled_job(t)
        raise
    except Exception as exc:
        status = code = "error"
        problem = failure_message(RunResult("error", error=error_text(exc), failed_model=provider.name[:80]))
    if problem:
        s.stopped.add(t.id)
        s.tasks.note(problem[:300], t.id)
        await s.emit("error", code=code, message=problem[:300])
    await _over(s, t, status, "question")


async def note(s, t, ask: notes.Ask) -> None:
    """Keep or read a note or a list (notes.py)."""
    await s.publish_tasks()
    if s.mode in ("dry-run", "guide"):
        return await said(s, t, notes.would(ask))
    try:
        text = await asyncio.to_thread(notes.do, ask)
    except asyncio.CancelledError:
        await s._cancelled_job(t)
        raise
    await said(s, t, text, "kept or read a note of the user")


async def learned(s, t, what: str) -> None:
    """ "Remember that I am vegetarian": the app writes it down when the task
    begins, and sends its memory again."""
    await s.publish_tasks()
    if s.mode == "dry-run":
        return await said(s, t, f"Dry run: would remember “{instant_words.short(what)}”")
    end = time.monotonic() + LEARNS_S
    plain = " ".join(what.lower().split())
    while not (kept := any(plain in f.lower() or f.lower() in plain for f in small_talk.told(s.memory))):
        if time.monotonic() > end:
            break
        await asyncio.sleep(0.05)
    if kept:
        name = re.search(r"(?:my name is|call me)\s+(\S.{0,40})$", what, re.I)
        hello = f"Nice to meet you, {name[1].strip(' .')}. " if name else ""
        await said(
            s, t, f"{hello}I will remember that. Settings > Privacy > Memory shows what I know.", "remembered it"
        )
    else:
        why = "Memory is off, or it looks like a password. Settings > Privacy > Memory turns it on."
        await said(s, t, f"I did not keep that: {why}", "did not remember it")


async def fact(s, t, ask: tuple[str, str]) -> None:
    """Tell a fact about this computer (this_pc.py)."""
    await s.publish_tasks()
    await s.label("Looking")
    try:
        async with asyncio.timeout(s.cfg.max_seconds):
            text = await asyncio.to_thread(this_pc.tell, ask)
    except asyncio.CancelledError:
        await s._cancelled_job(t)
        raise
    except Exception as exc:
        text = f"This computer did not say: {error_text(exc)}"[:300]
    await said(s, t, text, "told from this computer")


async def said(s, t, text: str, remembered: str = "") -> None:
    """Show a result that took no model. `remembered`: what the planner may
    hear of it later, in place of the text. The titles of open windows are for
    the user, and a planner can be a hosted one."""
    await s.publish_tasks()
    await s.emit("say", text=text)
    if not remembered:
        s.answered(t.title, text)
    s.remember(t, remembered or text)
    s.tasks.note(text[:200], t.id)
    await _over(s, t, "done", "sum")


async def ask_if(s, t, guess: str) -> None:
    """ "Do you mean ...?": a yes does it (session.py, `_guess_taken`)."""
    await s.publish_tasks()
    question = DO_YOU_MEAN.format(guess)
    s.guessed(guess)
    s.asked.add(t.id)
    s.tasks.note(question, t.id)
    s.remember(t, f"asked: {question}")
    await s.emit("say", text=question)
    await _over(s, t, "done", "asked")


async def _over(s, t, status: str, what: str, commands: int = 0) -> None:
    if s.telemetry:
        s.telemetry.event("run_done", status=status, summary=what, turns=0, commands=commands)
    s.tasks.done(t.id)
    s.current = None
    await s.publish_tasks()
    await s.label("Listening")


def _sentence(parts: list[str]) -> str:
    return ". ".join(p.rstrip(".") for p in parts if p)


def merge(steps: tuple[Step, ...]) -> tuple[Step, ...]:
    """A field pressed and then typed into is one step."""
    out: list[Step] = []
    for step in steps:
        if (
            step.do == "type"
            and out
            and out[-1].do == "press"
            and len(out[-1].names) == 1
            and not _key(out[-1].names[0])
        ):
            out[-1] = replace(out[-1], do="fill", text=step.text)
        else:
            out.append(step)
    return tuple(out)
