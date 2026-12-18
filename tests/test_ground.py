"""Finding the control a person means by its name (ground.py)."""

from __future__ import annotations

import pytest

import screens as S
from freefall import ground


@pytest.mark.parametrize(
    "said, rows, name",
    [
        ("the save button", S.SAVE_AS, "Save"),
        ("cancel", S.SAVE_AS, "Cancel"),
        ("new folder", S.SAVE_AS, "New folder"),
        ("dark", S.COLORS_OPEN, "Dark"),
        ("colours", S.COLORS, "Colors"),
        ("full screen", S.YOUTUBE, "Full screen (f)"),
        ("fullscreen", S.YOUTUBE, "Full screen (f)"),
        ("pause", S.YOUTUBE, "Pause (k)"),
        ("subscribe", S.YOUTUBE, "Subscribe"),
        ("mom", S.WHATSAPP, "Mom"),
        ("the chat with anna", S.WHATSAPP, "Anna"),
        ("family", S.WHATSAPP, "Family group"),
        ("reject", S.COOKIES, "Reject all"),
        ("projects folder", S.EXPLORER, "Projects"),
        ("budget", S.EXPLORER, "budget.xlsx"),
        ("the trip plan file", S.EXPLORER, "trip plan.docx"),
        ("minimise", S.NOTEPAD, "Minimize"),  # one letter off
        ("File", S.NOTEPAD, "File"),
    ],
)
def test_a_control_is_found_by_what_people_call_it(said, rows, name):
    found = ground.find(said, S.screen(*rows))
    assert found is not None and found.name == name


@pytest.mark.parametrize(
    "said, rows",
    [
        ("banana", S.NOTEPAD),
        ("", S.NOTEPAD),
        ("the", S.NOTEPAD),
        ("accept cookies", ("button: Cookies", "button: Accept")),  # two fit alike
        ("photo", ("button: Photo 1", "button: Photo 2")),
    ],
)
def test_no_answer_is_better_than_the_wrong_control(said, rows):
    assert ground.find(said, S.screen(*rows)) is None


def test_the_same_name_twice_is_the_first_one():
    found = ground.find("close", S.screen("button: Close", "button: Close", "button: Open"))
    assert found.n == 1


def test_an_open_menu_or_dialog_is_on_top():
    found = ground.find("save", S.screen("button: Save", ("button: Save", {"layer": "dialog"})))
    assert found.n == 2


def test_texts_and_controls_that_cannot_be_used_are_no_answer():
    table = S.screen("text: Save", "window: Save", ("button: Save", {"enabled": False}))
    assert ground.find("save", table) is None
    assert ground.find("save", None) is None


def test_a_switch_is_wanted_where_a_link_has_the_same_words():
    rows = ("link: Night light settings", ("checkbox: Night light", {"value": "off"}))
    assert ground.find("night light", S.screen(*rows), want="switch").n == 2
    assert ground.find("bluetooth", S.screen(*S.BLUETOOTH), want="switch").name == "Bluetooth"


def test_where_to_type():
    assert ground.field(S.screen(*S.SAVE_AS), ["File name"]).name == "File name:"
    assert ground.field(S.screen(*S.NOTEPAD)).name == "Text Editor", "the only one there is"
    assert ground.field(S.screen(*S.WHATSAPP)) is None, "two, and nobody said which"
    assert ground.field(S.screen(*S.WHATSAPP), search=True).name == "Search or start a new chat"
    dialog = {"dialog": "Replace"}
    replacing = S.screen(*S.NOTEPAD, ("field: Find what:", dialog), ("field: Replace with:", dialog))
    assert ground.field(replacing).name == "Text Editor", "the boxes of a dialog are not where one writes"
    page = S.screen("document: Contact us", "field: Your name", app="Google Chrome")
    assert ground.field(page).name == "Your name", "a page is no place to write"
    assert ground.field(S.screen("document: News", app="Google Chrome")) is None
    browser = S.screen("field: Address and search bar", "field: Search Amazon")
    assert ground.field(browser, search=True).name == "Search Amazon"
    assert ground.field(S.screen("button: Save"), search=True) is None


@pytest.mark.parametrize(
    "value, on",
    [
        ("on", True),
        ("1", True),
        ("True", True),
        ("off", False),
        ("0", False),
        ("", None),
        (None, None),
        ("Light", None),
    ],
)
def test_whether_a_switch_is_on(value, on):
    assert ground.is_on({"role": "checkbox", "title": "Bluetooth", "value": value}) is on


def test_names_are_compared_as_people_read_them():
    assert ground.plain("Save (Ctrl+S)…") == "save"
    assert ground.plain("Log in") == ground.plain("Sign in") == ground.plain("login")
    assert ground.close("e-mail", "Email") == 1.0
    assert ground.close("photos", "Photo") > ground.SURE
    assert ground.close("cat", "Dog") < 0.5
