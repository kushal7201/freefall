"""Jobs that take several steps, through a session of the Windows app
(pc_client.py) whose apps show the controls of screens.py. The small model is
a script. No network, no real input."""

from __future__ import annotations

import asyncio

import pytest

import screens as S
from freefall.providers import ollama_local
from freefall.providers.base import ProviderError, StreamTiming
from pc_client import CAPABILITIES, pc

SMALL = dict(provider="ollama:tiny:1b")


def run(coro):
    return asyncio.run(coro)


@pytest.fixture(autouse=True)
def soon(monkeypatch):
    """No test waits for a screen that will never come."""
    for name, seconds in dict(SETTLE_S=0.3, OPENED_S=0.6, FILLS_S=0.3, SHOWS_S=0.5, ASKS_S=0.3).items():
        monkeypatch.setattr(f"freefall.server.steps.{name}", seconds)


def small(monkeypatch, *replies, seen=None):
    """A small model on this computer that writes replies[i] on its i-th call."""
    calls = []

    async def sees(model, config):
        return False

    async def stream(self, messages, *, images=(), tools=(), max_tokens=300, stop=()):
        self.timing = StreamTiming()
        if messages[-1].content.startswith("Request: open the folder open the folder"):
            return  # read ahead of the first request
        calls.append(messages)
        if seen is not None:
            seen.append([m.content for m in messages])
        reply = replies[min(len(calls), len(replies)) - 1]
        if isinstance(reply, Exception):
            raise reply
        for word in reply.split(" "):
            yield word + " "

    monkeypatch.setattr(ollama_local, "sees", sees)
    monkeypatch.setattr(ollama_local.OllamaLocal, "stream", stream)
    return calls


