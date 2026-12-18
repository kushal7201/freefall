"""Instant phrases for a client that opens apps and runs `system` lines
(phrases.py): what people say, the lines it becomes, and what stays a task.

Pure tables. How the lines run is in test_instants_session.py.
"""

from __future__ import annotations

import pytest

from freefall import instant, phrases
from freefall.commands import Command, parse_line
from freefall.spoken import duration, number, percent, tight, wording

CAN = frozenset({"open", "system"})


def lines(text, app="Notepad", can=CAN, platform="windows", **kw):
    """The command lines of `text`, each step's after the other, or None.
    `open` with an address to fall back on is shown as `name -> address`."""
    steps = phrases.match(text, can=can, platform=platform, app=app, **kw)
    if steps is None:
        return None
    out = []
    for step in steps:
        if step.kind == "clock":
            out.append("clock " + step.text)
        elif step.kind == "open" and step.site:
            out.append(f"{step.text} -> {step.site}")
        elif step.kind == "open":
            out.append(step.text + (" ?" if step.maybe else ""))
        else:
            out += instant.plan(step, 1000, 800)
    return out


SYSTEM = {
    # volume
    "volume up": "volume up 10",
    "Volume up.": "volume up 10",
    "turn up the volume": "volume up 10",
    "Turn the volume up, please.": "volume up 10",
    "turn it up": "volume up 10",
    "Hey Freefall, turn it up a bit": "volume up 5",
    "turn the volume down a little bit": "volume down 5",
    "can you turn the volume down a lot?": "volume down 25",
    "increase the volume by 20%": "volume up 20",
    "raise the volume by twenty percent": "volume up 20",
    "lower the volume": "volume down 10",
    "set the volume to 40": "volume set 40",
    "Set the volume to 40%.": "volume set 40",
    "set volume to forty percent": "volume set 40",
    "set my computer volume at forty five": "volume set 45",
    "volume 30": "volume set 30",
    "volume to fifty percent": "volume set 50",
    "turn the volume up to 60": "volume set 60",
    "turn the volume down to a quarter": "volume set 25",
    "turn the volume all the way up": "volume set 100",
    "max volume": "volume set 100",
    "volume to the max": "volume set 100",
    "put the volume at half": "volume set 50",
    "louder": "volume up 10",
    "a bit louder": "volume up 5",
    "a little louder please": "volume up 5",
    "make it louder": "volume up 10",
    "much quieter": "volume down 25",
    "it's too loud": "volume down 10",
    "turn the music down": "volume down 10",
    "more volume": "volume up 10",
    "volume down by a lot": "volume down 25",
    # mute
    "mute": "mute on",
    "Mute.": "mute on",
    "mute the sound": "mute on",
    "mute my computer": "mute on",
    "turn off the sound": "mute on",
    "turn the sound off": "mute on",
    "unmute": "mute off",
    "un-mute": "mute off",
    "turn the sound back on": "mute off",
    "unmute the speakers": "mute off",
    # brightness
    "brightness up": "brightness up 10",
    "increase the brightness": "brightness up 10",
    "set brightness to 70 percent": "brightness set 70",
    "turn the screen brightness down by 30": "brightness down 30",
    "dim the screen": "brightness down 10",
    "dim the screen a bit": "brightness down 5",
    "make the screen brighter": "brightness up 10",
    "brighter": "brightness up 10",
    "the screen is too bright": "brightness down 10",
    "full brightness": "brightness set 100",
    # music
    "play": "media play",
    "pause": "media play",
    "pause the music": "media play",
    "resume the video": "media play",
    "play the music": "media play",
    "next song": "media next",
    "play the next song": "media next",
    "skip this song": "media next",
    "Next track, please": "media next",
    "previous song": "media previous",
    "go back to the last song": "media previous",
    "stop the music": "media stop",
    # windows
    "minimize": "window minimize",
    "minimise this window": "window minimize",
    "maximize the window": "window maximize",
    "maximize it": "window maximize",
    "restore the window": "window restore",
    "close this window": "window close",
    "close the app": "window close",
    "close notepad": "window close",
    "snap left": "window left",
    "snap this window to the right": "window right",
    "move the window to the left side": "window left",
    "switch window": "window next",
    "switch windows": "window next",
    "next window": "window next",
    "go back to the previous window": "window next",
    "show the desktop": "desktop",
    "show desktop": "desktop",
    "minimize everything": "desktop",
    "minimize all windows": "desktop",
    # screenshot, power, battery
    "take a screenshot": "screenshot",
    "Take a screen shot.": "screenshot",
    "screenshot": "screenshot",
    "capture my screen": "screenshot",
    "take a screenshot of my screen": "screenshot",
    "lock": "lock",
    "lock the computer": "lock",
    "lock my PC": "lock",
    "lock the screen": "lock",
    "go to sleep": "sleep",
    "put the computer to sleep": "sleep",
    "restart": "restart",
    "restart the computer": "restart",
    "reboot my laptop": "restart",
    "shut down": "shutdown",
    "Shut down the computer.": "shutdown",
    "shut my laptop down": "shutdown",
    "turn off the computer": "shutdown",
    "power off": "shutdown",
    "sign out": "signout",
    "log off": "signout",
    "sign out of windows": "signout",
    "battery": "battery",
    "battery level": "battery",
    "what's my battery percentage?": "battery",
    "how much battery do I have left?": "battery",
    "is my laptop charging": "battery",
    # timers
    "set a timer for 10 minutes": "timer 600",
    "Set a 10-minute timer.": "timer 600",
    "set a timer for ten minutes please": "timer 600",
    "start a timer for an hour and a half": "timer 5400",
    "timer 5 minutes": "timer 300",
    "five minute timer": "timer 300",
    "set a timer for five": "timer 300",
    "set a timer for 1 hour and 30 minutes": "timer 5400",
    "set a timer for 10 minutes for the pasta": 'timer 600 "The pasta"',
    "set a 20 minute timer called laundry": 'timer 1200 "Laundry"',
    "remind me in half an hour to call Sam": 'timer 1800 "Call Sam"',
    "Remind me to call Sam in half an hour.": 'timer 1800 "Call Sam"',
    "in ten minutes remind me to check the oven": 'timer 600 "Check the oven"',
    "remind me in 20 minutes": 'timer 1200 "Reminder"',
    "wake me up in 45 minutes": 'timer 2700 "Wake up"',
    "set a reminder for 2 hours to drink water": 'timer 7200 "Drink water"',
    "cancel the timer": "timer cancel",
    "stop my timer": "timer cancel",
}


