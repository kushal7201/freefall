"""Run the instant commands of a client that opens apps and runs `system`
lines (phrases.py): one step after the other, no model.

Every line goes through the safety gate, the mode and the client's answer,
like a line a model wrote. A step that opens something is followed by a short
wait for the new window before keys or text go out. The result is the last
note of the task, in the client's own words when it has some ("Volume 40 %");
answers to a question are also a `say`. A step that fails ends the rest.
"""

from __future__ import annotations

import asyncio
import contextlib
import time
from dataclasses import dataclass, field

from .. import ground, heard, instant, instant_words, phrases, today
from ..brain.loop import global_shortcut
from ..commands import parse_line
from ..instant import Intent, InstantError
from ..safety.acting import AgentActing
from .dispatch import DryRunOnly, MissingKey, scripted

# Longest wait for a picture of the window a step brought, and for a word on
# what has the keyboard there: the client says it again 2 s after a line.
PICTURE_S = 2.0
FOCUS_S = 3.2
# Steps that need no picture of the screen.
ANYWHERE = frozenset({"open", "system", "clock", "sorry"})

# What a client's refusal means to the user. Its own sentence after the code
# wins ("open_not_found: No app or folder named ...").
REASONS = {
    "open_not_found": "No app or folder by that name",
    "open_scheme_refused": "Only web links, mail drafts, apps and folders can be opened",
    "open_invalid_url": "That address does not work. Check it and try again",
    "off_target_app": "Private mode works in one app only",
    "off_target_window": "Another window is in the way. Click the one you mean, then ask again",
    "background_focus": "That needs the keyboard, and your window has it. Click the app you mean, then ask again",
    "no_target_app": "There is no app to do it in. Click the window you mean, then ask again",
    "no_frame_mapping": "The picture of the screen was too old. Try again",
    "stale_target": "The screen changed first. Try again",
    "dry_run_only": DryRunOnly.MESSAGE,
    "no acknowledgement": "The app did not answer in time. Try again",
}
OWN_SENTENCE = frozenset(
    {
        "open_not_found",
        "open_failed",
        "open_refused",
        "open_timeout",
        "no_target_app",
        "bad_command",
        "copy_failed",
        "input",
        "held",
    }
)


class Handoff(Exception):
    """Not an instant command after all: the model gets the request."""


@dataclass
class Ran:
    """What one step did."""

    text: str = ""  # in words for the user
    why: str = ""  # why it did not run, "" when it did
    code: str = ""  # the client's code for that
    timings: list = field(default_factory=list)


def reason(error: str) -> tuple[str, str]:
    """(code, sentence for the user) of a client's refusal."""
    code, _, said = error.partition(":")
    code, said = code.strip(), " ".join(said.split())
    if said and code in OWN_SENTENCE:
        return code, said[0].upper() + said[1:200]
    if code in REASONS:
        return code, REASONS[code]
    return code, error[:200]


def refusal(b, line: str) -> str:
    """Why the brain itself did not send `line`, for the user."""
    if b.cfg.guide:
        return "Guide mode only shows. Switch to Background or Drive to run it"
    cmd = parse_line(line)
    if b.cfg.background and cmd is not None and not hasattr(cmd, "reason") and global_shortcut(cmd, b.cfg.platform):
        return "That shortcut belongs to the system, and Background mode sends keys to one app only"
    last = b.confirmed[-1] if b.confirmed else ""
    if "(not confirmed)" in last:
        return "You did not allow it"
    return "The safety check blocked it"


async def _settled(s, b, step: Intent) -> None:
    """After a step that brought another window: wait for a picture of it, and
    before text with spaces, Enter or Space, for a word on what has the
    keyboard there. Without one the gate asks the user, as always."""
    end = time.monotonic() + FOCUS_S
    seq = s.ring.seq
    await s.ring.wait_for(lambda f: f.seq > seq, PICTURE_S)
    presses = (step.kind == "type" and any(c.isspace() for c in step.text)) or bool(
        {"return", "space"} & set(step.keys)
    )
    while presses and b.client_focus() is None and time.monotonic() < end:
        await asyncio.sleep(0.05)


