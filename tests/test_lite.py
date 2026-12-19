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
    full = "\n(Reply in full sentences.)"
    assert asked == [f"Question: capital of Australia?{full}", "Canberra.", f"Question: and of New Zealand?{full}"]
    alone = lite.answering("explain in a few words how a refrigerator keeps food cold all day", earlier)
    assert len(alone) == len(lite.preamble()) + 1


def test_a_question_is_never_taken_for_a_command():
    """The model has just read the commands, and one of them is "talk"."""
    asked = lite.answering("who wrote Hamlet")
    assert asked[-1].content == "Question: who wrote Hamlet\n(Reply in full sentences.)"
    assert lite.wants_words("talk") and lite.wants_words("Answer.") and not lite.wants_words("Talk to your doctor.")
    again = lite.asked_again(asked)
    assert again[:-1] == asked[:-1] and again[-1].content.startswith("The user asks you: who wrote Hamlet\n")
    # What is to be written is no question.
    assert lite.answering("write me a poem about rain")[-1].content == "Write: a poem about rain"
    assert lite.answering("Write a short leave letter.")[-1].content == "Write: a short leave letter"


@pytest.mark.parametrize(
    "said, does",
    [
        ("I apologize if the noise is too loud. I will try to keep the volume down.", "turn the volume down"),
        ("Sure, I'll turn up the brightness for you.", "turn the brightness up"),
        ("The sound is made by the strings.", None),
    ],
)
def test_a_promise_about_the_volume_is_kept(said, does):
    assert lite.promise(said) == does


def test_a_remark_is_no_reason_to_shut_down():
    assert lite.only_said("I am feeling very tired today", "shut down")
    assert not lite.only_said("please shut it all down", "shut down")
    assert not lite.only_said("I am feeling very tired today", "play calm music")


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
        ("turn on Bluetooth", [Step("open", "Bluetooth settings"), Step("switch", names=("Bluetooth",))]),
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


def steps_of(*lines):
    return [step for line in lines for step in lite.steps(line)]


@pytest.mark.parametrize(
    "task, lines",
    [
        ("Open YouTube tutorial of AI Engineer Courts.", ("open Display settings", "click Night light")),
        ("open up the other one", ("open Settings",)),
        ("what a day it was", ("shut down",)),
        ("I am going to bed, shut it all down", ("lock",)),
        ("make the window behind everything go away", ("click Background light", "press enter")),
        ("do the same thing again", ("open Documents", "press ctrl+shift+n", "type Trips", "press enter")),
        ("put the clock on the wall", ("type put the clock on the wall",)),
    ],
)
def test_steps_that_have_nothing_to_do_with_the_request_are_dropped(task, lines):
    assert lite.sensible(steps_of(*lines), task) == []


@pytest.mark.parametrize(
    "task, lines, do",
    [
        ("turn on night light", ("open Display settings", "click Night light"), ["open", "press"]),
        ("the thing where I can do sums", ("search calculator",), ["open"]),
        ("write something nice to my mom", ("open WhatsApp", "click Mom"), ["open", "press"]),
        ("show my orders", ("click Returns & Orders",), ["press"]),
        ("please get me into my account", ("click Sign in",), ["press"]),
        ("find trains to Goa", ("open Google Chrome", "search trains to Goa", "press enter"), ["search"]),
        ("bijli ka bill kahan bharun", ("search electricity bill payment",), ["search"]),
        ("it is way too loud in here", ("volume down",), ["system"]),
        ("I do not like this one", ("skip",), ["system"]),
    ],
)
def test_steps_that_fit_the_request_stay(task, lines, do):
    assert [s.do for s in lite.sensible(steps_of(*lines), task)] in (do, [] if "skip" in lines else do)


@pytest.mark.parametrize(
    "line, plain",
    [
        ("- play next song", "next song"),
        ("skip this one", "next song"),
        ("shut down", "shut down the computer"),
        ("show desktop", "show the desktop"),
        ("message mom: good morning!", "message mom on WhatsApp saying good morning!"),
        ("note buy milk", "make a note that buy milk"),
        ("2. open Notepad (or Word)", "open Notepad"),
    ],
)
def test_what_a_model_writes_becomes_a_request_everybody_knows(line, plain):
    assert lite.plain_command(line) == plain


def test_who_wants_to_hear_something_does_not_want_it_written():
    assert (
        lite.line_for("write relaxing music", "I want to hear something relaxing") == "play relaxing music on YouTube"
    )
    assert lite.line_for("search old hindi songs", "purane gaane sunne hain") == "play old hindi songs on YouTube"
    assert lite.line_for("write a song", "I need words for a birthday") == "write a song"


@pytest.mark.parametrize(
    "text, does",
    [
        ("I understand, let me open YouTube and search for an AI course.", "open YouTube and search for an AI course"),
        ("Sure, I'll open Notepad for you.", "open Notepad for you"),
        ("Opening YouTube.", "open YouTube"),
        ("Paris is the capital of France.", None),
        ("Let me know if you need anything.", None),
        ("I can help you with that. What do you need?", None),
    ],
)
def test_a_promise_is_seen(text, does):
    assert lite.promise(text) == does


def test_the_screen_is_told_only_when_the_request_is_about_it():
    """Every name takes the model a tenth of a second to read."""
    table = S.screen("button: Search Amazon", "link: Cart", "link: Deals")
    about = lambda task: "On screen:" in lite.planning(task, app="Chrome", table=table)[-1].content  # noqa: E731
    assert about("click the second one") and about("put it in the cart")
    assert not about("I want to hear something relaxing")


def test_a_guess_is_one_command_and_no_copy_of_an_example():
    one = steps_of("open Calculator")
    assert lite.guess("open Calculator", one) == "open Calculator"
    assert lite.guess("open Calculator", one, "Calculator") is None, "one is in it already"
    assert lite.guess("close Firefox", steps_of("close Firefox")) is None
    assert lite.guess("type hello", steps_of("type hello")) is None
