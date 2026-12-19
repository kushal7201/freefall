"""What somebody said to Freefall in their first minutes with it, word for word
as it was understood, and what has to come of it. A small model on their own
computer had opened Settings and pressed Night light for a video, promised
what it did not do, and read its own prompt out."""

from __future__ import annotations

import asyncio

import pytest

import screens as S
from pc_client import pc
from test_steps_session import SMALL, small, soon  # noqa: F401  (the fixture is used by name)

CLEVER = dict(provider="ollama:freefall/gemma4-e2b:text")  # it is asked what a remark means, too

NIGHT_LIGHT = "open Display settings\nclick Night light"
TUBE = 'open "https://www.youtube.com/results?search_query='


def ask(monkeypatch, *said, reply=NIGHT_LIGHT, app="", config=SMALL):
    async def go():
        async with pc(monkeypatch, config=config) as client:
            calls = small(monkeypatch, *([reply] if isinstance(reply, str) else reply))
            names = {
                "display settings": "Settings",
                "note pad": "Notepad",
                "notepad": "Notepad",
                "brave": "Brave",
                "youtube": "Brave",
            }
            client.apps.update(names)
            client.screens["Settings"] = S.rows("checkbox: Night light", "button: Home")
            if app:
                client.app = app
                await client.look()
            out = [await client.ask(text) for text in said]
            return out[-1], calls

    return asyncio.run(go())


@pytest.mark.parametrize(
    "said, query",
    [
        ("Open a YouTube tutorial for AI engineer course.", "AI+engineer+course+tutorial"),
        ("I told you to open a YouTube tutorial for AI Engineer course.", "AI+Engineer+course+tutorial"),
        ("Open YouTube tutorial of AI Engineer Courts.", "AI+Engineer+Courts+tutorial"),
        ("AI engineer course ka YouTube tutorial kholo", "AI+engineer+course+tutorial"),
    ],
)
def test_a_tutorial_is_looked_for_on_youtube_and_no_model_is_asked(monkeypatch, said, query):
    a, calls = ask(monkeypatch, said)
    assert a.lines[0] == f'{TUBE}{query}"' and calls == []


@pytest.mark.parametrize(
    "said, line",
    [
        ("Open note pad.", 'open "note pad"'),
        ("You open Brave Brother?", 'open "Brave"'),
        ("Can you open brave?", 'open "brave"'),
        ("Notepad kholo", 'open "Notepad"'),
        ("नोटपैड खोलो", 'open "notepad"'),
        ("Close this window.", "system window close"),
        ("Clause this window.", "system window close"),
        ("awaaz thodi kam karo", "system volume down 5"),
    ],
)
def test_a_command_is_done_without_a_model(monkeypatch, said, line):
    a, calls = ask(monkeypatch, said)
    assert (a.lines, a.state, calls) == ([line], "done", [])


@pytest.mark.parametrize(
    "said", ["open up the thing with the engineer", "make the other stuff go there", "put it like yesterday"]
)
def test_a_plan_about_something_else_is_never_started(monkeypatch, said):
    a, calls = ask(monkeypatch, said)
    assert calls and a.lines == [] and a.state == "stopped"
    assert said in a.errors[0][1], "it says what it heard, so the user sees what went wrong"


def test_open_up_asks_what(monkeypatch):
    a, calls = ask(monkeypatch, "Open up.")
    assert a.lines == [] and calls == [] and a.says[0].startswith("Open what?")


def test_what_it_promises_is_done(monkeypatch):
    a, _ = ask(
        monkeypatch,
        "is there something about chess openings on youtube?",
        reply="I understand, let me open YouTube and search for chess openings.",
    )
    assert a.lines == [f'{TUBE}chess+openings"'] and a.says == []


def test_a_promise_about_something_else_is_not_shown(monkeypatch):
    a, _ = ask(
        monkeypatch, "what do you make of all that?", reply="Sure, let me open Settings and turn on night light."
    )
    assert "open" not in " ".join(a.lines[:-1]) and "let me open" not in " ".join(a.lines)


@pytest.mark.parametrize("reply", ["Open Brave Type TEXT press enter", "What is that noise?"])
def test_its_prompt_and_an_echo_are_no_answer(monkeypatch, reply):
    a, _ = ask(monkeypatch, "What is that noise?", reply=reply)
    shown = " ".join([*a.lines, *a.says])
    assert "TEXT" not in shown and "I do not know that well enough" in shown


