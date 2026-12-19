"""Hands-free on this computer (live provider `local`): no account, no key and
nothing sent anywhere.

    mic PCM -> EnergyVAD -> speech model on this computer -> address.py -> Session.heard
               (silence     (one utterance at a time,       (was it said   (the path of push to talk:
                stops here)  at most one waiting)            to Freefall?)  gate, confirmations, memory)

A request said to Freefall starts like a held or typed one. "Freefall" alone is
answered with "Yes?". The name is not needed for FIRST_S after hands-free was
switched on, when nobody else is meant, nor for FOLLOW_UP_S after an answer.
A request while a task runs replaces it, as speech interrupts the tools of a
hosted Live model; a stop word stops it, with or without the name.

An app that shows hints (capability `live.hint`) is told whether the name is
needed right now (`live.state.open`), and gets a request it heard without the
name (`live.transcript.ignored`): else people speak and nothing happens.

A voice never answers a confirmation: there is no yes to overhear from a
speaker. While the app reads a reply out it sends no audio, and the seconds
here are counted in audio, so the time to answer starts when it is done.
"""

from __future__ import annotations

import asyncio
import time
from collections import deque
from dataclasses import dataclass

from ..audio import local_speech
from ..audio.early import EarlyTranscriber
from ..audio.local_speech import LocalSpeechError
from ..audio.stt import make_stt, normalize_language
from ..audio.utterance import is_stop
from ..audio.vad import EnergyVAD, rms_dbfs
from ..config import split_spec
from .address import OTHER, Said, command, echoes, follows_up, only_yes_or_no, understand

NAME = "local"
RATE = 24_000
WINDOW_MS = 30
FIRST_S = 25.0  # after hands-free was switched on
FOLLOW_UP_S = 12.0
# Follow-ups in a row without the name. A TV that sounds like a request gets
# no further than this: after it, Freefall waits for its name again. Commands
# that are known word for word do not count: no TV says "open Notepad".
MAX_FOLLOW_UPS = 3
HINTS = 4  # in a row, until the name is said: then it is somebody else's talk
HINT_EVERY_S = 6.0
QUIETER_DB = 14.0  # a follow-up this far below the voice that said the name is somebody else's
LONG_S = 10.0  # longer speech is followed only when it began with the name ...
HEAD_S = 3.0  # ... which these first seconds tell
MAX_S = 60.0
MIN_VOICED_MS = 120  # a click or a knock is shorter than any word
GREET_AFTER_S = 0.6  # "Freefall" and then nothing: "Yes?"
GO_ON_S = 2.0  # "open Notepad and ...": the rest may still come
GAP_S = 1.2  # more than this missing from the stream: it is not the same sentence
CHATTER = 3  # after so much speech for somebody else, stop transcribing in every pause
NO_ANSWER = {"bad_event", "audio_busy", "audio_empty"}  # errors that answer nobody
_OPEN_ENDS = frozenset("and then or to for with the a an my but into from called named".split())


@dataclass
class Utterance:
    """One stretch of speech, ended or not."""

    began: float  # audio clock, seconds
    wall: float  # monotonic
    follow_up: bool  # it began while a request needed no name
    asked: bool  # ... because Freefall had asked something
    early: EarlyTranscriber | None = None
    voiced_ms: int = 0
    checked: bool = False  # LONG_S: looked whether it began with the name
    skip: bool = False  # it did not, or it was already acted on
    pcm: bytes = b""


