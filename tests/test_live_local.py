"""Hands-free on this computer (live/local.py): made-up sound, a scripted
recogniser and a real session. No model, no microphone, no network."""

import asyncio
import json
import socket

import httpx
import pytest
from test_early_stt import quiet, tone
from test_live import jpeg

from freefall.audio import local_speech
from freefall.audio.local_speech import LocalSpeechError
from freefall.config import Config
from freefall.live import local
from freefall.live.local import LocalLive
from freefall.server.session import Session
from freefall.types import Frame


class Wire:
    """The app's end of the WebSocket."""

    def __init__(self):
        self.sent = []

    async def send(self, raw):
        event = json.loads(raw)
        self.sent.append((event["type"], event["data"]))

    def of(self, kind):
        return [data for k, data in self.sent if k == kind]


class Ears:
    """Writes down `texts`, one for each utterance."""

    name = "fake:ears"

    def __init__(self, *texts, delay=0.0):
        self.texts, self.delay, self.seconds = list(texts), delay, []
        self.free = asyncio.Event()  # cleared: still busy with what it heard
        self.free.set()

    async def transcribe(self, pcm, rate):
        self.seconds.append(len(pcm) / 2 / rate)
        await asyncio.sleep(self.delay)
        await self.free.wait()
        text = self.texts.pop(0) if self.texts else ""
        if isinstance(text, Exception):
            raise text
        return text


class Room:
    """A session with hands-free on, and somebody in front of the microphone."""

    def __init__(self, *texts, delay=0.0, **cfg):
        self.s = Session(Config(provider="fake:demo", decider="local", **cfg), Wire())
        self.s.ring.push(Frame(jpeg(), 1280, 831, self.s.clock.now()))
        self.ears = Ears(*texts, delay=delay)
        self.live = LocalLive(self.s, self.ears)
        self.started, self.stops, self.busy = [], [], False

        async def start(text, user=False, **_):
            self.started.append((text, user))
            self.busy = True

        real_stop = self.s.stop

        async def stop(notify=True):
            self.stops.append(notify)
            self.busy = False
            await real_stop(notify)

        self.s.start, self.s.stop = start, stop
        self.s.turn_busy = lambda: self.busy

    async def __aenter__(self):
        self.s.live = self.live
        await self.live.start()
        await self.settle()
        return self

    async def __aexit__(self, *_):
        await self.s.live_stop()

    async def settle(self, seconds=0.0):
        await asyncio.sleep(seconds)
        for _ in range(12):
            await asyncio.sleep(0)

    async def hear(self, pcm):
        """20 ms pieces, the way the app sends them."""
        step = local.RATE * 2 // 50
        for i in range(0, len(pcm), step):
            self.live.feed_audio(pcm[i : i + step])
            if i % (step * 10) == 0:
                await self.settle()
        await self.settle()

    async def speak(self, ms=600, dbfs=-25, then=700):
        await self.hear(tone(ms, dbfs) + quiet(then))

    async def answer(self, notes="done", asked=False):
        """The task is over."""
        self.busy = False
        if asked:
            self.s.asked.add(1)
        await self.s.emit("task.updated", task_id=1, title="t", state="done", notes=[notes], origin="user")

    def says(self):
        return [d["text"] for d in self.s.ws.of("say")]

    def heard(self):
        return [d["text"] for d in self.s.ws.of("live.transcript") if d["final"]]


def run(scene, *texts, **kw):
    async def play():
        async with Room(*texts, **kw) as room:
            await scene(room)
            return room

    return asyncio.run(play())


def test_a_request_with_the_name_goes_the_way_of_push_to_talk():
    async def scene(room):
        await room.hear(quiet(500))
        await room.speak()

    room = run(scene, "Freefall, open Notepad.")
    assert room.started == [("open Notepad.", True)]  # the user's own task: gate, confirmations, memory
    assert room.heard() == ["open Notepad."]
    assert room.s.ws.of("live.state")[0] == {"on": True, "provider": "local", "audio_rate": 24000}
    assert room.ears.seconds and len(room.ears.seconds) == 1  # transcribed once, in the pause