def test_close_an_app_by_its_name(monkeypatch):
    monkeypatch.setattr(
        "freefall.this_pc.windows", lambda: [("New Tab - Brave", "brave"), ("Untitled - Notepad", "notepad")]
    )
    a, _ = ask(monkeypatch, "notepad band karo")
    assert a.lines == ['open "notepad"', "system window close"] and a.note == "Closed notepad"


def test_an_app_that_is_not_open_is_not_started_to_close_it(monkeypatch):
    monkeypatch.setattr("freefall.this_pc.windows", lambda: [("Untitled - Notepad", "notepad")])
    monkeypatch.setattr("freefall.server.session.Session.same_computer", True)
    a, _ = ask(monkeypatch, "close Chrome")
    assert a.lines == [] and "is not open" in a.errors[0][1]


def test_close_youtube_closes_its_tab_and_not_the_browser(monkeypatch):
    monkeypatch.setattr("freefall.this_pc.windows", lambda: [("Lofi beats - YouTube - Brave", "brave")])
    monkeypatch.setattr("freefall.server.session.Session.same_computer", True)
    a, _ = ask(monkeypatch, "close YouTube")
    assert a.lines[-1] == "press ctrl+w" and "system window close" not in a.lines


def test_one_command_it_is_not_sure_of_is_asked_back_and_yes_does_it(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=CLEVER) as client:
            small(monkeypatch, "open Calculator")
            client.apps["calculator"] = "Calculator"
            a = await client.ask("the one from the other day")
            assert a.lines == [] and a.says == ["Do you mean “open Calculator”? Say yes, or say it in other words."]
            b = await client.ask("haan")
            assert b.lines == ['open "Calculator"'] and b.state == "done"
            c = await client.ask("yes")
            assert c.lines == [], "it was asked once"

    asyncio.run(go())


def test_any_other_request_takes_the_question_back(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=CLEVER) as client:
            small(monkeypatch, "open Calculator")
            await client.ask("the one from the other day")
            await client.ask("scroll down")
            a = await client.ask("yes")
            assert a.lines == []

    asyncio.run(go())


@pytest.mark.parametrize(
    "said, reply, shown",
    [
        (
            "I need a letter for my boss about two days off",
            "write a short leave letter",
            "Dear Sir, I need two days off.",
        ),
        (
            "chutti ke liye kuch application type ka chahiye",
            "write leave application",
            "Dear Sir, I need two days off.",
        ),
    ],
)
def test_a_text_it_is_asked_for_is_written_on_the_card(monkeypatch, said, reply, shown):
    a, calls = ask(monkeypatch, said, reply=[reply, shown], config=CLEVER)
    assert a.state == "done" and shown in " ".join(a.lines) and len(calls) == 2
    what = reply.removeprefix("write ")
    assert calls[1][-1].content == f"Write: {what}", "the model writes what was understood, not what was heard"


@pytest.mark.parametrize("reply", ["unclear", "Unclear.", "none"])
def test_what_makes_no_sense_to_the_model_is_said_and_nothing_is_done(monkeypatch, reply):
    a, _ = ask(monkeypatch, "put so then the other which one", reply=reply)
    assert a.lines == [] and a.state == "stopped" and "I did not understand" in a.errors[0][1]


def test_the_history_keeps_what_the_user_said(monkeypatch):
    async def go():
        async with pc(monkeypatch, config=SMALL) as client:
            small(monkeypatch, NIGHT_LIGHT)
            client.apps["notepad"] = "Notepad"
            await client.ask("Notepad kholo")
            titles = {d["title"] for k, d in client.events if k == "task.updated"}
            assert titles == {"Notepad kholo"}

    asyncio.run(go())


@pytest.mark.parametrize(
    "said, reply, line",
    [
        ("it is way too loud in here", "volume down", "system volume down 10"),
        ("the screen is so dark I can hardly read", "brightness up", "system brightness up 10"),
        ("I can not stand this song", "next song", "system media next"),
    ],
)
def test_a_remark_can_be_a_request_for_a_model_that_understands(monkeypatch, said, reply, line):
    a, _ = ask(monkeypatch, said, reply=reply, config=CLEVER)
    assert a.lines == [line] and a.state == "done"


def test_a_remark_that_is_one_gets_words_back(monkeypatch):
    a, calls = ask(monkeypatch, "I am feeling very tired today", reply=["talk", "Take a break."], config=CLEVER)
    assert a.state == "done" and "Take a break." in " ".join(a.lines) and len(calls) == 2