@pytest.mark.parametrize("text, line", SYSTEM.items())
def test_what_people_say_to_the_computer_itself(text, line):
    assert lines(text) == ["system " + line]
    assert isinstance(parse_line("system " + line), Command), "the line is one the client reads"


PRESSES = {
    "copy": "control+c",
    "Copy that.": "control+c",
    "copy the selected text": "control+c",
    "paste": "control+v",
    "paste it here": "control+v",
    "cut": "control+x",
    "select all": "control+a",
    "Select everything.": "control+a",
    "save": "control+s",
    "save the file": "control+s",
    "undo": "control+z",
    "undo that": "control+z",
    "redo": "control+y",
    "print": "control+p",
    "print this page": "control+p",
    "open a new window": "control+n",
    "new document": "control+n",
    "full screen": "f11",
    "go full screen": "f11",
    "exit full screen": "f11",
    "reset the zoom": "control+0",
    "zoom in": "control+=",
    "zoom out": "control+-",
    "next tab": "control+tab",
    "scroll to the top": "control+home",
    "go to the bottom of the page": "control+end",
    "press enter": "return",
    "hit escape": "escape",
    "press the escape key": "escape",
    "press control c": "control+c",
    "press ctrl and shift and t": "control+shift+t",
    "press page down": "pagedown",
    "press the down arrow": "down",
    "press f 5": "f5",
}


@pytest.mark.parametrize("text, chord", PRESSES.items())
def test_keys_of_every_app(text, chord):
    assert lines(text) == ["press " + chord]