def test_people_and_videos_start_nothing_and_are_not_shown():
    async def scene(room):
        room.live.open_until = -1.0  # it was switched on a while ago
        for _ in range(4):
            await room.speak()

    room = run(scene, "Open the window, please.", "The market is in free fall.", "Stop.", "Yes.")
    assert room.started == [] and room.stops == [] and room.heard() == [] and room.says() == []


def test_right_after_it_was_switched_on_the_name_is_not_needed():
    async def scene(room):
        await room.speak()
        await room.answer()
        await room.hear(quiet(int(local.FIRST_S * 1000)))
        await room.speak()

    room = run(scene, "Open Notepad.", "scroll down")
    assert [t for t, _ in room.started] == ["Open Notepad."]


def hints(room):
    return [d["text"] for d in room.s.ws.of("live.transcript") if d.get("ignored")]


def test_a_request_without_the_name_is_told_to_an_app_that_shows_it():
    async def scene(room):
        room.s.capabilities = {"live.hint"}
        room.live.open_until = -1.0
        for _ in range(3):
            await room.speak(then=7000)

    room = run(scene, "open the calculator", "so we went home and had dinner", "notepad kholo")
    assert room.started == []
    assert hints(room) == ["open the calculator", "notepad kholo"]  # people talking are not shown


def test_an_app_that_shows_no_hints_gets_none():
    async def scene(room):
        room.live.open_until = -1.0
        await room.speak(then=7000)

    room = run(scene, "open the calculator")
    assert room.heard() == [] and all("open" not in d for d in room.s.ws.of("live.state"))


def test_a_tv_gets_few_hints_and_the_name_starts_them_anew():
    async def scene(room):
        room.s.capabilities = {"live.hint"}
        room.live.open_until = -1.0
        for _ in range(7):
            await room.speak(then=7000)

    said = ["open the calculator"] * 7
    assert len(hints(run(scene, *said))) == local.HINTS


def test_the_app_is_told_when_the_name_is_needed_again():
    async def scene(room):
        room.s.capabilities = {"live.hint"}
        await room.hear(quiet(int(local.FIRST_S * 1000) + 500))
        await room.speak()
        await room.answer()
        await room.hear(quiet(int(local.FOLLOW_UP_S * 1000) + 500))

    room = run(scene, "Freefall, open Notepad")
    assert [d["open"] for d in room.s.ws.of("live.state") if "open" in d] == [False, True, False]


def test_the_user_can_do_without_the_name():
    async def scene(room):
        room.live.nameless = True
        await room.hear(quiet(int(local.FIRST_S * 1000) + 500))
        for _ in range(3):
            await room.speak()
            await room.answer()

    room = run(scene, "open the calculator", "and then he said nothing at all to her", "volume badhao")
    assert [t for t, _ in room.started] == ["open the calculator", "volume badhao"]


def test_commands_that_are_known_follow_each_other_without_end():
    async def scene(room):
        for _ in range(6):
            await room.speak()
            await room.answer()

    said = ["open Notepad", "scroll down", "volume badhao", "take a screenshot", "close this window", "next tab please"]
    assert [t for t, _ in run(scene, *said).started][:5] == said[:5]


def test_the_name_alone_is_answered_and_the_request_may_follow():
    async def scene(room):
        await room.speak(then=600)
        assert room.says() == []
        await room.hear(quiet(800))
        assert room.says() == ["Yes?"]
        await room.speak()

    assert run(scene, "Freefall.", "open Notepad").started == [("open Notepad", True)]


def test_nobody_is_interrupted_with_yes():
    async def scene(room):
        await room.speak(then=600)
        await room.speak()

    room = run(scene, "Hey Freefall.", "open Notepad")
    assert room.says() == [] and room.started == [("open Notepad", True)]


def test_after_an_answer_the_name_is_not_needed_for_some_seconds_of_sound():
    async def scene(room):
        await room.speak()
        await room.answer()
        # The app reads the answer out and sends nothing meanwhile: however
        # long that takes, the seconds have not begun.
        await room.hear(quiet(5000))
        await room.speak()
        await room.answer()
        await room.hear(quiet(int(local.FOLLOW_UP_S * 1000) + 500))
        await room.speak()

    room = run(scene, "Freefall open Notepad", "scroll down", "scroll up")
    assert [t for t, _ in room.started] == ["open Notepad", "scroll down"]


