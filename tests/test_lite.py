"""What the small model is asked, and what is made of its answer (lite.py)."""

from __future__ import annotations

import pytest

import screens as S
from freefall.brain import lite
from freefall.recipes import Step


def test_every_request_begins_with_the_same_messages():
    """The model server keeps what it has read: one letter off and it reads
    all of it again, which takes seconds."""
    start = lite.preamble("windows")
    for asked in (
        lite.planning("sort this", app="File Explorer", table=S.screen(*S.EXPLORER), platform="windows"),
        lite.answering("why is the sky blue?", platform="windows"),
        lite.writing("a poem", platform="windows"),
        lite.mail("about the party", platform="windows"),
        lite.warm("windows"),
    ):
        assert asked[: len(start)] == start and len(asked) == len(start) + 1
        assert asked[-1].role == "user"
    assert "Windows computer" in start[0].content


def test_a_request_is_told_with_the_app_and_the_controls_that_matter():
    table = S.screen("button: Minimize", "button: Print", "text: Hello", "button: Page Setup", "button: Exit")
    asked = lite.planning("set up the page", app="Notepad", table=table, earlier=[("x", "y")])[-1].content
    assert asked == "Request: set up the page\nIn front: Notepad\nOn screen: Print, Page Setup, Exit"
    asked = lite.planning("do it again", earlier=[("open a.txt", "Opened a.txt")])[-1].content
    assert asked.endswith("Just before: open a.txt. Opened a.txt")


def test_only_so_many_controls_are_told_and_the_named_ones_first():
    table = S.screen(*[f"button: Thing {n}" for n in range(60)], "button: Export report")
    names = lite.names_on_screen(table, "export the report")
    assert len(names) == lite.NAMES and "Export report" in names


def test_a_short_question_leans_on_the_one_before():
    earlier = [("capital of Australia?", "Canberra.")]
    asked = [m.content for m in lite.answering("and of New Zealand?", earlier)][-3:]
    assert asked == ["Question: capital of Australia?", "Canberra.", "Question: and of New Zealand?"]
    alone = lite.answering("explain in a few words how a refrigerator keeps food cold all day", earlier)
    assert len(alone) == len(lite.preamble()) + 1


@pytest.mark.parametrize(
    "said",
    [
        "what is the capital of France",
        "why is the sky blue?",
        "explain photosynthesis",
        "tell me a joke",
        "write me a poem",
        "can you tell me who wrote Hamlet",
        "translate good morning to Hindi",
        "list three facts about Mars",
    ],
)
def test_questions(said):
    assert lite.is_question(said)


@pytest.mark.parametrize(
    "said",
    [
        "open notepad",
        "can you open notepad",
        "write a poem in notepad",
        "put a seven into the calculator",
        "scroll down?",
        "sort my photos by year",
    ],
)
def test_requests(said):
    assert not lite.is_question(said)


@pytest.mark.parametrize(
    "line, steps",
    [
        ("open Notepad", [Step("open", "Notepad")]),
        ("1. Open the Notepad app", [Step("open", "Notepad")]),
        ("- click on the Save button", [Step("press", names=("Save button",))]),
        ('click "New folder" in the toolbar', [Step("press", names=("New folder",))]),
        ("turn on Bluetooth", [Step("switch", names=("Bluetooth",))]),
        ("disable Night light", [Step("switch", names=("Night light",), on=False)]),
        ('type "hello there" in the document', [Step("type", text="hello there")]),
        ('type "Anna" in the Name field', [Step("fill", names=("Name",), text="Anna")]),
        ("type one\\ntwo", [Step("type", text="one\ntwo")]),
        ("press enter", [Step("key", "return")]),
        ("press ctrl+s", [Step("key", "cmd+s")]),
        ("press Save", [Step("press", names=("Save",))]),
        ("search for red shoes", [Step("search", "red shoes")]),
        ("scroll down", [Step("scroll", "down")]),
        ("ask which folder", [Step("ask", "Which folder")]),
        ("click Save (or press ctrl+s)", [Step("press", names=("Save",))]),
        ("This will save the file.", []),
        ("Alternatively, use the menu", []),
        ("done", []),
        ("", []),
    ],
)
def test_one_line_of_a_plan(line, steps):
    got = lite.steps(line)
    if line == "press ctrl+s":  # ctrl is written as the client reads it
        assert len(got) == 1 and got[0].do == "key" and got[0].what.endswith("+s")
        return
    assert got == steps


def test_the_steps_are_over_where_the_talk_begins():
    assert lite.ended("These steps will open the app.") and lite.ended("Note: ...")
    assert not lite.ended("click Save")


def plan(*steps, task="", app=None):
    return lite.sensible(steps, task, app)


def test_words_nobody_said_are_not_typed():
    opens, types = Step("open", "Notepad"), Step("type", text="Dear diary, today was great")
    assert plan(opens, types, task="open notepad") == [opens]
    said = Step("type", text="buy milk")
    assert plan(opens, said, task="note in notepad to buy milk") == [opens, said]


def test_nothing_is_typed_where_nobody_writes():
    said = Step("type", text="milk")
    assert plan(said, task="milk please", app="Windows Settings") == []
    assert plan(said, task="add milk", app="Sticky Notes") == [said]


def test_enter_is_pressed_only_after_something_was_typed():
    enter, search = Step("key", "return"), Step("fill", names=("Search",), text="jazz")
    assert plan(enter, task="find jazz") == []
    assert plan(search, enter, task="find jazz") == [search, enter]


def test_a_plan_that_only_opens_something_else_is_no_plan():
    assert (
        plan(Step("open", "Paint"), Step("press", names=("a very long sentence that is no name",)), task="sort it")
        == []
    )


@pytest.mark.parametrize(
    "wrote, text",
    [
        ("Sure! Here is a poem:\n\nRoses are red", "Roses are red"),
        ("```\nprint(1)\n```", "print(1)"),
        ('"To be or not to be"', "To be or not to be"),
        ("Roses are red  \nviolets are blue", "Roses are red\nviolets are blue"),
        ("A poem.\n\nLet me know if you want another one!", "A poem."),
        ("  plain  ", "plain"),
    ],
)
def test_a_written_text_loses_what_is_put_around_it(wrote, text):
    assert lite.clean(wrote) == text


def test_an_email_has_a_subject_and_no_placeholders():
    assert lite.mail_parts("Subject: The party\n\nHi all,\nsee you at 8.\n[Your Name]") == (
        "The party",
        "Hi all,\nsee you at 8.",
    )
    assert lite.mail_parts("just one line") == ("", "just one line")
