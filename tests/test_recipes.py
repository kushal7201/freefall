"""Jobs known by heart: which words ask for which steps (recipes.py)."""

from __future__ import annotations

import pytest

import screens as S
from freefall import recipes
from freefall.recipes import Step

CAN = frozenset({"open", "system"})
NOON = (14, 20, 5)


def told(steps) -> str:
    """The steps in short: "open Colors settings | press Dark"."""
    if steps is None:
        return "-"
    parts = []
    for s in steps:
        words = (s.do, s.what, s.names[0] if s.names else "", s.text, "" if s.on else "OFF")
        parts.append(" ".join(w for w in words if w))
    return " | ".join(parts)


def match(text, app=None, rows=None, **kw):
    table = S.screen(*rows, app=app) if rows else None
    return recipes.match(text, app=app, table=table, now=NOON, can=CAN, **kw)


DARK = "open Colors settings | press Choose your color | press Dark"
LIGHT = "open Colors settings | press Choose your color | press Light"


@pytest.mark.parametrize(
    "said, app, steps",
    [
        ("turn on dark mode", None, DARK),
        ("dark mode please", None, DARK),
        ("Switch to light mode.", None, LIGHT),
        ("turn off dark mode", None, LIGHT),
        ("turn on night light", None, "open Display settings | switch Night light"),
        ("switch bluetooth off", None, "open Bluetooth settings | switch Bluetooth OFF"),
        ("check for updates", None, "open Windows Update settings | press Check for updates"),
        ("write a two line poem about rain in notepad", None, "open notepad | write a two line poem about rain"),
        ("open notepad and write a shopping list", None, "open notepad | write a shopping list"),
        ("write a short story about a dog in a new document", None, "open Word | write a short story about a dog"),
        ("write a haiku here", "Notepad", "write a haiku"),
        ("save this file as meeting notes", "Notepad", "key ctrl+shift+s | fill File name meeting notes | press Save"),
        (
            "save it as budget 2026 on the desktop",
            "Microsoft Word",
            "key f12 | fill File name %USERPROFILE%\\Desktop\\budget 2026 | press Save",
        ),
        (
            "create a folder named Trips in my documents folder",
            None,
            "open Documents | key ctrl+shift+n | type Trips | key return",
        ),
        ("make a folder called Bills", "File Explorer", "key ctrl+shift+n | type Bills | key return"),
        (
            "make a new folder called Taxes",
            "Chrome",
            "open Desktop | key ctrl+shift+n | type Taxes | key return",
        ),
        ("rename this file to invoice march", "File Explorer", "key f2 | type invoice march | key return"),
        (
            "replace every colour with color in this document",
            "Word",
            "key ctrl+h | fill Find what colour | fill Replace with color | press Replace All | close",
        ),
        ("email my boss that I am sick today", None, "mail to my boss saying that I am sick today"),
        ("send an email about the party", None, "mail about the party"),
        (
            "uninstall spotify",
            None,
            "open Apps & features settings | fill Search this list spotify | press spotify | press Uninstall",
        ),
    ],
)
def test_known_jobs(said, app, steps):
    assert told(match(said, app)) == steps


def test_an_email_address_goes_into_the_address_line():
    steps = match("write an email to kiran@example.com saying the report is ready")
    assert steps == (Step("mail", "saying that the report is ready", text="kiran@example.com"),)
    link = recipes.mail_link("kiran@example.com", "Report", "Hi,\nit is ready & done")
    assert link == "mailto:kiran@example.com?subject=Report&body=Hi%2C%0Ait%20is%20ready%20%26%20done"


@pytest.mark.parametrize(
    "said, app, who, what, opens",
    [
        ("tell Anna I will be 10 minutes late", "WhatsApp", "Anna", "I will be 10 minutes late", False),
        ("tell Family group dinner is at 8", "WhatsApp", "Family group", "Dinner is at 8", False),
        ("message mom that I reached home on whatsapp", "Notepad", "mom", "I reached home", True),
        ("send a message to Ravi Kumar saying happy birthday on telegram", None, "Ravi Kumar", "Happy birthday", True),
    ],
)
def test_a_message_names_who_and_what(said, app, who, what, opens):
    steps = match(said, app, S.WHATSAPP)
    assert [s.do for s in steps] == ["open"] * opens + ["chat", "fill", "key"]
    chat, fill, enter = steps[-3:]
    assert (chat.what, fill.text) == (who, what)
    assert not enter.sure, "Enter sends it, so the gate asks"