async def _step(s, step: Intent, *, user: bool, decider, moved: bool) -> Ran:
    """One step, from its lines to the client's answer."""
    from .session import NoModel

    if step.kind == "clock":
        text = today.time_now() if step.text == "time" else today.date_now()
        await s.emit("say", text=text)
        return Ran(text)
    sees = step.kind not in ANYWHERE
    if sees:
        await s.fresh(allow_held=True)
    b = s.brain(decider=decider, model=NoModel())
    b.users_own_lines = user
    if moved and sees and not b.cfg.dry_run:
        await _settled(s, b, step)
    width = height = 1
    pointer = None
    if sees:
        if (why := await b._wait_frames()) is not None:
            raise InstantError(f"Nothing was done: the screen is hidden now ({why}).")
        frame = s.ring.newest() or await s.ring.wait_first()
        if frame is None:
            raise InstantError("Nothing was done: there is no picture of the screen yet. Try again in a moment.")
        width, height, pointer = frame.width, frame.height, s.pointer_px(frame)
    lines = instant.plan(step, width, height, pointer)
    await b.raw(lines, vouched=user and bool(step.said))
    ran = Ran(timings=b.timings)
    does, did = instant_words.words(step, s.platform, b.last_result.opened_app if b.last_result else None)
    bad = next((m for m in b.timings if m.extra.get("error") or m.extra.get("verdict") == "deny"), None)
    if bad is not None:
        error = bad.extra.get("error")
        ran.code, ran.why = reason(error) if error else ("denied", refusal(b, lines[0]))
    elif len(b.timings) < len(lines):
        ran.code, ran.why = "stopped", "It was stopped"
    elif b.cfg.dry_run:
        ran.text = does
    elif step.kind in ("scroll", "repeat") and (seen := await b.screen_moved()) is not True:
        ran.code = "no_change" if seen is False else "unchecked"
        ran.why = s.SCROLL_NOT_SEEN[ran.code].rstrip(".").capitalize()
    else:
        ran.text = (b.last_result.text if b.last_result else None) or did
    return ran


async def _typed(s, step: Intent, *, user: bool, decider, moved: bool) -> Ran | None:
    """Text into the one place to write in the app, by its name: that needs
    no word on what has the keyboard, and the app may stay behind another.
    None: there is no such place, so it goes where the keyboard is."""
    from .steps import Doer, Stuck

    doer = Doer(s, s.tasks.get(s.current), user=user, decider=decider)
    doer._opened = moved
    try:
        if not await doer.writes(step.text):
            return None
    except Stuck as exc:
        return Ran(why=str(exc), code="stopped", timings=doer.timings)
    return Ran(instant_words.words(step, s.platform)[1], timings=doer.timings)


async def _one(s, step: Intent, *, user: bool, decider, moved: bool) -> Ran:
    """One step; a site that is no app here is opened in the browser."""
    if step.kind == "type" and s.does_jobs and s.mode != "dry-run":
        if (ran := await _typed(s, step, user=user, decider=decider, moved=moved)) is not None:
            return ran
    ran = await _step(s, step, user=user, decider=decider, moved=moved)
    if step.kind == "open" and ran.code == "open_not_found":
        # "open my resume", with the folder it is in on the screen.
        if not step.site and s.does_jobs and (found := ground.find(step.text, s.elements.latest)) is not None:
            from .steps import Doer, Stuck

            doer = Doer(s, s.tasks.get(s.current), user=user, decider=decider)
            with contextlib.suppress(Stuck):
                await doer.line(f"press #{found.n}", table=s.elements.latest)
                return Ran(f"Opened {instant_words.short(found.name)}", timings=ran.timings + doer.timings)
        if step.site:
            at = Intent("open", text=step.site, said=f"open {step.text}")
            again = await _step(s, at, user=user, decider=decider, moved=False)
            again.timings = ran.timings + again.timings
            return again
        if step.maybe:
            raise Handoff
        if user and (again := await _like(s, step, ran, user=user, decider=decider)) is not None:
            return again
    return ran


