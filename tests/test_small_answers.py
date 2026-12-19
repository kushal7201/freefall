"""What is answered without a model, or looked up instead of made up:
small_talk.py, days.py, luck.py, lookup.py and this_pc.py. All pure, but for
the facts about this computer, which are only read."""

from __future__ import annotations

import datetime as dt
import re
import sys

import pytest

from freefall import days, lookup, luck, notes, phrases, small_talk, this_pc

TODAY = dt.date(2026, 12, 19)  # a Saturday


# ------------------------------------------------------------ small talk


@pytest.mark.parametrize(
    "said",
    ["hello", "Hi there!", "hey Freefall", "Good morning", "hiii", "namaste", "hello hello", "Good evening, Freefall."],
)
def test_a_greeting_is_greeted(said):
    assert re.match(r"(?:Hello|Good (?:morning|evening))! What can I do for you\?", small_talk.reply(said))


def test_a_greeting_fits_the_hour_or_says_hello():
    assert small_talk.reply("good morning", hour=9).startswith("Good morning!")
    assert small_talk.reply("good morning", hour=20).startswith("Hello!")


@pytest.mark.parametrize(
    ("said", "word"),
    [
        ("thanks", "welcome"),
        ("thank you so much", "welcome"),
        ("no thanks", "welcome"),
        ("good night", "Bye"),
        ("that was great", "Glad"),
        ("who are you?", "I am Freefall"),
        ("are you ChatGPT?", "I am Freefall"),
        ("what can you do?", "Try one of these"),
        ("help", "Try one of these"),
        ("how do I use this app", "Try one of these"),
        ("how do I stop you", "Esc twice"),
        ("that's wrong", "undo"),
        ("it didn't work", "undo"),
        ("can you hear me?", "Yes, I am here"),
        ("testing 1 2 3", "Yes, I am here"),
        ("how are you", "All good"),
        ("let's talk", "on your mind"),
        ("you are useless", "one step at a time"),
    ],
)
def test_small_talk_and_questions_about_freefall(said, word):
    assert word in small_talk.reply(said)


def test_what_leaves_the_computer_is_told_as_it_is():
    here = small_talk.reply("do you work offline?", model="tiny:1b")
    assert "tiny:1b" in here and "stays here" in here and "look up on the web" in here
    hosted = small_talk.reply("are you free?")
    assert "provider" in hosted and "stays here" not in hosted


@pytest.mark.parametrize(
    "said",
    [
        "open notepad",
        "help me write a letter",
        "thank you note for Sam",
        "what is this page about",
        "what is this",
        "test my microphone",
        "good restaurants",
        "who are you in this picture",
        "check",
        "free ram",
        "nice photos of Paris",
        "hello world program in python",
        "i love cricket",
        "",
        "x" * 500,
    ],
)
def test_a_request_is_no_small_talk(said):
    assert small_talk.reply(said) is None


def test_yes_and_no_when_nothing_waits():
    assert "Nothing is waiting" in small_talk.nothing_open("yes")
    assert "here when you need me" in small_talk.nothing_open("never mind")
    for other in ("yes or no questions", "no smoking sign", "open it", "ok google"):
        assert small_talk.nothing_open(other) is None, other


# ----------------------------------------------------------------- days


@pytest.mark.parametrize(
    ("asked", "answer"),
    [
        ("what day is tomorrow?", "Tomorrow is Sunday, 20 December 2026"),
        ("what is tomorrow's date", "Tomorrow is Sunday, 20 December 2026"),
        ("what day was yesterday", "Yesterday was Friday, 18 December 2026"),
        ("how many days until christmas", "6 days until Christmas: Friday, 25 December 2026"),
        ("how long until new year", "13 days until New Year: Friday, 1 January 2027"),
        ("how many weeks until 1 march", "10 weeks and 2 days until 1 March: Monday, 1 March 2027"),
        ("days until friday", "6 days until Friday: 25 December 2026"),
        ("what day is 25 December?", "25 December 2026 is a Friday"),
        ("what day was 4 July 1999", "4 July 1999 was a Sunday"),
        ("what day of the week is january 1st 2027", "1 January 2027 is a Friday"),
        ("what date is it in 45 days", "In 45 days it is Tuesday, 2 February 2027"),
        ("what is the date 2 weeks from now", "In 2 weeks it is Saturday, 2 January 2027"),
        ("10 days ago", "10 days ago it was Wednesday, 9 December 2026"),
        ("how many days until 29 february", "437 days until 29 February: Tuesday, 29 February 2028"),
        ("when is valentine's day", "Valentine's Day is on Sunday, 14 February 2027"),
        ("when is next monday", "The next Monday is 21 December 2026"),
        ("how long ago was christmas", "359 days since Christmas: Thursday, 25 December 2025"),
        ("is 2100 a leap year", "No, 2100 is not a leap year"),
        ("is 2028 a leap year", "Yes, 2028 is a leap year"),
        ("what year is it", "2026"),
        ("what week is it", "This is week 51"),
    ],
)
def test_days_are_counted_here(asked, answer):
    assert days.answer(asked, TODAY) == answer


