"""Instant commands through a session of the Windows app (pc_client.py): what
reaches the client, in which order, what the user reads, and when the model
gets the request after all. No model, no network, no real input."""

from __future__ import annotations

import asyncio

import pytest

from freefall import heard

from pc_client import CAPABILITIES, MODEL, pc, planner


def run(coro):
    return asyncio.run(coro)


def test_a_system_command_runs_at_once_and_says_what_it_did(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.said["system volume set 40"] = "Volume 40 %"
            a = await app.ask("Set the volume to 40%, please.")
            assert (a.state, a.lines, a.note) == ("done", ["system volume set 40"], "Volume 40 %")
            assert a.errors == [] and a.says == [] and a.confirms == []
            # Without words of the client's own, plain ones.
            b = await app.ask("mute")
            assert (b.lines, b.note) == (["system mute on"], "Sound off")

    run(go())


def test_opening_and_typing_in_one_sentence(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            a = await app.ask("Open Notepad and type hello world.")
            assert a.lines == ['open "Notepad"', 'type #1 "hello world"'], "into its one place to write, by name"
            assert (a.state, a.note) == ("done", "Opened Notepad. Typed “hello world”")
            assert a.confirms == []

    run(go())


def test_typing_after_open_asks_when_nobody_knows_what_has_the_keyboard(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            monkeypatch.setattr("freefall.server.instants.FOCUS_S", 0.1)
            app.focus = None
            app.screens["Notepad"] = []  # it names no place to write in
            monkeypatch.setattr("freefall.server.steps.OPENED_S", 0.1)
            a = await app.ask("open notepad and type hello world")
            assert a.confirms == ['type "hello world" (the focused element is unknown)']
            app.yes = False
            b = await app.ask("open notepad and type hello world")
            assert b.lines == ['open "notepad"'] and b.state == "stopped"
            assert b.errors == [("instant", "Opened Notepad. Then it stopped: You did not allow it.")]

    run(go())


def test_a_site_opens_when_no_app_has_the_name(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            a = await app.ask("open youtube")
            assert a.lines == ['open "YouTube"', 'open "https://www.youtube.com/"']
            assert (a.state, a.note, a.errors) == ("done", "Opened YouTube", [])
            app.apps["youtube"] = "YouTube"  # an installed app wins
            assert (await app.ask("open youtube")).lines == ['open "YouTube"']
            b = await app.ask("search for how to delete a page")
            assert b.lines == ['open "https://www.google.com/search?q=how+to+delete+a+page"']
            assert b.confirms == [] and b.note == "Searched Google for “how to delete a page”"

    run(go())


def test_an_app_that_is_not_there_says_so(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.errors['open "Photo Shop"'] = (
                'open_not_found: No app or folder named "Photo Shop". Similar names: Photos'
            )
            a = await app.ask("open Photo Shop")
            assert a.state == "stopped" and a.lines == ['open "Photo Shop"']
            assert a.errors == [("instant", 'No app or folder named "Photo Shop". Similar names: Photos.')]
            assert a.note == a.errors[0][1]

    run(go())


def test_a_name_that_is_nearly_another_is_asked_about(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.errors['open "Kelkuleta"'] = 'open_not_found: No app or folder named "Kelkuleta". Similar names: Kelk'
            monkeypatch.setattr(heard, "meant", lambda text: ("open calculator", 0.2) if "Kelk" in text else None)
            a = await app.ask("open Kelkuleta")
            asked = (
                'No app or folder named "Kelkuleta". Do you mean “open calculator”? Say yes, or say it in other words.'
            )
            assert a.errors == [("instant", asked)] and a.lines == ['open "Kelkuleta"']
            assert (await app.ask("yes")).lines == ['open "calculator"']

    run(go())


def test_a_name_that_was_only_misheard_opens_the_app(monkeypatch):
    """A Hindi model writes WhatsApp as two Hindi words: "वहाँ साहब"."""

    async def go():
        async with pc(monkeypatch) as app:
            a = await app.ask("वहाँ साहब खोलो")
            lines = ['open "WhatsApp"', 'open "https://web.whatsapp.com/"']
            assert (a.lines, a.state, a.note) == (lines, "done", "Opened WhatsApp")

    run(go())


def test_switch_to_something_that_is_no_app_goes_to_the_model(monkeypatch):
    seen = []
    planner(monkeypatch, 'done "switched"\n', seen=seen)

    async def go():
        async with pc(monkeypatch, config=MODEL) as app:
            a = await app.ask("switch to presenter layouts")
            assert seen == [] or "switch to presenter layouts" in seen[0][1]
            b = await app.ask("switch to Godot")
            assert b.lines[0] == 'open "Godot"' and b.state == "done" and b.note == "switched"
            assert "Task: switch to Godot" in seen[-1][1]
            assert a.state == "done"

    run(go())


def test_without_a_model_the_missing_app_is_the_answer(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:  # the scripted planner never acts in a real app
            a = await app.ask("switch to Godot")
            assert a.state == "stopped" and a.errors == [("instant", "No app or folder by that name.")]

    run(go())


@pytest.mark.parametrize(
    "text, line, question",
    [
        ("shut down", "system shutdown", "Shut down the computer? Work that is not saved will be lost."),
        ("restart the computer", "system restart", "Restart the computer? Work that is not saved will be lost."),
        (
            "sign out of windows",
            "system signout",
            "Sign out? Every app closes, and work that is not saved will be lost.",
        ),
        ("go to sleep", "system sleep", "Put the computer to sleep?"),
        ("close this window", "system window close", "Close the Word window?"),
    ],
)
def test_lines_that_lose_work_ask_in_words(monkeypatch, text, line, question):
    async def go():
        async with pc(monkeypatch) as app:
            a = await app.ask(text)
            assert (a.lines, a.confirms, a.state) == ([line], [question], "done")
            app.yes = False
            b = await app.ask(text)
            assert (b.lines, b.state) == ([], "stopped")
            assert b.errors == [("instant", "You did not allow it.")]

    run(go())


def test_with_confirmations_off_only_the_end_of_the_session_asks(monkeypatch):
    async def go():
        async with pc(monkeypatch, confirmations=False) as app:
            assert (await app.ask("close this window")).confirms == []
            assert (await app.ask("go to sleep")).confirms == []
            for text in ("shut down", "restart", "sign out of windows"):
                assert len((await app.ask(text)).confirms) == 1

    run(go())


def test_the_clock_is_answered_here(monkeypatch):
    monkeypatch.setattr("freefall.today.time_now", lambda now=None: "It is 14:05.")

    async def go():
        async with pc(monkeypatch, mode="guide") as app:
            a = await app.ask("What time is it?")
            assert (a.lines, a.says, a.note, a.state) == ([], ["It is 14:05."], "It is 14:05", "done")

    run(go())


def test_the_battery_is_an_answer_too(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.said["system battery"] = "Battery 80 %, charging"
            a = await app.ask("how much battery do I have left?")
            assert (a.says, a.note) == (["Battery 80 %, charging"], "Battery 80 %, charging")

    run(go())


def test_a_dry_run_says_what_it_would_do(monkeypatch):
    async def go():
        async with pc(monkeypatch, mode="dry-run") as app:
            a = await app.ask("open notepad and type hello world")
            assert a.lines == ['open "notepad"', 'type "hello world"'] and a.confirms == []
            assert a.note == "Dry run: would open notepad, then type “hello world”"
            assert (await app.ask("shut down")).note == "Dry run: would shut down the computer"

    run(go())


def test_guide_mode_never_acts(monkeypatch):
    async def go():
        async with pc(monkeypatch, mode="guide") as app:
            for text in ("volume up", "open notepad", "copy"):
                a = await app.ask(text)
                assert a.lines == [] and a.state == "stopped"
                assert a.errors == [("instant", "Guide mode only shows. Switch to Background or Drive to run it.")]

    run(go())


def test_no_picture_is_needed_to_open_or_mute(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.held = "a password field shows"
            await app.state()
            while app.s.frames_held is None:
                await asyncio.sleep(0.01)
            for text, line in (("mute", "system mute on"), ("open calculator", 'open "calculator"')):
                a = await app.ask(text)
                assert (a.lines, a.state) == ([line], "done")
            # Keys do need one: they go to what the user cannot see checked.
            app.s.cfg.max_seconds = 0.3
            b = await app.ask("press tab")
            assert b.lines == [] and b.state == "stopped"

    run(go())


def test_the_first_step_that_fails_ends_the_rest(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.errors["system lock"] = "Windows did not answer in time. Try again in a moment"
            a = await app.ask("mute, lock the computer and open notepad")
            assert a.lines == ["system mute on", "system lock"] and a.state == "stopped"
            assert a.errors == [
                ("instant", "Sound off. Then it stopped: Windows did not answer in time. Try again in a moment.")
            ]

    run(go())


def test_several_presses_are_several_lines(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            a = await app.ask("press tab three times")
            assert a.lines == ["press tab"] * 3 and a.note == "Pressed Tab 3 times"

    run(go())


def test_a_shortcut_of_windows_itself_in_background(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            assert (await app.ask("press windows D")).lines == ["system desktop"]
            a = await app.ask("press windows R")
            assert a.lines == [] and "Background mode sends keys to one app only" in a.errors[0][1]

    run(go())


def test_a_client_without_the_capabilities_has_the_old_grammar(monkeypatch):
    seen = []
    planner(monkeypatch, 'done "ok"\n', seen=seen)

    async def go():
        async with pc(monkeypatch, capabilities=["draw"], config=MODEL) as app:
            for text in ("mute", "search for cats", "copy", "what time is it"):
                await app.ask(text)
            assert len(seen) == 4, "the model gets them as before"
            a = await app.ask("open notepad")
            assert a.lines == ['open "notepad"'] and a.note == 'instant: open "notepad" (ok)'

    run(go())


def test_private_mode_keeps_models_to_the_shared_app(monkeypatch):
    """A model may not take a picture of the whole screen or bring up another
    window in Private mode. The user may still ask for it."""
    caps = [c for c in CAPABILITIES if c != "ax.follow"]
    private = dict(capabilities=caps, target_app="Word", capture="app")

    async def go():
        async with pc(monkeypatch, **private) as app:
            for line in ("system screenshot", "system desktop", "system window next"):
                out = await app.s.brain().raw([line])
                assert out == [f"{line} (refused: not available here)"]
            assert await app.s.brain().raw(["system mute on"]) == ["system mute on (ok)"]
            assert (await app.ask("take a screenshot")).lines == ["system screenshot"]

    run(go())
