"""Commands that speech-to-text wrote down wrong (misheard.py). The readings
are what it wrote on a laptop."""

from __future__ import annotations

import pytest

from freefall import misheard, phrases

CAN = frozenset({"open", "system"})


@pytest.mark.parametrize(
    "heard, meant",
    [
        ("Clause this window", "close this window"),
        ("clothes the winter", "close this window"),
        ("take a screen short", "take a screenshot"),
        ("turn on dart mode", "turn on dark mode"),
        ("turn on dogma", "turn on dark mode"),
        ("volume app", "volume up"),
        ("surge for lofi beats", "search for lofi beats"),
        ("school down", "scroll down"),
        ("coffee that", "copy that"),
        ("safe this", "save this"),
        ("and do", "undo"),
    ],
)
def test_a_command_that_sounds_the_same_is_among_the_readings(heard, meant):
    assert meant in misheard.corrected(heard)
    assert misheard.believable(meant)


@pytest.mark.parametrize(
    "heard, app",
    [
        ("Brave Brother", "Brave"),
        ("not bad", "Notepad"),
        ("note pet", "Notepad"),
        ("calculate her", "Calculator"),
        ("what's up", "WhatsApp"),
        ("from", "Chrome"),
        ("world", "Word"),
        ("file explore", "File Explorer"),
        ("sitting", "Settings"),
    ],
)
def test_the_name_of_an_app_that_sounds_the_same(heard, app):
    assert misheard.app(heard) == app
    (step,) = phrases.match(f"open {heard}", can=CAN)
    assert (step.kind, step.text.lower()) == ("open", app.lower())


@pytest.mark.parametrize("name", ["Notepad", "Settings", "Audacity", "my notes", "Goa pictures", "GitHub Desktop"])
def test_a_name_that_is_one_stays(name):
    assert misheard.app(name) is None


@pytest.mark.parametrize(
    "reading",
    [
        "write now it is raining",
        "open to know you",
        "play the order",
        "search a nice day",
        "show what is it",
        "send castles",
    ],
)
def test_a_reading_that_takes_any_words_is_no_proof(reading):
    assert not misheard.believable(reading)


def test_nothing_is_read_into_a_long_sentence_or_an_empty_one():
    assert misheard.corrected("") == [] and misheard.corrected("so " * 20) == []