def test_a_month_ends_where_it_ends():
    assert (
        days.answer("what date is it in one month", dt.date(2027, 1, 31)) == "In 1 month it is Sunday, 28 February 2027"
    )
    assert (
        days.answer("what date is it in 1 year", dt.date(2028, 2, 29)) == "In 1 year it is Wednesday, 28 February 2029"
    )


@pytest.mark.parametrize(
    "asked",
    [
        "when is diwali",  # another day every year: looked up
        "when is my flight",
        "what day is 31 february",
        "how many days until my birthday",
        "how long until the movie starts",
        "in 5 minutes",
        "5 days",
        "set a timer for 2 days",
        "what day is the meeting",
        "in 99999999 years",
        "",
    ],
)
def test_no_date_is_made_up(asked):
    assert days.answer(asked, TODAY) is None


# ----------------------------------------------------------------- luck


def test_chance():
    low, high = (lambda a, b: a), (lambda a, b: b)
    assert (luck.answer("flip a coin", low), luck.answer("heads or tails?", high)) == ("Heads", "Tails")
    assert luck.answer("roll a dice", high) == "You rolled 6"
    assert luck.answer("roll a d20 please", high) == "You rolled 20"
    assert luck.answer("roll two dice", high) == "6 and 6, together 12"
    assert luck.answer("roll 3d6", low) == "1, 1 and 1, together 3"
    assert luck.answer("pick a number from 10 to 1", low) == "1"
    assert luck.answer("random number between 5 and 9", high) == "9"
    assert luck.answer("choose between pizza, pasta or salad", high) == "Salad"
    assert luck.answer("pick one: red or blue", low) == "Red"
    assert luck.answer("flip a coin") in ("Heads", "Tails")


@pytest.mark.parametrize(
    "asked",
    ["pick a card", "choose the red or the blue button", "choose a file or folder", "number", "roll up the window", "should I do it or not", "roll 99 dice"],
)  # fmt: skip
def test_no_pick_where_something_else_is_meant(asked):
    assert luck.answer(asked) is None


# --------------------------------------------------------------- look up


@pytest.mark.parametrize(
    ("asked", "query"),
    [
        ("latest news", "latest news"),
        ("tell me the news", "news"),
        ("who won the match yesterday?", "who won the match yesterday"),
        ("cricket score", "cricket score"),
        ("what is the price of gold today", "price of gold today"),
        ("what is the dollar rate", "dollar rate"),
        ("what is 20 usd in inr", "20 usd in inr"),
        ("how much does an iphone 16 cost", "how much does an iphone 16 cost"),
        ("when is the next train to Delhi", "when is the next train to Delhi"),
        ("restaurants near me", "restaurants near me"),
        ("how hot is it outside", "how hot is it outside"),
        ("what time is it in New York", "what time is it in New York"),
        ("when is diwali", "when is diwali"),
        ("who is the current president of France", "who is the current president of France"),
        ("what's happening in the world", "what's happening in the world"),
    ],
)
def test_what_changes_from_day_to_day_is_looked_up(asked, query):
    assert lookup.query(asked) == query


@pytest.mark.parametrize(
    "asked",
    [
        "why is the sky blue",
        "how much is 5 plus 5",
        "how much is 5 kg in pounds",
        "what is the price of this",
        "the current tab",
        "open the latest download",
        "write a news article about cats",
        "what is the temperature of the sun",
        "value of my car",
        "what is my battery level",
        "what is the weather like in this picture",
        "explain inflation",
        "",
    ],
)
def test_what_a_model_or_the_screen_knows_is_not_looked_up(asked):
    assert lookup.query(asked) is None


def test_google_it_means_the_question_before():
    for said in ("google it", "look it up", "search the web", "check that online", "Google that please"):
        assert phrases.looks_it_up(said), said
    for other in ("google", "look up Paris", "find it in the list", "search this page for prices"):
        assert not phrases.looks_it_up(other), other
    step = phrases.look_up("who won? & why")
    assert step.kind == "open" and step.text.endswith("search?q=who+won%3F+%26+why")
    assert phrases.look_up(" . ") is None


