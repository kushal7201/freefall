"""Every phrase the Windows app suggests ("What can I say?", the panel's
chips) is one the brain knows, and the ones that say "instant" need no model."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

import screens as S
from freefall import dictation, phrases, recipes, sums, text_tools
from freefall.audio.utterance import is_stop
from freefall.brain import lite
from freefall.server.session import _AGAIN

HELP = json.loads((Path(__file__).parent.parent / "clients/windows/app/help.json").read_text(encoding="utf-8"))
CAN = frozenset({"open", "system"})
NOW = (14, 20, 5)
# The app a phrase is said in, when it needs one.
APPS = {"rename this file to budget": "File Explorer", "reply that I am on my way": "WhatsApp"}


def way(said: str) -> str:
    """How the request is carried out, in the order of Session.start."""
    app = APPS.get(said, "Google Chrome")
    table = S.screen(*S.YOUTUBE, app=app)
    if is_stop(said) or dictation.starts(said) or _AGAIN.match(said):
        return "instant"
    if recipes.match(said, app=app, table=table, now=NOW, can=CAN, first=True):
        return "job"
    if phrases.match(said, can=set(CAN), app=app, platform="windows"):
        return "instant"
    if job := recipes.match(said, app=app, table=table, now=NOW, can=CAN):
        return "writes" if recipes.writes(job) else "job"
    if sums.answer(said):
        return "sum"
    if text_tools.match(said):
        return "text"
    if recipes.named(said, table):
        return "control"
    return "question" if lite.is_question(said) else "plan"


@pytest.mark.parametrize("said, instant", [(s, g.get("instant", False)) for g in HELP["groups"] for s in g["say"]])
def test_a_suggested_phrase_is_known(said, instant):
    found = way(said)
    assert found != "plan", "a small model would have to make something up"
    if instant:
        assert found in ("instant", "job", "control"), found


def test_the_chips_are_among_them():
    said = {s for g in HELP["groups"] for s in g["say"]}
    for chip in HELP["chips"]:
        assert chip["text"] in said or any(s.startswith(chip["fill"]) for s in said), chip
