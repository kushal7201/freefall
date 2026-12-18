"""Answer a request about the text in front of the user (text_tools.py):
"summarize this page", "fix the grammar", "reply to this".

    the client reads the text (text.query): what is selected, else the page
    one question to the planner's model, without a picture and without the
    command grammar
    the answer as `answer "..." @text`, replaced about every second while the
    model writes, so the user can read along, copy it or insert it

Nothing is clicked or typed, so this runs in every mode. The text goes only
to the model the user picked, and never into a log.
"""

from __future__ import annotations

import asyncio
import time
import uuid

from .. import text_tools
from ..brain import lite
from ..brain.loop import RunResult
from ..brain.stream_guard import StreamGuard
from ..commands import quote_in_line
from ..config import Config
from ..draw import MAX_ANSWER
from ..instant import is_browser
from ..providers.base import ProviderError
from ..redact import error_text
from ..safety import egress
from ..text_tools import Ask

CARD = "text"  # the card's @id: each new version replaces the one before
ALOUD = "aloud"  # the one of a text to read aloud: the Windows app reads it
EVERY_S = 1.0  # between two versions while the model writes
READ_S = 6.0  # the client reads a long page
ANSWER_S = 5 * 60  # "make it shorter" means the answer this long
SHOWN = 30  # names of controls that tell what an app shows
NO_ANSWER = "The model wrote no answer. Try again, or pick another model in Settings > Model."
HELD_BACK = "The answer was held back, because it asks for a password or another secret."


class NoText(ValueError):
    """Nothing to work on; the message is for the user."""


def most(cfg: Config) -> int:
    """Characters of text one request may send to the planner's model."""
    if cfg.text_chars > 0:
        return min(cfg.text_chars, text_tools.MAX_QUERY)
    local = egress.is_local("provider", cfg.provider, cfg)
    return text_tools.LOCAL_CHARS if local else text_tools.HOSTED_CHARS


async def _read(s, what: str, chars: int) -> str | None:
    """The selection or the document of the app worked in; None when the
    client says there is none, or does not say."""
    key = "text_" + uuid.uuid4().hex
    chars = max(text_tools.MIN_QUERY, min(chars, text_tools.MAX_QUERY))
    reply = await s.request(key, "text.query", READ_S, query_id=key, what=what, max=chars)
    text = (reply or {}).get("text")
    if not isinstance(text, str) or not text.strip():
        return None
    if s.target_app and reply.get("app") not in (None, s.target_app):
        return None  # Private mode: no other app's text, whatever the client says
    return text[:chars]


async def _find(s, ask: Ask, chars: int) -> tuple[str, str, bool]:
    """(the text, what to call it, whether some of it was left out)."""
    if ask.text:
        return ask.text, "text", False
    if ask.it and s.last_answer and time.monotonic() - s.last_answer[0] <= ANSWER_S:
        return s.last_answer[1], "answer", False
    app = s.working_app
    web = is_browser(app)
    if ask.job == "describe":
        return await _screen(s, app, chars)
    if ask.where != "document" and (text := await _read(s, "selection", chars * 2)):
        text, cut = text_tools.trim(text, chars)
        return text, "selected text", cut
    if ask.where == "selection":
        raise NoText("Nothing is selected. Select the text, then ask again.")
    if ask.job in text_tools.EDITS and ask.where == "any" and web:
        # All of a web page is never what "fix the grammar" means.
        raise NoText("Select the text on the page first, then ask again.")
    if text := await _read(s, "document", chars * 4):
        text, cut = text_tools.trim(text, chars, page=web)
        if text:
            return text, "page" if web else "text", cut
    where = f" in {app}" if app else ""
    raise NoText(f"There is no text to read{where}. Select the text you mean, then ask again.")