# ---------------------------------------------------------- this computer


@pytest.mark.parametrize(
    ("asked", "fact"),
    [
        ("how much disk space do I have?", ("disk", "")),
        ("how much free space is on my C drive", ("disk", "C")),
        ("is my disk full", ("disk", "")),
        ("how much memory is free", ("memory", "")),
        ("how much ram do i have", ("memory", "")),
        ("why is my computer so slow", ("slow", "")),
        ("my laptop is very slow", ("slow", "")),
        ("what is using my memory", ("slow", "")),
        ("what apps are open", ("open", "")),
        ("what is my ip address", ("address", "")),
        ("am I online?", ("online", "")),
        ("what are my pc specs", ("specs", "")),
        ("which windows version do i have", ("specs", "")),
        ("how long has my computer been on", ("uptime", "")),
        ("what is my screen resolution", ("screen", "")),
    ],
)
def test_questions_about_this_computer(asked, fact):
    assert this_pc.match(asked) == fact


@pytest.mark.parametrize(
    "asked",
    ["storage", "what is memory", "how much memory does chrome use", "open storage settings", "what is an ip address", "what is open source", "my memory is bad", "which laptop is best"],
)  # fmt: skip
def test_no_question_about_this_computer(asked):
    assert this_pc.match(asked) is None


@pytest.mark.skipif(sys.platform != "win32", reason="reads Windows")
def test_this_computer_tells_about_itself():
    assert re.search(r"[A-Z]: [\d.]+ GB free of [\d.]+ GB", this_pc.tell(("disk", "")))
    assert "no drive" in this_pc.tell(("disk", "1"))
    assert re.match(r"[\d.]+ GB of [\d.]+ GB of memory is free", this_pc.tell(("memory", "")))
    specs = this_pc.tell(("specs", ""))
    assert "- Windows: Windows" in specs and "- Processor: " in specs and "- Memory: " in specs
    assert this_pc.tell(("uptime", "")).startswith("This computer has been on for ")
    assert re.match(r"\d{3,} × \d{3,} pixels at \d+ Hz|Windows does not say", this_pc.tell(("screen", "")))
    assert "network" in this_pc.tell(("address", "")) or "connected" in this_pc.tell(("address", ""))
    assert this_pc.tell(("open", ""))
    slow = this_pc.tell(("slow", ""))
    assert "- Memory: " in slow and "- Processor: " in slow and "- Most memory: " in slow


# ------------------------------------------------------- notes and lists


def did(said, folder, now=1_797_600_000.0):
    return notes.do(notes.match(said), folder, now)


def test_a_note_is_kept_in_a_file_and_read_back(tmp_path):
    where = tmp_path / "Documents" / "Freefall"  # made when it is needed
    assert did("read my notes", where) == "Your notes are empty."
    assert did("take a note: the key is under the mat", where).startswith("Noted: “The key is under the mat”.")
    assert did("note to self call the bank", where).startswith("Noted: “Call the bank”.")
    shown = did("what did I note down", where)
    assert re.search(r"- The key is under the mat \(\d+ \w+, \d\d:\d\d\)\n- Call the bank \(", shown)
    assert did("delete my last note", where) == "Deleted the last note: “Call the bank”."
    assert "bank" not in did("read my notes", where)
    assert [p.name for p in where.iterdir()] == ["Notes.txt"], "nothing half written is left"
    # A line the user wrote into the file by hand shows as it is.
    with open(where / "Notes.txt", "a", encoding="utf-8") as f:
        f.write("2026-99-99 10:00  odd\nby hand é\n")
    assert did("my notes", where).endswith("- 2026-99-99 10:00  odd\n- by hand é")


def test_a_list_grows_and_shrinks_and_can_be_fetched_back(tmp_path):
    assert did("add milk, eggs and bread to my shopping list", tmp_path).endswith("3 things on it.")
    assert (
        did("add milk and rice to my grocery list", tmp_path) == "Added “rice” to your shopping list. 4 things on it."
    )
    assert did("add milk to my shopping list", tmp_path) == "“milk” is on your shopping list already."
    assert did("what's on my shopping list?", tmp_path) == "Shopping list:\n\n- milk\n- eggs\n- bread\n- rice"
    assert did("take the eggs off my shopping list", tmp_path) == "Took “eggs” off your shopping list. 3 left."
    assert did("remove cheese from my shopping list", tmp_path) == "“cheese” is not on your shopping list."
    assert did("add tea to my shopping list", tmp_path).endswith("4 things on it.")
    assert did("remove the last item from my shopping list", tmp_path) == "Took “tea” off your shopping list."
    assert did("clear my shopping list", tmp_path).startswith("Cleared your shopping list.")
    assert did("show my shopping list", tmp_path) == "Your shopping list is empty."
    assert (tmp_path / "Shopping list (cleared).txt").read_text(encoding="utf-8-sig").split() == [
        "milk",
        "bread",
        "rice",
    ]