class LocalLive:
    """What `Session.live` holds while hands-free runs on this computer. The
    session calls feed_audio, cancel_tools, told and close."""

    def __init__(self, session, stt=None):
        self.s = session
        self.name = NAME
        self.backend = self  # Session reads live.backend.name
        self.stt = stt
        self.vad = EnergyVAD(rate=RATE, min_db=-50.0, max_utterance_s=MAX_S)
        self.now: Utterance | None = None
        self.next: Utterance | None = None  # ended while another was being transcribed
        self.judging: asyncio.Task | None = None
        self.loading: asyncio.Task | None = None
        self.t = 0.0  # seconds of audio heard
        self.last_ts: float | None = None  # client time of the last chunk
        self.rest = b""
        self.open_until = -1.0  # audio clock: until then a request needs no name
        self.asked = False
        self.follow_ups = 0
        self.voice_db: float | None = None  # how loud the voice was that said the name
        self.greet_at: float | None = None
        self.unfinished: tuple[str, float] | None = None  # a request that ended on "and", and until when it may go on
        self.replies: deque[tuple[float, str]] = deque(maxlen=4)  # (monotonic, text)
        self.ignored = 0  # utterances in a row that were for somebody else
        self.nameless = False  # the user's setting: never needs its name
        self.hints, self.hinted = 0, -60.0  # requests heard without the name, and when the last one was told
        self.told_open: bool | None = None  # what the app was last told of the name
        self.generation = 0  # a stop makes everything heard before it void
        self.stats = {"heard": 0, "for_freefall": 0, "dropped": 0, "stt_ms": 0.0}
        self.closed = False

    # ---------------------------------------------------------------- lifecycle
    def _spec(self) -> str:
        """The speech model: the user's when it runs in this process, else the
        best one installed. Never a service, whatever push to talk uses."""
        spec = self.s.cfg.stt
        if split_spec(spec)[0] == "fake":
            return spec
        return spec if local_speech.is_local(spec) and local_speech.problem(spec) is None else local_speech.AUTO

    async def start(self) -> None:
        """Returns at once. live.state follows when the model is in memory, or
        says why it is not. Speech in the meantime is kept and then understood."""
        self.loading = asyncio.create_task(self._load())

    async def _load(self) -> None:
        s = self.s
        try:
            if self.stt is None:
                spec = self._spec()
                if local_speech.is_local(spec):
                    if why := local_speech.problem(spec):
                        raise LocalSpeechError(why)
                    self.stt = local_speech.LocalTranscription(spec, normalize_language(s.cfg.stt_language))
                else:
                    self.stt = make_stt(spec, s.cfg)
            local_speech.keep(True)
            if (warm := getattr(self.stt, "warm", None)) is not None:
                await warm()
        except asyncio.CancelledError:
            raise
        except Exception as exc:
            why = exc.detail if isinstance(exc, LocalSpeechError) else f"Hands-free did not start: {exc}"[:300]
            if s.live is self:
                s.live = None
            self._let_go()
            await s.emit("live.state", on=False, provider=NAME, error=why)
            return
        self.open_until = max(self.open_until, self.t + FIRST_S)
        self.told_open = True
        await s.emit("live.state", on=True, provider=NAME, audio_rate=RATE, **({"open": True} if self._hints() else {}))
        if not s.turn_busy():
            await s.label("Listening")
        self._judge_next()

    def _hints(self) -> bool:
        """The app shows when the name is needed."""
        return "live.hint" in getattr(self.s, "capabilities", ())

    def _tell_open(self) -> None:
        """Tell the app when a request starts or stops needing the name."""
        now = self._open_now() or self.s.turn_busy()
        if now != self.told_open and self._hints() and self.stt is not None and not self.closed:
            self.told_open = now
            self._spawn(self.s.emit("live.state", on=True, provider=NAME, audio_rate=RATE, open=now))

    def _open_now(self) -> bool:
        return self.nameless or self.t <= self.open_until

    def _let_go(self) -> None:
        if not self.closed:
            self.closed = True
            if self.stt is not None:
                local_speech.keep(False)

    async def close(self) -> None:
        tasks = [t for t in (self.loading, self.judging) if t is not None and t is not asyncio.current_task()]
        for t in tasks:
            t.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        self._forget()
        self._let_go()

    def _forget(self) -> None:
        """Nothing heard so far counts any more."""
        self.generation += 1
        if self.now is not None and self.now.early is not None:
            self.now.early.cancel()
        self.now = self.next = self.greet_at = self.unfinished = None

    def cancel_tools(self) -> list[asyncio.Task]:
        """Session.stop: what was said before it starts nothing afterwards."""
        self._forget()
        self.open_until = -1.0
        return []

    # ------------------------------------------------------------------- sound
    def feed_audio(self, pcm: bytes, ts: float | None = None) -> None:
        """Microphone PCM16 at 24 kHz, `ts` the client's clock when it was sent.
        Never blocks: the model runs in a thread."""
        seconds = len(pcm) / 2 / RATE
        if ts is not None:
            if self.last_ts is not None and ts - self.last_ts - seconds > GAP_S:
                self._gap()
            self.last_ts = ts
        data, step = self.rest + pcm, RATE * WINDOW_MS // 1000 * 2
        whole = len(data) - len(data) % step
        self.rest = data[whole:]
        for i in range(0, whole, step):
            self._window(data[i : i + step])

    def _gap(self) -> None:
        """The client sent nothing for a while (it was reading a reply out):
        the sentence that was cut is not one."""
        if self.now is not None and self.now.early is not None:
            self.now.early.cancel()
        self.now, self.rest = None, b""
        self.vad = EnergyVAD(rate=RATE, min_db=self.vad.min_db, max_utterance_s=MAX_S, noise_db=self.vad.noise_db)

    def _window(self, pcm: bytes) -> None:
        self.t += WINDOW_MS / 1000
        for ev in self.vad.feed(pcm, emit_speech=False):
            if ev.kind == "start":
                self._began()
            elif ev.kind == "end" and self.now is not None:
                u, self.now = self.now, None
                u.pcm = ev.pcm
                self._ended(u)
        if (u := self.now) is not None:
            u.voiced_ms += WINDOW_MS if self.vad.loud else 0
            if u.early is not None and u.voiced_ms >= MIN_VOICED_MS:
                u.early.feed(pcm, self.vad.utterance)
                self._stop_word(u)
            if not u.checked and self.t - u.began >= LONG_S:
                self._long(u)
        elif not self.vad.active:
            self._quiet()
            self._tell_open()

    def _began(self) -> None:
        follow_up = self._open_now() and not self.s.turn_busy()
        self.greet_at = None  # they go on by themselves
        self.now = u = Utterance(self.t, time.monotonic(), follow_up, follow_up and self.asked)
        idle = self.stt is not None and self.next is None and (self.judging is None or self.judging.done())
        if idle and (follow_up or self.ignored < CHATTER or self.s.turn_busy()):
            # Transcribes in the pause before the end is certain. Not in a room
            # full of talk, where that runs in every pause for nothing, and not
            # behind an earlier sentence: work never piles up.
            u.early = EarlyTranscriber(self.stt, RATE, noise_db=self.vad.noise_db)
        if follow_up:
            self._spawn(self.s.emit("live.activity", who="user", active=True))

    def _ended(self, u: Utterance) -> None:
        if u.follow_up:
            self._spawn(self.s.emit("live.activity", who="user", active=False))
        if u.skip or u.voiced_ms < MIN_VOICED_MS:
            if u.early is not None:
                u.early.cancel()
            return
        if self.next is not None:
            # Still busy with an earlier one: only the newest counts, so
            # nothing is ever acted on long after it was said.
            self.stats["dropped"] += 1
            if self.next.early is not None:
                self.next.early.cancel()
        self.next = u
        self._judge_next()

    def _stop_word(self, u: Utterance) -> None:
        """ "Stop" counts as soon as it is understood, before the pause that
        would end the sentence."""
        text = u.early.peek() if u.early is not None else None
        if not text or u.skip or not is_stop(text):
            return
        if understand(text, follow_up=u.follow_up, busy=self.s.turn_busy()).kind == "stop":
            u.skip = True
            self._spawn(self._stop(text))

    def _long(self, u: Utterance) -> None:
        """A speech or a TV: go on only if it began with the name."""
        u.checked = True
        if u.early is not None:
            u.early.cancel()
            u.early = None
        if self.judging is not None and not self.judging.done():
            u.skip = True  # no queue behind somebody's speech
            return
        head = self.vad.utterance()[: int(HEAD_S * RATE) * 2]

        async def look() -> None:
            said = understand(await self._transcribe(head), follow_up=u.follow_up, asked=u.asked)
            if said.kind == "other":
                u.skip = True
                self.ignored += 1

        self._judge_in_turn(look())

    def _quiet(self) -> None:
        """Nobody speaks."""
        if self.greet_at is not None and self.t >= self.greet_at:
            self.greet_at = None
            self._spawn(self.s.emit("say", text="Yes?"))
        idle = self.next is None and (self.judging is None or self.judging.done())
        if self.unfinished is not None and self.t >= self.unfinished[1] and idle:
            (text, _), self.unfinished = self.unfinished, None
            self._spawn(self._request(text))

    # ----------------------------------------------------------------- meaning
    def _judge_next(self) -> None:
        if self.next is None or self.stt is None or self.closed:
            return
        if (self.loading is not None and not self.loading.done() and self.loading is not asyncio.current_task()) or (
            self.judging is not None and not self.judging.done()
        ):
            return  # called again when that is done
        u, self.next = self.next, None
        if not u.skip:
            self._judge_in_turn(self._judge(u))

    def _judge_in_turn(self, work) -> None:
        self.judging = asyncio.create_task(self._safely(work))
        self.judging.add_done_callback(lambda t: None if t.cancelled() else self._judge_next())

    async def _safely(self, work) -> None:
        try:
            await work
        except asyncio.CancelledError:
            raise
        except LocalSpeechError as exc:
            # The model is gone or broken: hands-free cannot go on.
            s = self.s
            if s.live is self:
                s.live = None
            self._forget()
            self._let_go()
            await s.emit("live.state", on=False, provider=NAME, error=exc.detail)
        except Exception as exc:
            await self.s.audio_error("Did not catch that.", f"hands-free: {type(exc).__name__}: {exc}"[:300])

    async def _transcribe(self, pcm: bytes, early: EarlyTranscriber | None = None) -> str:
        t0 = time.perf_counter()
        text = await early.take() if early is not None else None
        if text is None:
            text = await self.stt.transcribe(pcm, RATE)
        self.stats["stt_ms"] += (time.perf_counter() - t0) * 1000
        return text

    async def _judge(self, u: Utterance) -> None:
        generation = self.generation
        self.stats["heard"] += 1
        text = await self._transcribe(u.pcm, u.early)
        if generation != self.generation or self.closed:
            return  # stopped while it was transcribed
        said = self._meaning(text, u)
        if said.kind == "other":
            self.ignored += 1
            await self._hint(text, u)
            return
        self.ignored = self.hints = 0
        self.stats["for_freefall"] += 1
        if said.named:
            self.voice_db, self.follow_ups = loudest(u.pcm), 0
        elif said.kind == "request":
            if self.voice_db is None:
                self.voice_db = loudest(u.pcm)  # the one who switched it on
            self.follow_ups += 0 if command(said.text) else 1
        if said.kind == "stop":
            await self._stop(text)
        elif said.kind == "name":
            await self.s.emit("live.transcript", role="user", text=text, final=True)
            self._open()
            if self.now is None:
                self.greet_at = self.t + GREET_AFTER_S
        else:
            words = said.text.lower().rstrip(" .,!").split()
            if words and words[-1] in _OPEN_ENDS:
                self.unfinished = (said.text.rstrip(" .,!"), self.t + GO_ON_S)
            else:
                await self._request(said.text)

    async def _hint(self, text: str, u: Utterance) -> None:
        """It sounded like a request, but the name was missing: say so, or the
        user waits for something that never comes. Not for a TV or a call: no
        more than a few until the name is said."""
        if not self._hints() or self.hints >= HINTS or self.t - self.hinted < HINT_EVERY_S or self._own_voice(text, u):
            return
        if not follows_up(text) or not self._same_voice(u.pcm):
            return
        self.hints, self.hinted = self.hints + 1, self.t
        await self.s.emit("live.transcript", role="user", text=text.strip()[:200], final=True, ignored=True)

    def _meaning(self, text: str, u: Utterance) -> Said:
        if self._own_voice(text, u):
            return OTHER
        before, self.unfinished = self.unfinished, None
        follow_up = u.follow_up and self._same_voice(u.pcm)
        said = understand(text, follow_up=follow_up, asked=u.asked, busy=self.s.turn_busy())
        if before is not None and said.kind in ("other", "request") and not said.named:
            return Said("request", f"{before[0]} {text.strip()}", True)
        return said

    def _own_voice(self, text: str, u: Utterance) -> bool:
        """Freefall's reply, read out by the computer and heard again. The app
        sends no audio meanwhile; this is for one that does."""
        return any(u.wall < at + 1.0 + len(reply) / 13 and echoes(text, reply) for at, reply in self.replies)

    def _same_voice(self, pcm: bytes) -> bool:
        return self.voice_db is None or loudest(pcm) >= self.voice_db - QUIETER_DB

    async def _stop(self, text: str) -> None:
        s = self.s
        await s.emit("live.transcript", role="user", text=text.strip(), final=True)
        await s.emit("live.activity", who="agent", active=False, interrupted=True)
        self.greet_at = self.unfinished = None
        if s.turn_busy() or (s.transcription is not None and not s.transcription.done()):
            await s.stop()
            await s.label("Listening")  # hands-free goes on
        self.open_until = -1.0

    async def _request(self, text: str) -> None:
        s = self.s
        await s.emit("live.transcript", role="user", text=text[-400:], final=True)
        if s.turn_busy():
            if only_yes_or_no(text):  # no task of its own, and never an approval
                if s.status == "Waiting for you":
                    await s.emit("say", text="Please answer that on the screen.")
                return
            await s.stop(notify=False)  # the new request replaces the old one
        self.open_until = -1.0  # until it is answered
        s.request_pointer = None
        await s.heard(text)

    # ------------------------------------------------------------ what was said back
    def told(self, kind: str, data: dict) -> None:
        """Session.emit: what the app is told. An answer opens the time for a
        follow-up, and is remembered in case the microphone hears it."""
        if kind == "say":
            self.replies.append((time.monotonic(), str(data.get("text") or "")))
            self._open()
        elif kind == "task.updated" and data.get("state") == "done":
            if notes := data.get("notes"):
                self.replies.append((time.monotonic(), str(notes[-1] if isinstance(notes, list) else notes)))
            self._open(asked=self._ended_on_a_question(data.get("task_id")))
        elif kind == "error" and data.get("code") not in NO_ANSWER:
            self._open(asked="Do you mean" in str(data.get("message") or ""))

    def _ended_on_a_question(self, task_id) -> bool:
        return task_id in getattr(self.s, "asked", ())

    def _open(self, asked: bool = False) -> None:
        self.asked = asked
        if asked or self.follow_ups < MAX_FOLLOW_UPS:
            self.open_until = self.t + FOLLOW_UP_S

    def _spawn(self, work) -> None:
        task = asyncio.get_running_loop().create_task(self._safely(work))
        _background.add(task)
        task.add_done_callback(_background.discard)


_background: set[asyncio.Task] = set()  # so that none is collected while it runs


def loudest(pcm: bytes) -> float:
    """The level of the loudest 30 ms."""
    step = RATE * WINDOW_MS // 1000 * 2
    return max((rms_dbfs(pcm[i : i + step]) for i in range(0, len(pcm), step)), default=-120.0)