def test_a_key_pressed_several_times():
    assert lines("press tab three times") == ["press tab"] * 3
    assert lines("hit the down arrow 5 times") == ["press down"] * 5
    assert lines("press backspace twice") == ["press delete"] * 2
    assert lines("press tab 200 times") is None


BROWSER = {
    "close this tab": "control+w",
    "close tab": "control+w",
    "reopen the last closed tab": "control+shift+t",
    "reopen closed tab": "control+shift+t",
    "new tab": "control+t",
    "refresh": "control+r",
    "refresh the page": "control+r",
    "go back": "alt+left",
    "find on this page": "control+f",
    "go to tab 3": "control+3",
    "switch to the second tab": "control+2",
    "go to the last tab": "control+9",
    "open an incognito window": "control+shift+n",
    "bookmark this page": "control+d",
    "go to the address bar": "control+l",
}


@pytest.mark.parametrize("text, chord", BROWSER.items())
def test_browser_keys_only_in_a_browser(text, chord):
    assert lines(text, app="Google Chrome") == ["press " + chord]
    assert lines(text, app="Word") is None
    assert lines(text, app=None) is None


def test_keys_of_file_explorer():
    assert lines("refresh", app="File Explorer") == ["press f5"]
    assert lines("make a new folder", app="File Explorer") == ["press control+shift+n"]
    assert lines("make a new folder", app="Word") is None
    assert lines("open a private window", app="Mozilla Firefox") == ["press control+shift+p"]


def test_windows_own_shortcuts_become_commands_that_work_in_background():
    assert lines("press windows D") == ["system desktop"]
    assert lines("press the windows key and L") == ["system lock"]
    assert lines("press alt tab") == ["system window next"]
    assert lines("press alt f4") == ["system window close"]
    assert lines("press windows e") == ["File Explorer"]
    # Without system commands the keys go out as they were asked for.
    assert lines("press alt tab", can={"open"}) == ["press option+tab"]


OPEN = {
    "open notepad": "notepad",
    "Open Notepad.": "Notepad",
    "Could you open the calculator for me?": "calculator",
    "launch Visual Studio Code": "Visual Studio Code",
    "open up paint": "paint",
    "start excel": "excel",
    "switch to chrome": "chrome",
    "bring up the task manager": "task manager",
    "go to downloads": "downloads",
    "open my downloads folder": "downloads",
    "show me my pictures": "pictures",
    "open settings": "settings",
    "open photos": "photos",
    "open this pc": "this pc",
    "open the Blender app": "Blender",
    "open notepad++": "notepad++",
    "open C:\\Users\\me\\Projects": "C:\\Users\\me\\Projects",
    "notepad": "notepad",
    "switch to Blender": "Blender",
    "switch to Godot": "Godot ?",
    "start Krita": "Krita ?",
}


@pytest.mark.parametrize("text, name", OPEN.items())
def test_apps_and_folders(text, name):
    assert lines(text) == [name]


SITES = {
    "open youtube": "YouTube -> https://www.youtube.com/",
    "Open You Tube.": "YouTube -> https://www.youtube.com/",
    "go to gmail": "Gmail -> https://mail.google.com/",
    "youtube": "YouTube -> https://www.youtube.com/",
    "open whatsapp": "WhatsApp -> https://web.whatsapp.com/",
    "take me to wikipedia": "Wikipedia -> https://www.wikipedia.org/",
    "switch to spotify": "Spotify -> https://open.spotify.com/",
    "open google": "https://www.google.com/",
    "open google maps": "https://www.google.com/maps",
    "open the netflix website": "https://www.netflix.com/",
    "go to example.com": "https://example.com",
    "go to example dot com": "https://example.com",
    "open github.com/trending": "https://github.com/trending",
    "visit news.ycombinator.com": "https://news.ycombinator.com",
}


@pytest.mark.parametrize("text, where", SITES.items())
def test_sites(text, where):
    assert lines(text) == [where]


