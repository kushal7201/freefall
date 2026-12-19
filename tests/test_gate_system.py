"""`system` lines that stop the computer, end the session or close a window
ask by a rule: whatever the score, the platform and the wording around them.
The rest runs unasked and without a decider call."""

from __future__ import annotations

import asyncio

import pytest

from brain_host import as_brain_host
from freefall.commands import parse_line
from freefall.decide.fake import FakeDecider
from freefall.safety.gate import SafetyGate

ASKS = ["system sleep", "system restart", "system shutdown", "system signout", "system window close"]
ALWAYS = ["system restart", "system shutdown", "system signout"]
RUNS = [
    "system volume set 100",
    "system mute on",
    "system brightness down",
    "system media next",
    "system window minimize",
    "system window next",
    "system desktop",
    "system screenshot",
    "system lock",
    "system battery",
    "system theme dark",
    'system timer 60 "delete the files"',
    "system timer cancel",
]


@pytest.mark.parametrize("platform", ["macos", "windows", "linux"])
@pytest.mark.parametrize("line", ASKS)
def test_what_loses_work_asks_whatever_the_score(monkeypatch, platform, line):
    as_brain_host(monkeypatch, platform)
    decider = FakeDecider({"risk": 0})
    v = asyncio.run(SafetyGate(decider, platform=platform).check(parse_line(line), context="Task: nothing risky"))
    assert v.action == "confirm" and not decider.calls  # a rule, not a score
    off = SafetyGate(FakeDecider({"risk": 0}), platform=platform, confirmations=False)
    v = asyncio.run(off.check(parse_line(line)))
    assert v.action == ("confirm" if line in ALWAYS else "allow"), line


@pytest.mark.parametrize("line", RUNS)
def test_the_rest_runs_without_a_question_or_a_call(monkeypatch, line):
    as_brain_host(monkeypatch, "windows")
    decider = FakeDecider({"risk": 4})
    v = asyncio.run(SafetyGate(decider, platform="windows").check(parse_line(line), context="Task: delete everything"))
    assert v.action == "allow" and not decider.calls


def test_a_no_is_a_no(monkeypatch):
    as_brain_host(monkeypatch, "windows")

    async def no(cmd, verdict):
        return False

    gate = SafetyGate(FakeDecider({"risk": 0}), platform="windows", live=True, confirm=no)
    v = asyncio.run(gate.check(parse_line("system shutdown")))
    assert v.action == "deny" and "not confirmed" in v.reason