async def _like(s, step: Intent, ran: Ran, *, user: bool, decider) -> Ran | None:
    """Nothing is called that. An app that is known and sounds just like it is
    opened ("open bhaag sahab"); one that is only near is asked about."""
    from .steps import DO_YOU_MEAN

    t = s.tasks.get(s.current)
    if (found := s.meant(t.title) or s.meant(s.wants(t))) is None:
        return None
    meant, far = found
    steps = phrases.match(meant, can=s.instant_can, platform=s.platform, app=s.working_app)
    same = far <= heard.SAME and steps is not None and len(steps) == 1 and steps[0].kind == "open"
    if same and steps[0].text.lower() != step.text.lower():
        again = await _one(s, steps[0], user=user, decider=decider, moved=False)
        again.timings = ran.timings + again.timings
        return again
    s.guessed(meant)
    ran.why = f"{ran.why.split(' Similar names:')[0].rstrip('.')}. {DO_YOU_MEAN.format(meant)}"
    return ran


def sentence(parts: list[str]) -> str:
    """Results one after the other: "Opened Notepad. Typed “hello”"."""
    return ". ".join(p.rstrip(".") for p in parts if p)


async def run(s, t, steps: tuple[Intent, ...], *, user: bool = False, decider=None) -> None:
    """Run `steps` as task `t` of session `s`."""
    done: list[str] = []
    timings: list = []
    status, code, problem = "done", "instant", ""
    kind = "+".join(dict.fromkeys(step.kind for step in steps))
    dry = s.mode == "dry-run"
    try:
        await s.publish_tasks()
        async with asyncio.timeout(s.cfg.max_seconds):
            moved = False
            for step in steps:
                ran = await _one(s, step, user=user, decider=decider, moved=moved)
                timings += ran.timings
                if ran.why:
                    status = ran.code if ran.code in s.SCROLL_NOT_SEEN else "stopped"
                    problem = ran.why
                    break
                done.append(ran.text)
                # Another window is in front now, or soon.
                moved = step.kind == "open" or (step.kind == "system" and step.text.startswith(("window", "desktop")))
        if not problem:
            answer = all(step.kind == "clock" for step in steps)
            s.tasks.note(
                f"Dry run: would {', then '.join(done)}" if dry and not answer else sentence(done),
                t.id,
            )
            if steps[-1].text == "battery" and not dry:
                await s.emit("say", text=done[-1])  # asked, not told: an answer like the time
    except Handoff:
        if await _handed_over(s, t, steps[0], decider, timings, kind):
            return
        status, problem = "stopped", REASONS["open_not_found"]
    except AgentActing as exc:
        from .session import acting_code

        status, code, problem = "stopped", acting_code(exc), str(exc)
    except InstantError as exc:
        status, problem = "stopped", reason(str(exc))[1]
    except TimeoutError:
        status, code, problem = "timeout", "timeout", "Task exceeded its time limit"
    except asyncio.CancelledError:
        _log(s, kind, "stopped", timings)
        await s._cancelled_job(t)
        raise
    except Exception as exc:
        status = "error"
        await s.task_crashed(t, exc)
    if problem:
        message = problem if problem.endswith((".", "!", "?")) else problem + "."
        if done:
            message = f"{sentence(done)}. Then it stopped: {message}"
        s.stopped.add(t.id)
        s.tasks.note(message[:300], t.id)
        await s.emit("error", code=code, message=message[:300])
    _log(s, kind, status, timings)
    s.tasks.done(t.id)
    s.current = None
    await s.publish_tasks()
    await s.label("Listening")


def _log(s, kind, status, timings) -> None:
    if s.telemetry:
        s._log_instant(kind, status, timings)


async def _handed_over(s, t, step: Intent, decider, timings, kind) -> bool:
    """Give the request to the model in the same task. False: there is none
    to give it to, so it ends as an app that was not found."""
    try:
        s.require_key(s.cfg.provider)
    except MissingKey:
        return False
    if scripted(s.cfg.provider) and not s.scripted_ok(s.mode):
        return False
    _log(s, kind, "handed to the model", timings)
    if (small := await s.small_model()) is not None:
        from . import steps

        await steps.run(s, t, None, user=t.id in s.user_tasks, decider=decider, provider=small)
        return True
    await s.plan(s.brain(None, decider, planning=True), t)
    return True