G = "https://www.google.com/search?q="
SEARCHES = {
    "search for cats": G + "cats",
    "Search for the best pizza in Naples.": G + "the+best+pizza+in+Naples",
    "google how to delete a page in word": G + "how+to+delete+a+page+in+word",
    "search the web for usb cables": G + "usb+cables",
    "search google for cheap flights": G + "cheap+flights",
    "do a google search for cheap flights": G + "cheap+flights",
    "look up the capital of Peru": G + "the+capital+of+Peru",
    "look the score up online": G + "the+score",
    "search for salt and pepper": G + "salt+and+pepper",
    "search for cars for sale": G + "cars+for+sale",
    "search cute dogs": G + "cute+dogs",
    "show me pictures of the Eiffel Tower": "https://www.google.com/search?tbm=isch&q=the+Eiffel+Tower",
    "search for 100% cotton & linen": G + "100%25+cotton+%26+linen",
    "look up lofi beats on youtube": "https://www.youtube.com/results?search_query=lofi+beats",
    "search youtube for lofi beats": "https://www.youtube.com/results?search_query=lofi+beats",
    "play lofi beats on YouTube": "https://www.youtube.com/results?search_query=lofi+beats",
    "open youtube and search for lofi": "https://www.youtube.com/results?search_query=lofi",
    "open youtube, then search for lofi": "https://www.youtube.com/results?search_query=lofi",
    "go to amazon and search for usb cables": "https://www.amazon.com/s?k=usb+cables",
    "search wikipedia for Ada Lovelace": "https://en.wikipedia.org/w/index.php?search=Ada+Lovelace",
    "search for running shoes on amazon": "https://www.amazon.com/s?k=running+shoes",
    "directions to the airport": "https://www.google.com/maps/dir/?api=1&destination=the+airport",
    "get directions to Big Ben from Paddington": (
        "https://www.google.com/maps/dir/?api=1&destination=Big+Ben&origin=Paddington"
    ),
    "show me Paris on google maps": "https://www.google.com/maps/search/?api=1&query=Paris",
    "weather in Paris": G + "weather+paris",
    "what's the weather like in New Delhi tomorrow?": G + "weather+new+delhi+tomorrow",
    "how's the weather today": G + "weather+today",
    "will it rain tomorrow": G + "will+it+rain+tomorrow",
}


@pytest.mark.parametrize("text, address", SEARCHES.items())
def test_web_searches_go_to_the_right_address(text, address):
    assert lines(text) == [address]
    assert isinstance(parse_line(f'open "{address}"'), Command), "an address the client opens"


def test_search_stays_in_an_app_that_has_its_own():
    for app in ("Outlook", "File Explorer", "Spotify", "WhatsApp"):
        assert lines("search for the invoice", app=app) is None
        assert lines("search the web for the invoice", app=app) == [G + "the+invoice"]
    assert lines("search for the invoice", app="Google Chrome") == [G + "the+invoice"]


def test_other_scripts_fit_in_an_address():
    (hindi,) = lines("search for लोफी संगीत पढ़ाई करने के लिए रात में")
    assert hindi.startswith(G) and len(hindi) <= 200
    assert isinstance(parse_line(f'open "{hindi}"'), Command)


@pytest.mark.parametrize(
    "text, want",
    [
        ("what time is it", "time"),
        ("What time is it?", "time"),
        ("what's the time", "time"),
        ("tell me the time", "time"),
        ("what day is it", "date"),
        ("What day is it today?", "date"),
        ("what's the date today", "date"),
        ("what is today's date", "date"),
    ],
)
def test_the_clock(text, want):
    assert lines(text) == ["clock " + want]