async def _screen(s, app: str | None, chars: int) -> tuple[str, str, bool]:
    """What is on the screen in words: the app, its text, its controls."""
    table = s.elements.latest if s.has_elements else None
    text, cut = text_tools.trim(await _read(s, "document", chars * 2) or "", chars * 2 // 3, page=is_browser(app))
    names = lite.names_on_screen(table, "", SHOWN)
    if not text and not names:
        raise NoText(f"{app or 'This app'} does not say what it shows.")
    said = [f"The app is {app}."] if app else []
    if names:
        said.append("Buttons, links and entries it shows: " + "; ".join(names) + ".")
    if text:
        said.append(f"Text in it: {text}")
    return "\n".join(said), "screen", cut


class _Card:
    """The answer on the screen."""

    def __init__(self, s, b, name: str = CARD):
        self.s, self.b, self.name = s, b, name
        self.draws = "draw" in s.capabilities
        self.shown = ""

    async def show(self, text: str) -> str | None:
        """Show `text` in place of what was there. Returns why it could not."""
        if text == self.shown:
            return None
        if len(text) > MAX_ANSWER:
            text = text[: MAX_ANSWER - 1].rstrip() + "…"
        error = await self.b.show(f"answer {quote_in_line(text)} @{self.name}")
        self.shown = text if error is None else self.shown
        return error


async def write(provider, messages, max_tokens: int, card: _Card, hold=lambda draft: False) -> tuple[str, bool]:
    """The model's answer, shown as it grows, and whether it was cut off.
    `hold`: a draft that is not shown yet."""
    guard = StreamGuard()
    reply, last, whole = "", time.monotonic(), False
    stream = provider.stream(messages, images=[], max_tokens=max_tokens)
    try:
        async for chunk in stream:
            reply += guard.feed(chunk)
            if guard.diverged is not None:
                break  # the reply started over with other words: keep the first
            if card.draws and time.monotonic() - last >= EVERY_S and (draft := text_tools.clean(reply)):
                if hold(draft):
                    continue
                if (error := await card.show(draft + " …")) is not None:
                    raise NoText(error)
                last = time.monotonic()
        else:
            whole = True
    finally:
        if not whole and (close := getattr(stream, "aclose", None)):
            await close()
    answer = text_tools.clean(reply)
    if not answer:
        raise ProviderError("the model wrote no answer")
    return answer, bool(getattr(getattr(provider, "timing", None), "truncated", False))


async def run(s, t, ask: Ask) -> None:
    """Answer `ask` as task `t` of session `s`."""
    from .session import NoModel, failure_message, get_provider, log, slow_local_hint, timed_out, with_hint

    status, code, problem, note = "done", "text", "", ""
    name = ""
    try:
        await s.publish_tasks()
        await s.label("Thinking")
        async with asyncio.timeout(s.cfg.max_seconds):
            aloud = ask.job == "read"
            text, what, cut = await _find(s, ask, MAX_ANSWER - 100 if aloud else most(s.cfg))
            b = s.brain(model=NoModel())
            b.task, b.users_own_lines = t.title, True
            card = _Card(s, b, ALOUD if aloud else CARD)
            if aloud:
                answer, stopped_short = text, False
            else:
                provider = await s.small_model() or get_provider(s.cfg.provider, s.cfg)
                name = str(getattr(provider, "name", "") or "the model")[:80]
                most_tokens = text_tools.reply_tokens(ask, text)
                answer, stopped_short = await write(provider, text_tools.messages(ask, text), most_tokens, card)
            s.last_answer = (time.monotonic(), answer)
            shown = answer
            if cut and aloud:
                shown += "\n\nThat is the first part."
            elif cut and ask.job not in text_tools.EDITS:
                shown += "\n\n(This is about the first part only. The rest is too long for this model.)"
            if not card.draws:
                await s.emit("say", text=shown)
            elif (error := await card.show(shown)) is not None:
                raise NoText(error)
        note = text_tools.done(ask, what, cut or stopped_short)
        s.remember(t, answer)
    except NoText as exc:
        status, problem = "no text", str(exc)
    except TimeoutError:
        status = code = "timeout"
        problem = with_hint("Task exceeded its time limit", slow_local_hint(s.cfg, s.platform))
    except asyncio.CancelledError:
        await s._cancelled_job(t)
        raise
    except Exception as exc:
        status = code = "error"
        if isinstance(exc, ProviderError) and "wrote no answer" in str(exc):
            problem = NO_ANSWER
        elif name:
            problem = failure_message(RunResult("error", error=error_text(exc), failed_model=name))
        else:
            problem = f"Task failed: {error_text(exc)}"[:300]
        if timed_out(f"{type(exc).__name__} {exc}"):
            problem = with_hint(problem, slow_local_hint(s.cfg, s.platform))
    if problem:
        s.stopped.add(t.id)
        log(f"task {t.id} {status}: {problem}")
        await s.emit("error", code=code, message=problem)
    if s.telemetry:
        s.telemetry.event("run_done", status=status, summary=f"text: {ask.job}", turns=0, commands=0)
    s.tasks.note(problem or note, t.id)
    s.tasks.done(t.id)
    s.current = None
    await s.publish_tasks()
    await s.label("Listening")
