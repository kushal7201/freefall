"""Every phrase the Windows app suggests ("What can I say?", the panel's
chips) is one the brain knows, and the ones that say "instant" need no model."""

from __future__ import annotations

import datetime as dt
import json
import re
from pathlib import Path

import pytest

import screens as S
from freefall import (
    days,
    dictation,
    hinglish,
    lookup,
    luck,
    notes,
    phrases,
    recipes,
    small_talk,
    sums,
    text_tools,
    this_pc,
)
from freefall.audio.utterance import is_stop
from freefall.brain import lite
from freefall.server.session import _AGAIN

HELP = json.loads((Path(__file__).parent.parent / "clients/windows/app/help.json").read_text(encoding="utf-8"))
CAN = frozenset({"open", "system"})
NOW = (14, 20, 5)
# The app a phrase is said in, when it needs one.
APPS = {
    "rename this file to budget": "File Explorer",
    "reply that I am on my way": "WhatsApp",
    "make this bold": "Word",
}
APPS |= dict.fromkeys(("next slide", "previous slide", "start the slideshow"), "PowerPoint")


def way(said: str) -> str:
    """How the request is carried out, in the order of Session.start."""
    said = hinglish.to_english(said) or said
    app = APPS.get(said, "Google Chrome")
    table = S.screen(*S.YOUTUBE, app=app)
    if is_stop(said) or dictation.starts(said) or _AGAIN.match(said) or phrases.looks_it_up(said):
        return "instant"
    if notes.match(said) or small_talk.remembers(said) or small_talk.about_me(said, ""):
        return "fact"
    if recipes.match(said, app=app, table=table, now=NOW, can=CAN, first=True):
        return "job"
    if phrases.match(said, can=set(CAN), app=app, platform="windows"):
        return "instant"
    if job := recipes.match(said, app=app, table=table, now=NOW, can=CAN):
        return "writes" if recipes.writes(job) else "job"
    if sums.answer(said) or days.answer(said, dt.date(2026, 12, 19)) or luck.answer(said) or this_pc.match(said):
        return "fact"
    if text_tools.match(said):
        return "text"
    if small_talk.reply(said):
        return "talk"
    if lookup.query(said):
        return "lookup"
    if recipes.named(said, table):
        return "control"
    return "question" if lite.is_question(said) else "plan"


@pytest.mark.parametrize("said, instant", [(s, g.get("instant", False)) for g in HELP["groups"] for s in g["say"]])
def test_a_suggested_phrase_is_known(said, instant):
    found = way(said)
    assert found != "plan", "a small model would have to make something up"
    if instant:
        assert found in ("instant", "job", "control", "fact", "lookup"), found


@pytest.mark.parametrize("said", re.findall("“([^”]+)”", small_talk.CAN.split("The whole list")[0]))
def test_what_it_says_it_can_do_is_known(said):
    assert way(said) not in ("plan", "question")


@pytest.mark.parametrize(
    "said",
    [
        "undo",
        "open task manager",
        "open storage settings",
        "open Wi-Fi settings",
        "open network status settings",
        "google what is my ip",
    ]
    + ["close this window", "show the desktop", "open troubleshoot settings", "open Notepad", "google it"],
)
def test_what_an_answer_tells_to_say_is_known(said):
    assert way(said) in ("instant", "job"), way(said)


def test_the_chips_are_among_them():
    said = {s for g in HELP["groups"] for s in g["say"]}
    for chip in HELP["chips"]:
        assert chip["text"] in said or any(s.startswith(chip["fill"]) for s in said), chip