SEVERAL = {
    "open notepad and type hello world": ["notepad", 'type "hello world"'],
    "Open Notepad and write hello world.": ["Notepad", 'type "hello world"'],
    "open notepad, type hello world and press enter": ["notepad", 'type "hello world"', "press return"],
    "open notepad then type hello then press enter twice": ["notepad", 'type "hello"', "press return", "press return"],
    "Open Notepad. Type hello world.": ["Notepad", 'type "hello world"'],
    "mute and lock the computer": ["system mute on", "system lock"],
    "select all and copy": ["press control+a", "press control+c"],
    "select all, copy and paste": ["press control+a", "press control+c", "press control+v"],
    "open notepad and calculator": ["notepad", "calculator"],
    "open chrome and go to youtube": ["chrome", "YouTube -> https://www.youtube.com/"],
    "open chrome and search for cats": ["chrome", G + "cats"],
    "open edge and go to bing.com and search for cats": [
        "edge",
        "https://bing.com",
        "https://www.bing.com/search?q=cats",
    ],
    "open notepad type hello": ["notepad", 'type "hello"'],
    "search for salt and pepper and lock the computer": [G + "salt+and+pepper", "system lock"],
    "pause the music and take a screenshot": ["system media play", "system screenshot"],
    "open chrome and open a new tab": ["chrome", "press control+t"],
    "set the volume to 20 and play": ["system volume set 20", "system media play"],
}


@pytest.mark.parametrize("text, want", SEVERAL.items())
def test_several_in_one_sentence_run_in_order(text, want):
    assert lines(text) == want


TASKS = [
    # parts that are no command by themselves
    "open notepad and write a poem about the sea",
    "take a screenshot and send it to Sam",
    "open spotify and search for jazz",
    "search for jazz on spotify",
    "go to youtube and play the first video",
    "play the first one on youtube",
    "show me pictures of my trip",
    "open youtube and click the first video",
    "search for cats and open the first result",
    "copy this and paste it in a new email",
    "mute and tell me a joke",
    "turn up the volume and brightness",
    "type hello and save",
    "type salt and pepper",
    # words that look like a command
    "open the second link",
    "open the last email",
    "open the file menu",
    "open the email from Sam",
    "open a new project in Visual Studio",
    "go to the next page of results",
    "go to settings",
    "go to the checkout",
    "go to line 40",
    "switch to dark mode",
    "switch to the second tab",
    "switch to full screen mode in the video",
    "start recording",
    "start a new game",
    "start over",
    "play some jazz",
    "play despacito",
    "next",
    "next one",
    "bring it up",
    "way to go",
    "close it",
    "close",
    "close all windows",
    "minimize chrome",
    "lock the door",
    "lock the aspect ratio",
    "shut down in 10 minutes",
    "shut down the server",
    "restart the download",
    "sleep in on sunday",
    "log out of gmail",
    "sign out of my google account",
    "mute the microphone",
    "mute this conversation",
    "mute notifications",
    "volume of a sphere",
    "what is the volume of a sphere",
    "set the volume to 150",
    "set the volume of the video to 40",
    "make the text brighter",
    "make it darker",
    "take a screenshot of the second monitor",
    "battery saver on",
    "set a timer",
    "set a timer for lunch",
    "set an alarm for 7",
    "remind me to call Sam",
    "remind me tomorrow to call Sam",
    "what time is it in Tokyo",
    "what time does the store close",
    "what day is the meeting",
    "save it to my downloads",
    "save as pdf",
    "copy the link to this page",
    "paste the second paragraph",
    "print two copies",
    "press the save button",
    "hit the gym",
    "hit 5",
    "press on",
    "search this page for cats",
    "search my documents for the invoice",
    "search for it",
    "look up",
    "look at the weather report he sent",
    "find the cheapest flight",
    "google",
    "how do I get to the settings",
    "what is the weather channel",
    "write a letter to my landlord",
    "write me a poem",
    "write python that prints hello",
    "translate this to Hindi",
    "summarize this page",
    "brightness",
    "the sound of music",
    "volume",
    "time",
    "open",
    "please",
    "",
    "open notepad\ntype hello",
]


@pytest.mark.parametrize("text", TASKS)
def test_tasks_stay_tasks(text):
    got = lines(text, app="Google Chrome" if "tab" not in text else "Word")
    if text == "google":  # the site's name alone
        assert got == ["https://www.google.com/"]
    else:
        assert got is None


