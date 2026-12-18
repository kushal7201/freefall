from freefall.commands import Command, LineParser, Rejected, parse_all, parse_line


def cmd(line, **kw):
    p = parse_line(line, **kw)
    assert isinstance(p, Command), p
    return p


def test_numeric_bounds():
    for prefix in ("wait ", "click 0 0 x", "task activate ", "scroll 0 0 0 "):
        assert isinstance(parse_line(prefix + "9" * 5000), Rejected)
    assert cmd("move 2.5 3.5").args == {"x": 2, "y": 4}


def test_cut_off_quoted_text_is_rejected():
    for line in ('type "rm -rf ~/Doc', 'say "half', "type 'x", 'type "', 'done "all good', 'task add "x'):
        p = parse_line(line)
        assert isinstance(p, Rejected) and "unterminated" in p.reason, line
    assert cmd(r'type "say \"hi\""').args == {"text": 'say "hi"'}
    assert cmd("say 'it's fine'").args == {"text": "it's fine"}
    assert cmd("say don't stop").args == {"text": "don't stop"}


def test_basic_verbs():
    assert cmd("move 10 20").args == {"x": 10, "y": 20}
    assert cmd("click 5 6").args == {"x": 5, "y": 6, "button": "left", "count": 1}
    assert cmd("click 5 6 right x2").args == {"x": 5, "y": 6, "button": "right", "count": 2}
    assert cmd("double 1 2").verb == "double"
    assert cmd("drag 1 2 3 4").args == {"x1": 1, "y1": 2, "x2": 3, "y2": 4}
    assert cmd("scroll 100 200 0 300").args == {"x": 100, "y": 200, "dx": 0, "dy": 300}
    assert cmd('type "hello world"').args == {"text": "hello world"}
    assert cmd("press cmd+shift+t").args == {"keys": ["cmd", "shift", "t"]}
    assert cmd("press Enter").args == {"keys": ["return"]}
    assert cmd("hold shift").args == {"key": "shift", "modifier": True}
    assert cmd("release shift").args["key"] == "shift"
    assert cmd("wait 250").args == {"ms": 250}
    assert cmd("inspect 1 2 30 40").args == {"x": 1, "y": 2, "w": 30, "h": 40}
    assert cmd('say "on it"').args == {"text": "on it"}
    assert cmd('done "searched"').args == {"text": "searched"}
    assert cmd('note "remember"').args == {"text": "remember"}
    assert cmd('task add "buy milk"').args == {"op": "add", "text": "buy milk"}
    assert cmd("task activate 3").args == {"op": "activate", "id": 3}
    assert cmd("task done 3").args == {"op": "done", "id": 3}


def test_lenient_forms():
    assert cmd("- click 10, 20").args["x"] == 10
    assert cmd("1. click(10, 20)").args["y"] == 20
    assert cmd("`press cmd+l`").args["keys"] == ["cmd", "l"]
    assert cmd("click 10.6 20.2").args == {"x": 11, "y": 20, "button": "left", "count": 1}
    assert cmd("type “smart quotes”").args["text"] == "smart quotes"
    assert cmd('type "line\\nbreak \\"q\\""').args["text"] == 'line\nbreak "q"'
    assert cmd("press cmd + l").args["keys"] == ["cmd", "l"]
    assert cmd("hotkey cmd+t").verb == "press"
    assert cmd("doubleclick 3 4").verb == "double"


def test_prose_is_ignored():
    assert parse_line("I will open the browser now.") is None
    assert parse_line("Move the mouse to the search box") is None
    assert parse_line("Type the query into the box") is None
    assert parse_line("") is None
    assert parse_line("# comment") is None


def test_rejections():
    assert isinstance(parse_line("click 10"), Rejected)
    assert isinstance(parse_line("press cmd+notakey"), Rejected)
    assert isinstance(parse_line("wait 999999"), Rejected)
    assert isinstance(parse_line("click 2000 10", width=1280, height=800), Rejected)
    assert isinstance(parse_line("click 1 2 sideways"), Rejected)
    assert isinstance(parse_line("task activate abc"), Rejected)
    assert isinstance(parse_line('type ""'), Rejected)


def test_incremental_parser_emits_only_complete_lines():
    p = LineParser(width=1280, height=800)
    assert p.feed("click 1") == []
    assert p.feed("0 20\npre") and p.buffer == "pre"
    out = p.feed('ss return\ntype "a')
    assert [c.verb for c in out] == ["press"]
    out = p.feed('b"\n')
    assert out[0].args["text"] == "ab"
    assert p.flush() == []


def test_code_fences_and_flush():
    text = '```\nclick 1 2\npress return\n```\ndone "ok"'
    out = parse_all(text)
    assert [c.verb for c in out] == ["click", "press", "done"]
    assert [c.index for c in out] == [0, 1, 2]


# ------------------------------------------------------------------ system lines
def test_system_lines_are_read_and_written_one_way():
    for line, args, raw in (
        ("system volume up", {"what": "volume", "how": "up", "n": 10}, "system volume up 10"),
        ("System Volume Set 40%", {"what": "volume", "how": "set", "n": 40}, "system volume set 40"),
        ("system brightness down 5", {"what": "brightness", "how": "down", "n": 5}, "system brightness down 5"),
        ("system mute", {"what": "mute", "how": "toggle"}, "system mute toggle"),
        ("system media pause", {"what": "media", "how": "play"}, "system media play"),
        ("system window LEFT", {"what": "window", "how": "left"}, "system window left"),
        ("- system lock", {"what": "lock"}, "system lock"),
        ("system timer cancel", {"what": "timer", "how": "cancel"}, "system timer cancel"),
        (
            'system timer 600 "check the  oven"',
            {"what": "timer", "how": "start", "seconds": 600, "label": "check the oven"},
            'system timer 600 "check the oven"',
        ),
        ("system timer 90", {"what": "timer", "how": "start", "seconds": 90, "label": ""}, "system timer 90"),
    ):
        p = cmd(line)
        assert (p.verb, p.args, p.raw) == ("system", args, raw), line
        assert cmd(p.raw).args == args, "the written line reads back the same"


def test_a_malformed_system_line_never_becomes_another():
    for line in (
        "system volume",
        "system volume loud",
        "system volume set",
        "system volume set 101",
        "system volume up -5",
        "system mute maybe",
        "system window",
        "system lock the door",
        "system shutdown now",
        "system timer",
        "system timer 0",
        "system timer 86401",
        "system timer soon",
        'system timer 60 "oops',
        f'system timer 60 "{"x" * 81}"',
    ):
        assert isinstance(parse_line(line), Rejected), line
    for line in ("system", "system settings are open", "System restart required", "systems lock"):
        assert parse_line(line) is None, f"prose: {line}"


def test_system_lines_act_and_guide_never_sees_them():
    from freefall.commands import GUIDE_VERBS, MUTATING

    assert "system" in MUTATING and "system" not in GUIDE_VERBS


def test_a_quoted_text_comes_back_whole_whatever_quotes_are_in_it():
    from freefall.commands import quote_in_line

    for text in ('He said "hi"', "Say “google it” and wait", "„Hallo“, ‘x’", 'a\\b\n"c"\td', "“"):
        parsed = parse_line(f"type {quote_in_line(text)}")
        assert parsed.verb == "type", text
        straight = text.translate(str.maketrans("“”„‘’", '"""\'\''))
        assert parsed.args["text"] == straight
