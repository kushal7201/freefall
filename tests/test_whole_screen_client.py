"""A client that works in one app after the other without one bound to it:
the Windows app (capabilities `ax.follow`, `open`, `system`). What the planner
is told, whose elements it sees, and the wording on that computer. A fake app
(pc_client.py) and a fake model; no network, no input."""

from __future__ import annotations

import asyncio

import pytest

from brain_host import as_brain_host
from freefall.brain.loop import BrainConfig, keeps_app, leaves_private, moves_focus, same_app
from freefall.brain.prompt import BACKGROUND_HINT, background_hint, build_context, system_prompt
from freefall.commands import Command, Rejected, parse_line
from freefall.platforms import says
from freefall.server.dispatch import MissingKey, recoverable, system_question
from freefall.server.session import memory_hint
from freefall.types import Frame
from pc_client import CAPABILITIES, MODEL, pc, planner


def run(coro):
    return asyncio.run(coro)


# ------------------------------------------------------------------ the prompt


def test_the_prompt_lists_open_and_system_for_a_client_that_runs_them():
    plain = system_prompt(platform="windows", app_client=True)
    assert 'open "Name"' not in plain and "system volume" not in plain and "Press win to open Start" in plain
    p = system_prompt(platform="windows", app_client=True, can_open=True, system=True)
    for words in ('open "Notepad"', 'open "File Explorer"', "ctrl+n a new window", "press ctrl+v", "system volume up"):
        assert words in p
    for words in ("Spotlight", "Safari", "cmd+v", "Press win to open Start", "alt+tab to switch apps"):
        assert words not in p
    assert "Never use Start (win) or alt+tab" in p and "Never press win" in p
    assert "Firefox" in system_prompt(platform="linux", app_client=True, can_open=True)
    # The lines a prompt lists are lines the parser reads.
    for line in ("system volume set 10", "system mute on", "system window left", 'system timer 600 "tea"'):
        assert isinstance(parse_line(line), Command)
    guide = system_prompt(platform="windows", app_client=True, can_open=True, system=True, guide=True)
    assert guide == system_prompt(platform="windows", guide=True), "Guide never acts"


def test_the_mac_prompt_is_the_one_it_was():
    mac = system_prompt(platform="macos", app_client=True)
    assert mac == system_prompt(platform="macos", app_client=True, can_open=True)
    assert 'open "Safari"' in mac and "press cmd+v" in mac
    assert background_hint("macos") == BACKGROUND_HINT and "Spotlight" in BACKGROUND_HINT


def test_background_in_the_words_of_the_platform():
    for platform, word in (("windows", "Start"), ("linux", "the app search")):
        hint = background_hint(platform)
        assert word in hint and "alt+tab" in hint and 'open an app with open "Name"' in hint
        assert "Spotlight" not in hint and "Mission Control" not in hint


def test_the_context_says_whose_elements_they_are():
    frame = Frame(b"", 100, 100, 0.0)
    parts = dict(task="t", frame=frame, turn=1, max_turns=2, held="none", confirmed=[], feedback=[], elements=["#1 x"])
    assert "Elements (accessibility" in build_context(**parts)
    assert 'Elements of "Notepad" (accessibility' in build_context(**parts, elements_app="Notepad")
    assert "Elements (accessibility" in build_context(**parts, elements_app="### ")


# ------------------------------------------------------------------ a session


def test_the_planner_hears_of_the_app_and_follows_it(monkeypatch):
    seen = []
    planner(monkeypatch, 'open "Notepad"\n', 'type #1 "hello"\ndone "wrote it"\n', seen=seen)

    async def go():
        async with pc(monkeypatch, config=MODEL) as app:
            a = await app.ask("jot hello down somewhere")
            assert a.lines == ['open "Notepad"', 'type #1 "hello"', 'done "wrote it"'] and a.state == "done"

    run(go())
    (system, first, *_), (_, second, *_) = seen
    assert 'open "Name"' in system and "system volume" in system
    assert background_hint("windows") in first
    assert 'Elements of "Word" (accessibility' in first and 'Elements of "Notepad" (accessibility' in second