def test_a_call_and_a_web_page_have_their_own_mute_and_log_out():
    for app in ("Zoom Workplace", "Microsoft Teams", "Discord"):
        assert lines("mute", app=app) is None and lines("unmute", app=app) is None
        assert lines("mute the computer", app=app) == ["system mute on"]
    assert lines("log out", app="Google Chrome") is None
    assert lines("log out of windows", app="Google Chrome") == ["system signout"]


def test_what_cannot_be_done_says_so():
    (step,) = phrases.match("press ctrl alt delete", can=CAN, platform="windows")
    with pytest.raises(instant.InstantError, match="only from the keyboard"):
        instant.plan(step, 100, 100)
    (step,) = phrases.match("set a timer for 30 hours", can=CAN)
    with pytest.raises(instant.InstantError, match="24 hours"):
        instant.plan(step, 100, 100)
    (step,) = phrases.match("remind me in 5 minutes to " + "water the plants " * 10, can=CAN)
    assert isinstance(parse_line("system " + step.text), Command) and step.text.endswith('…"')


def test_each_part_needs_its_capability():
    assert lines("lock the computer", can={"open"}) is None
    assert lines("what time is it", can={"open"}) is None
    assert lines("search for cats", can={"system"}) is None
    assert lines("open notepad and lock the computer", can={"open"}) is None
    assert lines("copy", can={"system"}) == ["press control+c"]
    # A client that says neither has the grammar it had.
    for text in ("lock the computer", "search for cats", "copy", "open notepad and type hi", "what time is it"):
        assert lines(text, can=()) is None
    assert lines("open notepad", can=()) == ["notepad"] and lines("scroll down", can=()) == ["scroll 500 400 0 360"]


def test_the_grammar_every_client_has_still_works():
    assert lines("scroll down") == ["scroll 500 400 0 360"]
    assert lines("page up") == ["scroll 500 400 0 -680"]
    assert lines("type hello world") == ['type "hello world"']
    assert lines('type "copy"') == ['type "copy"']
    assert lines("type thank you") == ['type "thank you"']
    assert lines("again", last_scroll=(10.0, 0, 360), now=12.0) == ["scroll 500 400 0 360"]
    assert lines("type " + "word " * 200) == ['type "' + ("word " * 200).strip() + '"']


def test_mac_keys_for_a_mac_client_that_says_open():
    assert lines("copy", platform="macos", can={"open"}) == ["press cmd+c"]
    assert lines("redo", platform="macos", can={"open"}) == ["press cmd+shift+z"]
    assert lines("redo", platform="linux") == ["press control+shift+z"]


@pytest.mark.parametrize(
    "said, plain, fixed",
    [
        ("Hey Freefall, could you please open Notepad for me?", "open Notepad for me?", "open notepad"),
        ("ok so um, open YouTube, thanks!", "open YouTube", "open youtube"),
        ("I want you to lock the computer right now", "lock the computer right now", "lock the computer"),
        ("type thank you", "type thank you", "type"),
        ("Volume to 50%.", "Volume to 50%.", "volume to 50 percent"),
        ("please", "please", "please"),
    ],
)
def test_politeness_goes_and_the_words_stay(said, plain, fixed):
    assert (wording(said), tight(said)) == (plain, fixed)


def test_numbers_and_lengths_of_time():
    assert [number(x) for x in ("40", "forty five", "a hundred", "one hundred and five", "two five", "x")] == [
        40,
        45,
        100,
        105,
        None,
        None,
    ]
    assert [percent(x) for x in ("40%", "forty percent", "half", "max", "101", "2.5")] == [40, 40, 50, 100, None, None]
    said = {
        "10 minutes": 600,
        "half an hour": 1800,
        "an hour and a half": 5400,
        "two and a half hours": 9000,
        "1 hour 30 minutes": 5400,
        "1h30": 5400,
        "90 sec": 90,
        "a quarter of an hour": 900,
        "a couple of minutes": 120,
        "5": None,
        "minutes": None,
        "10 minutes 2 hours": None,
        "ten": None,
    }
    assert {k: duration(k) for k in said} == said