def test_a_video_that_sounds_like_requests_gets_no_further_than_a_few():
    async def scene(room):
        await room.speak()
        for _ in range(6):
            await room.answer()
            await room.speak()

    room = run(scene, "Freefall open Notepad", *["open the next one"] * 6)
    assert len(room.started) == 1 + local.MAX_FOLLOW_UPS


def test_a_far_quieter_voice_is_not_the_one_that_said_the_name():
    async def scene(room):
        await room.speak(dbfs=-20)
        await room.answer()
        await room.speak(dbfs=-42)

    assert len(run(scene, "Freefall open Notepad", "open the next one").started) == 1


def test_a_question_takes_any_answer():
    async def scene(room):
        await room.speak()
        await room.answer("Which one?", asked=True)
        await room.speak()

    assert [t for t, _ in run(scene, "Freefall open it", "Chrome").started] == ["open it", "Chrome"]


def test_stop_stops_at_once_before_the_sentence_is_over():
    async def scene(room):
        room.busy = True
        await room.hear(tone(400, -25) + quiet(320))
        await room.hear(quiet(60))
        assert room.stops == [True]  # the sentence would end 500 ms after the word

    room = run(scene, "Stop.")
    assert room.started == []
    assert {"who": "agent", "active": False, "interrupted": True} in room.s.ws.of("live.activity")


def test_a_new_request_replaces_the_one_that_runs():
    async def scene(room):
        await room.speak()
        await room.speak()  # somebody talks: the task goes on
        assert room.stops == []
        await room.speak()

    room = run(scene, "Freefall search for flights", "open the window", "Freefall, open Notepad")
    assert [t for t, _ in room.started] == ["search for flights", "open Notepad"] and room.stops == [False]


def test_a_voice_never_answers_a_confirmation():
    async def scene(room):
        waiting = asyncio.create_task(room.s.request("c1", "confirm.request", 60, confirm_id="c1"))
        room.busy, room.s.status = True, "Waiting for you"
        await room.settle()
        await room.speak()
        await room.speak()
        assert not waiting.done() and room.stops == []
        waiting.cancel()

    room = run(scene, "Yes.", "Freefall, yes")
    assert room.started == [] and room.says() == ["Please answer that on the screen."]


def test_its_own_voice_is_not_a_request():
    async def scene(room):
        await room.speak()
        room.busy = False
        await room.s.emit("say", text="Should I open the second one for you?")
        await room.speak()

    assert len(run(scene, "Freefall look at this", "open the second one for you").started) == 1


def test_a_request_that_ends_on_and_waits_for_the_rest():
    async def scene(room):
        await room.speak()
        assert room.started == []
        await room.speak()
        assert room.started == [("open Notepad and type hello.", True)]
        room.busy = False
        await room.speak()
        await room.hear(quiet(2200))

    room = run(scene, "Freefall, open Notepad and", "type hello.", "Freefall search for")
    assert [t for t, _ in room.started] == ["open Notepad and type hello.", "search for"]


def test_a_slow_computer_never_works_through_old_speech():
    async def scene(room):
        room.ears.free.clear()
        for _ in range(5):
            await room.speak()
        room.ears.free.set()
        await room.settle()

    room = run(scene, "talk", "Freefall open Notepad")
    # The first one, and then only the newest of the four that came meanwhile.
    assert len(room.ears.seconds) == 2 and room.live.stats["dropped"] == 3
    assert room.started == [("open Notepad", True)] and room.live.next is None


def test_a_monologue_costs_one_look_at_its_start():
    async def scene(room):
        await room.hear(tone(25_000, -25) + quiet(700))

    room = run(scene, "Ladies and gentlemen")
    assert room.ears.seconds == [local.HEAD_S] and room.started == []


def test_a_long_request_is_taken_whole():
    async def scene(room):
        await room.hear(tone(14_000, -25) + quiet(700))

    room = run(scene, "Freefall write an email", "Freefall, write an email to Anna about the trip")
    assert room.started == [("write an email to Anna about the trip", True)] and room.ears.seconds[1] > 14


def test_silence_and_a_knock_never_reach_the_recogniser():
    async def scene(room):
        await room.hear(tone(4000, -62) + tone(90, -20) + quiet(1000) + tone(3000, -60))

    assert run(scene).ears.seconds == []


