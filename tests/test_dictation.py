"""Words that turn dictation on and off, and how spoken marks are written."""

from __future__ import annotations

import pytest

from freefall import dictation


@pytest.mark.parametrize(
    "said", ["dictate", "Dictate.", "start dictation", "begin dictating", "take dictation", "type what I say"]
)
def test_it_starts(said):
    assert dictation.starts(said)


@pytest.mark.parametrize("said", ["dictate a letter to Sam", "type hello", "start the timer", "what is dictation"])
def test_it_does_not_start(said):
    assert not dictation.starts(said)


@pytest.mark.parametrize(
    "said", ["stop dictating", "Stop dictation.", "end dictation", "I'm done dictating", "stop typing"]
)
def test_it_stops(said):
    assert dictation.stops(said)


def test_a_sentence_about_stopping_is_typed():
    assert not dictation.stops("please stop dictating terms to us")


@pytest.mark.parametrize(
    "said, typed",
    [
        ("hello there", "hello there "),
        ("Dear Sam, new line thanks for the flowers", "Dear Sam\nThanks for the flowers "),
        ("First point. New paragraph. second point", "First point\n\nSecond point "),
        ("one comma two comma three full stop", "one, two, three. "),
        ("how are you question mark", "how are you? "),
        ("for a period of two weeks", "for a period of two weeks "),
        ("new line", "\n"),
        ("", ""),
    ],
)
def test_spoken_marks(said, typed):
    assert dictation.written(said) == typed


def test_taking_back():
    assert dictation.takes_back("scratch that") and dictation.takes_back("Undo that.")
    assert not dictation.takes_back("delete that file")