def test_dark_mode_is_chosen_from_the_open_list(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.apps["colors settings"] = "Settings"
            app.screens["Settings"] = lambda a: S.rows(*(S.COLORS_OPEN if "press #5" in a.ran else S.COLORS))
            a = await app.ask("turn on dark mode")
            dark = next(n for n, row in enumerate(S.COLORS_OPEN, 1) if row[0] == "cell: Dark")
            assert a.lines == ['open "Colors settings"', "press #5", f"press #{dark}"]
            assert (a.state, a.errors, a.confirms) == ("done", [], [])

    run(go())


def test_a_switch_is_turned_only_when_it_is_the_other_way(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.apps["display settings"] = "Settings"
            app.screens["Settings"] = S.rows(*S.DISPLAY)
            a = await app.ask("turn on night light")
            assert a.lines == ['open "Display settings"', "press #4"]
            assert a.note == "Opened Settings. Turned on Night light"
            b = await app.ask("turn off night light")
            assert b.lines == ['open "Display settings"']
            assert b.note == "Opened Settings. Night light is already off"

    run(go())


def test_save_as_types_the_name_in_the_dialog_and_never_in_the_document(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.app = "Notepad"
            # The dialog comes up one look later than the shortcut.
            app.again = 0.1
            shown = []

            def screen(a):
                if "press ctrl+shift+s" in a.ran:
                    shown.append(1)
                return S.rows(*S.NOTEPAD, *S.SAVE_AS) if len(shown) > 1 else S.rows(*S.NOTEPAD)

            app.screens["Notepad"] = screen
            await app.look()
            a = await app.ask("save this file as meeting notes on the desktop")
            name = len(S.NOTEPAD) + 1
            assert a.lines[0] == "press ctrl+shift+s"
            assert a.lines[1] == f'type #{name} "%USERPROFILE%\\\\Desktop\\\\meeting notes"'
            assert a.lines[2] == f"press #{name + 3}" and len(a.lines) == 3
            assert (a.state, a.note) == ("done", "Saved as “meeting notes” in Desktop")

    run(go())


def test_a_file_name_with_no_place_for_it_is_not_typed_anywhere(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.app = "Notepad"
            app.screens["Notepad"] = S.rows(*S.NOTEPAD)  # the shortcut does nothing
            await app.look()
            a = await app.ask("save this as meeting notes")
            assert a.lines == ["press ctrl+shift+s"] and a.state == "stopped"
            assert a.errors == [
                ("steps", "Pressed Ctrl+Shift+S. Then it stopped: I could not find where to type File name.")
            ]

    run(go())


REPLACE = "Confirm Save As notes.txt already exists. Do you want to replace it?"


def test_what_the_app_asks_at_the_end_is_told_and_yes_answers_it(monkeypatch):
    asks = (
        ("button: Yes", {"dialog": REPLACE}),
        ("button: No", {"dialog": REPLACE}),
        ("text: notes.txt already exists.\r\nDo you want to replace it?", {"dialog": REPLACE}),
    )
    dialog = tuple((text, more | {"dialog": "Save As"}) for text, more in S.SAVE_AS)

    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.app = "Notepad"

            def screen(a):
                if f"press #{len(dialog) + 1}" in a.ran:
                    return S.rows(*S.NOTEPAD)
                if "press #4" in a.ran:
                    return S.rows(*dialog, *asks)
                return S.rows(*dialog) if "press ctrl+shift+s" in a.ran else S.rows(*S.NOTEPAD)

            app.screens["Notepad"] = screen
            await app.look()
            a = await app.ask("save this as notes")
            told = "Notepad asks: “notes.txt already exists. Do you want to replace it?” Say “Yes” or “No”."
            assert (a.state, a.note, a.says) == ("done", told, [told])
            b = await app.ask("yes")
            assert b.lines == [f"press #{len(dialog) + 1}"] and b.state == "done"

    run(go())


def test_a_poem_is_written_by_the_model_and_typed_without_a_question(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "Rain taps the glass,  \nthe street is a river.")
            app.screens["Notepad"] = S.rows(*S.NOTEPAD)
            a = await app.ask("write a two line poem about rain in notepad")
            assert a.lines == ['open "notepad"', 'type #1 "Rain taps the glass,\\nthe street is a river."']
            assert a.confirms == [], "a line break sends nothing in a document"
            assert a.note == "Opened Notepad. Wrote a two line poem about rain"
            assert calls[0][-1].content == "Write: a two line poem about rain"

    run(go())


def test_text_of_several_lines_still_asks_where_it_could_be_sent(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "Dear all,\nsee you at five.")
            app.app = "Chat"
            app.screens["Chat"] = S.rows("field: Type a message", "button: Emoji")
            await app.look()
            app.yes = False
            a = await app.ask("write a short invitation here")
            assert a.confirms == ['type #1 "Dear all,\\nsee you at five." (field "Type a message")']
            assert a.lines == [] and a.state == "stopped"

    run(go())


def test_the_first_result_is_played(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.screens["Google Chrome"] = S.rows(
                "button: Guide",
                "field: Search",
                "link: Sponsored lofi beats shop",
                "link: lofi beats",
                "link: lofi beats to relax and study to",
                "link: best lofi beats 2026",
            )
            a = await app.ask("play some lofi beats on youtube")
            assert a.lines == ['open "https://www.youtube.com/results?search_query=lofi+beats"', "press #5"]
            assert a.note == "Opened YouTube. Opened lofi beats to relax and study to"

    run(go())


def test_a_control_the_request_names_is_pressed_without_a_model(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "never asked")
            app.app = "YouTube"
            app.screens["YouTube"] = S.rows(*S.YOUTUBE)
            await app.look()
            a = await app.ask("subscribe to this channel")
            assert (a.lines, a.state) == (["press #5"], "done")
            assert calls == []

    run(go())


def test_the_models_plan_is_done_as_far_as_it_can_be_believed(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(
                monkeypatch,
                "1. open Calculator\n2. click Seven\n3. click Memory store\nThis will store 7.\nclick Close",
            )
            app.screens["Calculator"] = S.rows("button: Seven", "button: Memory store", "button: Close")
            a = await app.ask("put a seven into the memory of the calculator")
            assert a.lines == ['open "Calculator"', "press #1", "press #2"]
            assert a.note == "Opened Calculator. Pressed Seven. Pressed Memory store"

    run(go())


def test_a_plan_that_makes_no_sense_is_not_started(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "type I love you\npress enter")
            a = await app.ask("sort my photos by year")
            assert a.lines == [] and a.state == "stopped"
            assert a.errors[0][1].startswith("I did not understand “sort my photos by year”")

    run(go())


def test_a_question_is_answered_and_the_next_one_may_lean_on_it(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            seen = []
            small(monkeypatch, "Canberra is the capital of Australia.", "Wellington.", seen=seen)
            a = await app.ask("what is the capital of Australia?")
            assert (a.state, a.errors) == ("done", [])
            assert a.lines == ['answer "Canberra is the capital of Australia." @text'], "shown on a card"
            assert a.note == "Canberra is the capital of Australia."
            await app.ask("and of New Zealand?")
            assert seen[1][-3:] == [
                "Question: what is the capital of Australia?\n(Reply in full sentences.)",
                "Canberra is the capital of Australia.",
                "Question: and of New Zealand?\n(Reply in full sentences.)",
            ]

    run(go())


def test_a_command_that_comes_back_for_a_question_is_asked_again(monkeypatch):
    """ "talk" is what the model writes for a request that wants words, and it
    was shown as the answer."""

    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            seen = []
            small(monkeypatch, "talk", "Canberra is the capital of Australia.", seen=seen)
            a = await app.ask("what is the capital of Australia?")
            assert a.note == "Canberra is the capital of Australia." and len(seen) == 2
            assert not any("talk" in line for line in a.lines)
            small(monkeypatch, "answer", "talk")
            b = await app.ask("what is the capital of Australia?")
            assert b.state == "done" and b.note not in ("talk", "answer", "")

    run(go())


def test_dark_mode_needs_no_settings_where_the_app_switches_it(monkeypatch):
    """Two of the user's own settings and a word to the windows: at once, and
    no page to wait for."""

    async def go():
        async with pc(monkeypatch, config=SMALL, capabilities=[*CAPABILITIES, "system.theme"]) as app:
            small(monkeypatch, "turn on dark mode")
            for said, line in (
                ("turn on dark mode", "system theme dark"),
                ("dark mode off karo", "system theme light"),
                ("डार्क मोड चालू करो", "system theme dark"),
            ):
                a = await app.ask(said)
                assert (a.lines, a.state, a.confirms) == ([line], "done", []), said
                assert a.note == ("Dark mode is on" if line.endswith("dark") else "Light mode is on")

    run(go())


def test_a_sum_needs_no_model(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "never asked")
            a = await app.ask("what is 15% of 240?")
            assert (a.says, a.state, calls) == (["15 % of 240 = 36"], "done", [])

    run(go())


def test_a_model_that_fails_says_so(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, ProviderError("HTTP 500 from Ollama: out of memory", status=500))
            a = await app.ask("why is the sky blue?")
            assert a.state == "stopped" and a.lines == []
            assert len(a.errors) == 1 and a.errors[0][0] == "error"

    run(go())


def test_a_new_request_takes_the_place_of_one_that_waits_for_an_answer(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.yes = None  # nobody answers the question
            first = asyncio.create_task(app.ask("restart the computer"))
            await app.until(lambda ev: any(k == "confirm.request" for k, _ in ev))
            first.cancel()
            a = await app.ask("mute")
            assert (a.lines, a.state) == (["system mute on"], "done")
            assert not any(code == "bad_event" for code, _ in a.errors)
            assert "system restart" not in app.ran

    run(go())


def test_dry_run_says_the_steps_and_does_none(monkeypatch):
    async def go():
        async with pc(monkeypatch, "dry-run", config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.app = "Notepad"
            await app.look()
            a = await app.ask("save this as notes")
            assert a.lines == []
            assert a.note == "Dry run: would press Ctrl+Shift+S, then type “notes” into File name, then press Save"

    run(go())


def test_what_is_on_the_screen_is_told_from_its_text_and_controls(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            seen = []
            small(monkeypatch, "Notepad is open with a shopping list.", seen=seen)
            app.app = "Notepad"
            app.screens["Notepad"] = S.rows(*S.NOTEPAD)
            app.text["document"] = "milk, eggs and bread"
            await app.look()
            a = await app.ask("what's on my screen?")
            assert a.note == "Said what is on the screen" and a.errors == []
            told = seen[0][-1]
            assert "The app is Notepad." in told and "File; Edit" in told and "milk, eggs and bread" in told

    run(go())


def test_do_it_again_repeats_the_last_request(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            a = await app.ask("do it again")
            assert a.note == "There is nothing to do again yet."
            await app.ask("mute")
            await send_again(app, "again", "mute")
            assert app.ran == ["system mute on", "system mute on"]

    async def send_again(app, said, title):
        app.events.clear()
        from test_server import send

        await send(app.ws, "input.text.append", text=said)
        await app.until(
            lambda ev: any(k == "task.updated" and d["state"] == "done" and d["title"] == title for k, d in ev)
        )

    run(go())


def test_a_typed_stop_stops_and_is_no_task(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.yes = None
            first = asyncio.create_task(app.ask("restart the computer"))
            await app.until(lambda ev: any(k == "confirm.request" for k, _ in ev))
            first.cancel()
            app.events.clear()
            from test_server import send

            await send(app.ws, "input.text.append", text="stop")
            await app.until(lambda ev: any(k == "computer.label.updated" and d["label"] == "Paused" for k, d in ev))
            assert "system restart" not in app.ran and not app.s.turn_busy()
            assert not any(k == "task.updated" and d["title"] == "stop" for k, d in app.events)

    run(go())


def test_dictated_words_are_typed_until_the_user_ends_it(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "never asked")
            app.app = "Notepad"
            app.screens["Notepad"] = S.rows(*S.NOTEPAD)
            await app.look()
            a = await app.ask("dictate")
            assert a.says[0].startswith("Dictation is on.")
            for said in ("Open the window, it is warm", "new paragraph thanks", "scratch that"):
                await app.s.heard(said)
                await app.s.job
            assert app.ran == [
                'type #1 "Open the window, it is warm "',
                'type #1 "\\n\\nThanks "',
                "press control+z",
            ]
            await app.s.heard("stop dictating")
            await app.s.job
            assert app.s.dictating == 0.0
            await app.s.heard("mute")
            await app.s.job
            assert app.ran[-1] == "system mute on" and calls == []

    run(go())


def replace_dialog(after):
    """Notepad's Replace window; `after`: what comes up when all is replaced."""
    dialog = {"dialog": "Replace Find what: Replace with:"}
    rows = (
        ("field: Find what:", dialog),
        ("field: Replace with:", dialog),
        ("button: Replace All", dialog),
        ("button: Cancel", dialog),
    )

    def screen(app):
        if "press ctrl+h" not in app.ran or "press #4" in app.ran:
            return S.rows(*S.NOTEPAD)
        return S.rows(*rows, *(after if "press #3" in app.ran else ()))

    return screen


def test_replace_fills_both_fields_and_closes_the_dialog(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.app = "Notepad"
            app.screens["Notepad"] = replace_dialog(())
            await app.look()
            a = await app.ask("replace colour with color")
            assert a.lines == ["press ctrl+h", 'type #1 "colour"', 'type #2 "color"', "press #3", "press #4"]
            assert a.note == "Replaced every “colour” with “color”"

    run(go())


def test_a_message_that_comes_up_instead_is_told(monkeypatch):
    says = {"dialog": 'Notepad Cannot find "colour"'}
    after = (('text: Cannot find "colour"', says), ("button: OK", says))

    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "never asked")
            app.app = "Notepad"
            app.screens["Notepad"] = replace_dialog(after)
            await app.look()
            a = await app.ask("replace colour with color")
            assert a.lines[-1] == "press #3"
            assert a.says == ['Notepad asks: “Cannot find "colour"” Say “OK”.']

    run(go())


def test_small_talk_never_does_anything(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "open Display settings\nclick Night light")
            for said, word in (
                ("hello", "What can I do for you?"),
                ("what can you do?", "Try one of these"),
                ("thanks", "welcome"),
            ):
                a = await app.ask(said)
                assert (a.state, a.lines, calls) == ("done", [], []), said
                assert word in a.says[0]

    run(go())


def test_a_remark_gets_a_reply_and_no_plan(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            seen = []
            small(monkeypatch, "How about a walk?", seen=seen)
            a = await app.ask("I am bored")
            assert a.lines == ['answer "How about a walk?" @text'] and a.state == "done"
            assert seen[0][-1].startswith('Question: I say to you: "I am bored". What do you say back?\n')

    run(go())


def test_something_named_without_a_verb_is_answered(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            seen = []
            small(monkeypatch, "Paris", seen=seen)
            a = await app.ask("capital of France")
            assert a.lines == ['answer "Paris" @text'] and a.state == "done"
            assert seen[0][-1] == "Question: Tell me: capital of France\n(Reply in full sentences.)"

    run(go())


def test_yes_with_nothing_open_says_so(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "press enter")
            a = await app.ask("yes")
            assert (a.state, a.lines, calls) == ("done", [], [])
            assert a.says == ["All right. What shall I do? Nothing is waiting for an answer."]

    run(go())


def test_an_answer_that_is_a_plan_becomes_an_offer_to_look_it_up(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, "search best camera phone")
            a = await app.ask("best camera phone")
            assert a.lines == [r'answer "I do not know that well enough. Say \"google it\" and I look it up." @text']
            b = await app.ask("google it")
            assert b.lines == ['open "https://www.google.com/search?q=best+camera+phone"']

    run(go())


def test_what_changes_daily_is_looked_up_not_made_up(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "India won by 7 wickets.")
            a = await app.ask("who won the match yesterday?")
            assert a.lines == ['open "https://www.google.com/search?q=who+won+the+match+yesterday"']
            assert a.note == "Searched the web for “who won the match yesterday”" and calls == []

    run(go())


def test_a_fact_about_this_computer_is_read_from_it(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "You have 500 GB.")
            monkeypatch.setattr("freefall.this_pc.tell", lambda ask: f"told {ask[0]}")
            monkeypatch.setattr(type(app.s), "same_computer", True)
            app.s.memory = "Recent tasks (newest first): x"
            a = await app.ask("how much disk space do I have?")
            assert (a.says, a.lines, a.state, calls) == (["told disk"], [], "done", [])
            # A planner, which can be a hosted one, hears that it was told, not what.
            assert app.s.history[-1][1] == "told from this computer" and app.s.answers == []
            # Not for a client on another computer: this one's disk is not theirs.
            monkeypatch.setattr(type(app.s), "same_computer", False)
            b = await app.ask("how much disk space do I have?")
            assert b.lines == ['answer "You have 500 GB." @text']

    run(go())


def test_reading_aloud_takes_no_model_and_marks_the_card(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "never asked")
            app.text["selection"] = "Milk, eggs and bread."
            a = await app.ask("read this to me")
            assert a.lines == ['answer "Milk, eggs and bread." @aloud'] and calls == []
            assert a.note == "Read the selected text aloud"
            app.text["selection"] = None
            b = await app.ask("read this page aloud")
            assert b.state == "stopped" and b.errors[0][1].startswith("There is no text to read")

    run(go())


def test_notes_and_lists_are_kept_without_a_model(monkeypatch, tmp_path):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "open Notepad")
            monkeypatch.setattr("freefall.notes.folder", lambda: tmp_path)
            monkeypatch.setattr(type(app.s), "same_computer", True)
            app.s.memory = "Recent tasks (newest first): x"
            a = await app.ask("add milk and eggs to my shopping list")
            assert a.says == ["Added “milk” and “eggs” to your shopping list. 2 things on it."]
            b = await app.ask("open my shopping list")
            assert b.says == ["Shopping list:\n\n- milk\n- eggs"]
            assert (a.lines, b.lines, calls) == ([], [], [])
            assert "milk" not in str([h[1] for h in app.s.history]), "a planner hears nothing of what is in it"

    run(go())


def test_a_dry_run_keeps_no_note(monkeypatch, tmp_path):
    async def go():
        async with pc(monkeypatch, "dry-run", config=SMALL) as app:
            small(monkeypatch, "never asked")
            monkeypatch.setattr("freefall.notes.folder", lambda: tmp_path)
            monkeypatch.setattr(type(app.s), "same_computer", True)
            a = await app.ask("take a note: call the bank")
            assert a.says == ["Dry run: would add “Call the bank” to your notes"]
            assert list(tmp_path.iterdir()) == []

    run(go())


def test_what_the_user_tells_is_remembered_by_the_app(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            seen = []
            small(monkeypatch, "Try a lentil curry.", seen=seen)
            monkeypatch.setattr("freefall.server.steps.LEARNS_S", 0.2)
            off = await app.ask("remember that I am vegetarian")
            assert off.says[0].startswith("I did not keep that: Memory is off")
            # The app writes it down when the task begins, and sends its memory.
            app.s.memory = "Stated preferences: I am vegetarian | my name is Anna"
            on = await app.ask("remember that I am vegetarian")
            assert on.says[0].startswith("I will remember that.")
            me = await app.ask("my name is Anna")
            assert me.says[0].startswith("Nice to meet you, Anna. I will remember that.")
            assert (await app.ask("what is my name?")).says == ["You are Anna."]
            assert seen == [], "no model so far"
            await app.ask("what should I cook tonight?")
            assert (
                seen[-1][-1]
                == "Question: I am vegetarian; my name is Anna. what should I cook tonight?\n(Reply in full sentences.)"
            )
            mine = await app.ask("what is my favourite food?")
            assert mine.says[0].startswith("You have not told me.") and len(seen) == 1, "a model makes one up"
            await app.ask("why is the sky blue?")
            assert seen[-1][-1] == "Question: why is the sky blue?\n(Reply in full sentences.)"

    run(go())


def test_an_app_named_alone_is_opened_unless_the_screen_has_one(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            calls = small(monkeypatch, "never asked")
            app.apps["calendar"] = "Calendar"
            a = await app.ask("my calendar")
            assert (a.lines, a.note) == (['open "Calendar"'], "Opened Calendar")
            app.app = "Word"
            app.screens["Word"] = S.rows("button: Settings", "field: Page")
            await app.look()
            b = await app.ask("settings")
            assert b.lines == ["press #1"] and calls == []

    run(go())


def test_guide_mode_says_what_it_does_not_know(monkeypatch):
    async def go():
        async with pc(monkeypatch, "guide", config=SMALL) as app:
            calls = small(monkeypatch, "India won.")
            a = await app.ask("who won the match yesterday?")
            assert a.says[0].startswith("That changes from day to day") and (a.lines, calls) == ([], [])

    run(go())


def test_a_request_from_history_is_told_as_a_dry_run_and_is_no_task_of_the_user(monkeypatch):
    async def go():
        async with pc(monkeypatch, "dry-run", config=SMALL) as app:
            calls = small(monkeypatch, "Blue light scatters most.")
            a = await app.ask("turn on dark mode", replay=True)
            assert a.lines == [] and a.note.startswith("Dry run: would open Colors settings, then press")
            b = await app.ask("remember that I use Edge", replay=True)
            assert b.says == ["Dry run: would remember “I use Edge”"]
            c = await app.ask("dictate", replay=True)
            assert app.s.dictating == 0.0 and c.state in ("done", "stopped")
            d = await app.ask("why is the sky blue?", replay=True)
            assert d.note == "Blue light scatters most." and "Question: why is the sky blue?" in calls[-1][-1].content
            assert app.s.user_tasks == set()

    run(go())


def test_a_replay_outside_a_dry_run_gets_none_of_the_users_shortcuts(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as app:
            small(monkeypatch, 'done "nothing"')
            await app.s.start("turn on dark mode", user=False, preview=True)
            assert app.s.previewing is False
            await app.s.stop()

    run(go())