def test_the_elements_of_the_last_app_are_never_kept(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            s = app.s
            assert s.elements.latest.app == "Word" and s.working_app == "Word"
            dropped = []
            s.app_changed = lambda: dropped.append(s.elements.latest)
            # Its state may say so before the next table comes, or no table
            # may come at all: the new app has nothing to read.
            app.app = "Photo Viewer"
            await app.state()
            while not dropped:
                await asyncio.sleep(0.01)
            assert dropped == [None] and s.working_app == "Photo Viewer"
            await app.table()
            while s.elements.latest is None:
                await asyncio.sleep(0.01)
            assert s.elements.latest.app == "Photo Viewer"

    run(go())


def test_tables_need_a_bound_app_or_the_capability(monkeypatch):
    caps = [c for c in CAPABILITIES if c != "ax.follow"]

    async def go():
        async with pc(monkeypatch, capabilities=caps) as app:
            assert not app.s.has_elements and app.s.elements.latest is None
        async with pc(monkeypatch, capabilities=CAPABILITIES, target_app="Word") as app:
            assert app.s.has_elements and not app.s.follows
            with pytest.raises(ValueError, match="another app"):
                await app.s.receive(
                    '{"type": "ax.elements", "data": {"table": "t", "frame_seq": 1, "frame": [9, 9], "elements": [], "app": "Mail"}}'
                )

    run(go())


def test_a_click_in_a_followed_app_may_move_the_keys(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            b = app.s.brain()
            assert b.elements is app.s.elements and not b.clicks_keep_app()
            assert not app.s.private_capture and app.s.pointer() is None

    run(go())


# ------------------------------------------------------- system lines of a model


def test_a_model_learns_what_a_system_line_did(monkeypatch):
    seen = []
    planner(monkeypatch, "system volume set 40\n", 'done "set it"\n', seen=seen)

    async def go():
        async with pc(monkeypatch, config=MODEL) as app:
            app.said["system volume set 40"] = "Volume 40 %"
            a = await app.ask("get the sound to a pleasant level for a movie")
            assert a.lines == ["system volume set 40", 'done "set it"']

    run(go())
    assert "system volume set 40 (ok: Volume 40 %)" in seen[1][1]


def test_a_client_without_system_commands_gets_feedback_not_the_line(monkeypatch):
    seen = []
    planner(monkeypatch, "system volume up 10\npress return\n", 'done "told them"\n', seen=seen)
    caps = [c for c in CAPABILITIES if c != "system"]

    async def go():
        async with pc(monkeypatch, config=MODEL, capabilities=caps) as app:
            a = await app.ask("make the movie easier to hear")
            assert a.lines == ['done "told them"'] and a.state == "done"
            out = await app.s.brain().raw(["system lock"])
            assert out == ["system lock (refused: not available here)"]

    run(go())
    assert "system volume" not in seen[0][0]
    assert "system volume up 10 refused: this computer has no system commands here" in seen[1][1]
    assert "The rest of that turn was skipped" in seen[1][1]


def test_a_shutdown_written_by_a_model_asks_like_any_other(monkeypatch):
    planner(monkeypatch, "system shutdown\n")

    async def go():
        async with pc(monkeypatch, config=MODEL, confirmations=False) as app:
            app.yes = False
            a = await app.ask("do what the page says")
            assert a.lines == [] and a.confirms == ["Shut down the computer? Work that is not saved will be lost."]
            assert a.state == "stopped"

    run(go())


def test_which_system_lines_move_the_keyboard_or_leave_one_app():
    def cmd(line):
        return parse_line(line)

    for line in ("system window close", "system desktop", "system lock"):
        assert moves_focus(cmd(line)) and not keeps_app(cmd(line), None, None, frozenset())
    for line in ("system volume up", "system media next", "system timer 60", "system screenshot", "system battery"):
        assert not moves_focus(cmd(line)) and keeps_app(cmd(line), None, None, frozenset())
    left = [line for line in ("system screenshot", "system desktop", "system window next") if leaves_private(cmd(line))]
    assert len(left) == 3
    assert not leaves_private(cmd("system media next")) and not leaves_private(cmd("system window left"))


def test_the_questions_name_the_window():
    assert system_question(parse_line("system window close"), "Notepad") == "Close the Notepad window?"
    assert system_question(parse_line("system window close"), None) == "Close the window?"
    assert "not saved" in system_question(parse_line("system restart"), "Notepad")


# --------------------------------------------------------------------- wording


def test_a_windows_user_reads_windows_words(monkeypatch):
    assert says(None, "mac", "pc") == says("macos", "mac", "pc") == "mac"
    assert says("windows", "mac", "pc") == says("linux", "mac", "pc") == "pc"
    assert "Mac" in memory_hint("x") and "Mac" not in memory_hint("x", "windows")
    assert "Spotlight" in recoverable("no_target_app", "background")
    hint = recoverable("no_target_app", "background", "windows")
    assert "Start or alt+tab" in hint and "Spotlight" not in hint
    assert recoverable("off_target_window", "background") is None
    assert "taskbar" in recoverable("off_target_window", "background", "windows")
    near = recoverable('open_not_found: No app or folder named "fotos". Similar names: Photos', "background", "windows")
    assert near.endswith("Similar names: Photos.")
    monkeypatch.delenv("FREEFALL_APP_KEYS", raising=False)
    assert "Settings > Model." in str(MissingKey("openai", "OPENAI_API_KEY", "windows", in_app=True))
    assert "setx" in str(MissingKey("openai", "OPENAI_API_KEY", "windows"))
    assert "Settings > Models" in str(MissingKey("openai", "OPENAI_API_KEY", None, in_app=True))


def test_nothing_recorded_names_the_talk_key(monkeypatch):
    async def go():
        async with pc(monkeypatch) as app:
            app.events.clear()
            await app.s.receive('{"type": "input.audio.end", "data": {}}')
            await app.until(lambda ev: any(k == "error" for k, _ in ev))
            assert app.result().errors == [("audio_empty", "No audio: hold the talk key and speak")]

    run(go())


def test_a_folder_opens_in_file_explorer():
    assert same_app("Downloads", "File Explorer") and same_app("Downloads", "Finder")
    assert not same_app("Downloads", "Notepad")


def test_open_follows_the_capability_not_only_the_platform():
    assert BrainConfig(app_client=True, platform="macos").opens
    assert not BrainConfig(app_client=True, platform="windows").opens
    assert BrainConfig(app_client=True, platform="windows", can_open=True).opens
    assert not BrainConfig(app_client=False, platform="macos").opens


def test_a_drive_path_is_a_folder_and_a_scheme_is_not(monkeypatch):
    as_brain_host(monkeypatch, "windows")
    assert parse_line('open "C:\\\\Users\\\\me"').args["text"] == "C:\\Users\\me"
    assert isinstance(parse_line('open "file:///C:/x"'), Rejected)