def test_a_sentence_the_app_cut_is_dropped():
    async def scene(room):
        step, t = local.RATE // 50, 0.0
        for pcm in (tone(400, -25), quiet(700)):
            for i in range(0, len(pcm), step * 2):
                t += 0.02
                room.live.feed_audio(pcm[i : i + step * 2], t)
            t += 3.0  # a reply is read out: no audio
        await room.settle()

    assert run(scene, "Freefall open").ears.seconds == []


def test_a_stop_in_the_app_also_ends_what_was_just_said():
    async def scene(room):
        await room.hear(tone(600, -25) + quiet(700))
        await room.s.stop()
        await room.settle(0.1)

    assert run(scene, "Freefall open Notepad", delay=0.05).started == []


def test_a_recogniser_that_breaks_ends_hands_free_with_the_reason():
    async def scene(room):
        await room.speak()
        assert room.s.live is None

    broken = LocalSpeechError("short", "The speech model was damaged.")
    room = run(scene, broken, broken)  # in the pause, and again at the end
    assert room.s.ws.of("live.state")[-1] == {
        "on": False,
        "provider": "local",
        "error": "The speech model was damaged.",
    }


# ------------------------------------------------- through the session, as the app does it


def start_live(cfg, provider="local", while_on=None):
    async def play():
        s = Session(cfg, Wire())
        await s.receive(json.dumps({"type": "live.start", "data": {"provider": provider, "speak": False}}))
        for _ in range(100):
            if s.ws.of("live.state"):
                break
            await asyncio.sleep(0.02)
        if while_on:
            await while_on(s)
        await s.receive(json.dumps({"type": "live.stop", "data": {}}))
        await s.close()
        return s

    return asyncio.run(play())


def test_without_a_speech_model_it_says_what_to_do(monkeypatch):
    monkeypatch.setattr(local_speech, "python_supported", lambda: True)
    monkeypatch.setattr(local_speech, "runtime_available", lambda: True)
    s = start_live(Config(provider="fake:demo", decider="local", stt="off"))
    (state,) = s.ws.of("live.state")
    assert state["on"] is False and state["error"].startswith("No speech model is on this computer yet.")
    assert s.live is None


def test_no_client_for_any_network_is_ever_made(monkeypatch):
    """Whatever push to talk is set to, and with keys in the environment."""

    class Model:
        def __init__(self, spec):
            self.spec = spec

        def transcribe(self, pcm, rate, hint=""):
            return "somebody talks"

    def no(*_a, **_k):
        raise AssertionError("hands-free on this computer made a network client")

    monkeypatch.setenv("OPENAI_API_KEY", "sk-synthetic")
    monkeypatch.setenv("GEMINI_API_KEY", "synthetic")
    monkeypatch.setattr(local_speech, "problem", lambda spec: None)
    monkeypatch.setattr(local_speech, "pick", lambda language="": "parakeet:110m")
    monkeypatch.setattr(local_speech, "Model", Model)
    monkeypatch.setattr(local_speech, "_model", None)
    for owner, name in ((httpx.Client, "__init__"), (httpx.AsyncClient, "__init__"), (socket, "create_connection")):
        monkeypatch.setattr(owner, name, no)

    async def talk(s):
        step = local.RATE * 2 // 50
        pcm = tone(600, -25) + quiet(800)
        for i in range(0, len(pcm), step):
            s.live.feed_audio(pcm[i : i + step])
            await asyncio.sleep(0)
        await asyncio.sleep(0.2)
        assert s.live.stats["heard"] == 1

    cfg = Config(provider="fake:demo", decider="local", stt="openai:gpt-4o-mini-transcribe")
    s = start_live(cfg, while_on=talk)
    assert [d["on"] for d in s.ws.of("live.state")] == [True, False]
    assert all("error" not in d for d in s.ws.of("live.state"))


@pytest.mark.parametrize("stt", ["whisper-local", "parakeet:v3", "off"])
def test_voice_that_stays_here_does_not_rule_it_out(monkeypatch, stt):
    # Hosted Live is refused then; this one is what "stays here" means.
    monkeypatch.setattr(local_speech, "_run", lambda *a: "")
    monkeypatch.setattr(local_speech, "problem", lambda spec: None)
    s = start_live(Config(provider="fake:demo", decider="local", stt=stt, live_provider="local"), provider=None)
    assert s.ws.of("live.state")[0]["on"] is True