@pytest.mark.parametrize(
    "said, steps",
    [
        (
            "play some lofi beats on youtube",
            "open https://www.youtube.com/results?search_query=lofi+beats | pick lofi beats",
        ),
        ("watch cat videos", "open https://www.youtube.com/results?search_query=cat+videos | pick cat videos"),
        ("play shape of you on spotify", "open Spotify | fill search shape of you | key return | pick shape of you"),
        ("search for headphones here", "fill search headphones | key return"),
        ("fill in the name field with Kiran Rao", "fill name Kiran Rao"),
        ("reject all cookies", "press Reject all"),
        ("play the music", "-"),  # the key on the keyboard
        ("turn on dark mode", "-"),  # not one that goes before the instant commands
    ],
)
def test_jobs_that_go_further_than_the_instant_command(said, steps):
    assert told(match(said, "Google Chrome", first=True)) == steps


def test_a_search_is_for_the_app_that_has_a_place_for_it():
    assert told(match("search for jazz", "Spotify", ("field: What do you want to play?",), first=True)) == (
        "fill search jazz | key return"
    )
    assert match("search for jazz", "Google Chrome", ("field: Address and search bar",), first=True) is None
    assert match("search for jazz on google", "Spotify", ("field: Search",), first=True) is None


@pytest.mark.parametrize(
    "said, seconds, label, at",
    [
        ("set an alarm for 7 am tomorrow", 59995, "Alarm 07:00", "07:00"),
        ("wake me up at 6:30", 58195, "Alarm 06:30", "06:30"),
        ("remind me at 5 pm to call mom", 9595, "call mom", "17:00"),
        ("remind me to call mom at 5 pm", 9595, "call mom", "17:00"),
        ("set a reminder for 5", 9595, "Alarm 17:00", "17:00"),
    ],
)
def test_an_alarm_is_a_timer_until_then(said, seconds, label, at):
    timer, look = match(said)
    assert timer == Step("system", f'timer {seconds} "{label}"')
    assert at in look.what


@pytest.mark.parametrize(
    "said",
    [
        "what is the capital of France",
        "scroll down",
        "open the settings",
        "open notepad and write hello",  # the words themselves: an instant command
        "write me a poem",  # no place named
        "remove the background",
        "how do I change the font here",  # the app's, not Windows'
        "change the language of this document",
        "tell me a joke",
        "set an alarm for 25:00",
        "save as",
        "",
        "x" * 500,
        "turn on\ndark mode",
    ],
)
def test_anything_else_is_left_to_others(said):
    assert match(said) is None


def test_nothing_is_known_to_a_client_that_opens_nothing():
    assert recipes.match("turn on dark mode", can=frozenset()) is None


@pytest.mark.parametrize(
    "said, rows, do, name",
    [
        ("subscribe to this channel", S.YOUTUBE, "press", "Subscribe"),
        ("pause the video", S.YOUTUBE, "press", "Pause (k)"),
        ("make the video full screen", S.YOUTUBE, "press", "Full screen (f)"),
        ("open my resume", S.EXPLORER, "press", "resume-final.docx"),
        ("open the chat with mom", S.WHATSAPP, "press", "Mom"),
        ("click accept all", S.COOKIES, "press", "Accept all"),
        ("turn on bluetooth", S.BLUETOOTH, "switch", "Bluetooth"),
        ("turn off transparency effects", S.COLORS, "switch", "Transparency effects"),
        ("click the purple elephant", S.NOTEPAD, "press", "purple elephant"),  # said so: it looks for it
    ],
)
def test_a_request_that_names_a_control(said, rows, do, name):
    step = recipes.named(said, S.screen(*rows))
    assert (step.do, step.names[0]) == (do, name)


@pytest.mark.parametrize(
    "said, rows",
    [
        ("write a poem about a home", S.COLORS),
        ("what time is it in the settings", S.YOUTUBE),
        ("subscribe and then like the video", S.YOUTUBE),
        ("delete the projects folder", S.EXPLORER),  # never by a name alone
        ("sort this folder by date", S.EXPLORER),
    ],
)
def test_a_request_that_says_more_than_a_name(said, rows):
    assert recipes.named(said, S.screen(*rows)) is None


def test_yes_answers_only_a_dialog_that_is_open():
    dialog = {"dialog": "Replace it?"}
    assert recipes.named("yes", S.screen(("button: Yes", dialog), ("button: No", dialog))).names == ("Yes",)
    assert recipes.named("don't save", S.screen(("button: Don't Save", dialog))).names == ("Don't Save",)
    assert recipes.named("yes", S.screen("button: Yes")) is None


def test_the_pages_of_settings_are_complete():
    pages = recipes.pages()
    assert len(pages) >= 80 and len({p.name for p in pages}) == len(pages)
    assert recipes.page_for("my screen resolution").name == "Display"
    page, name = recipes.page_with("night light")
    assert (page.name, name) == ("Display", "Night light")
    assert recipes.page_with("the kitchen light") is None