def test_things_to_do_without_a_time_go_on_a_list(tmp_path):
    assert did("remember to buy milk", tmp_path) == "Added “buy milk” to your to-do list. 1 thing on it."
    assert did("remind me to call Sam tomorrow", tmp_path).startswith("Added “call Sam tomorrow”")
    for timed in ("remind me to call mom at 5 pm", "remind me to call mom in 10 minutes", "remind me to go by noon"):
        assert notes.match(timed) is None, timed


def test_a_file_that_cannot_be_used_is_told(tmp_path):
    (tmp_path / "Notes.txt").mkdir()
    assert did("take a note: hello", tmp_path).startswith(f"I could not use {tmp_path / 'Notes.txt'}: ")
    (tmp_path / "Shopping list.txt").write_bytes(b"\xff\xfe\x00\xd8x")
    assert "not plain text" in did("my shopping list", tmp_path)
    many = "\n".join(str(i) for i in range(notes.MAX_LINES))
    (tmp_path / "To-do list.txt").write_text(many, encoding="utf-8")
    assert "is full" in did("add one more to my to do list", tmp_path)


@pytest.mark.parametrize(
    "asked",
    ["make a note about my trip", "take a note for Sam", "write a list of animals", "add this song to my playlist", "add this to my list"]
    + ["show my contact list", "notes app", "list the files", "read the list", "make a shopping list", "add Sam to the mailing list"]
    + ["note that down", "write down the steps to bake a cake", "clear the list", "add sugar to the list", "my name is Anna", "note", "new note", "write hello in notepad", "add a table to the document", "remember that I use Edge", ""],
)  # fmt: skip
def test_what_is_no_note_and_no_list_of_ours(asked):
    assert notes.match(asked) is None


# ------------------------------------------- what the user told of themself

MEMORY = "Stated preferences: my name is Anna | I use Edge\nRecent tasks (newest first): open notepad"


def test_what_the_user_told_is_known():
    assert small_talk.about_me("what's my name?", MEMORY) == "You are Anna."
    assert small_talk.about_me("what do you know about me", MEMORY) == "You told me:\n\n- My name is Anna\n- I use Edge"
    assert "remember that my name is" in small_talk.about_me("who am I", "")
    assert small_talk.about_me("what do you remember", "Recent tasks (newest first): x").startswith("Nothing yet.")
    assert small_talk.about_me("forget everything", MEMORY) == small_talk.FORGET
    assert small_talk.about_me("forget it", MEMORY) is None and small_talk.about_me("who is Anna", MEMORY) is None


def test_what_is_mine_is_told_only_when_it_is_known():
    memory = "Stated preferences: my favorite food is dosa | My sister is Priya"
    assert small_talk.of_mine("what's my favourite food?", memory) == "You told me: my favorite food is dosa."
    assert small_talk.of_mine("who is my sister", memory) == "You told me: my sister is Priya."
    unknown = "You have not told me. Say “remember that my blood group is …”, and I know it from then on."
    assert small_talk.of_mine("what is my blood group", memory) == unknown
    assert "keep none" in small_talk.of_mine("what is my wifi password", memory)
    assert "when it is open" in small_talk.of_mine("what is my next meeting", memory)
    for other in (
        "what is the capital of Peru",
        "why is my wifi slow",
        "what is my",
        "open my mail",
        "how is my driving",
    ):
        assert small_talk.of_mine(other, memory) is None, other


def test_what_is_a_fact_to_remember():
    assert small_talk.remembers("remember that I am vegetarian.") == "I am vegetarian"
    assert small_talk.remembers("my name is Anna") == "my name is Anna"
    assert small_talk.remembers("call me Dr. Rao") == "call me Dr. Rao"
    others = (
        "remember to buy milk",
        "remember",
        "call me back",
        "call me at five",
        "do you remember me",
        "call me a cab",
    )
    for other in (*others, "call me tomorrow", "my name is on the list", "remember me", "remember this page"):
        assert small_talk.remembers(other) is None, other
