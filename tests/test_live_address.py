"""What counts as said to Freefall (live/address.py). The sentences are what
Parakeet 110M wrote for test recordings with Indian and American voices, with
noise, echo and clipped starts, and things people and videos say."""

import pytest

from freefall.live.address import echoes, understand

NAMED = [
    ("Freefall, open Notepad.", "open Notepad."),
    ("Free fall open note pad", "open note pad"),
    ("Free Fall Open NotePad.", "Open NotePad."),
    ("Hey free fall scroll down.", "scroll down."),
    ("Hey, free fall, what time is it?", "what time is it?"),
    ("Okay free fall set a timer for five minutes", "set a timer for five minutes"),
    ("Freefold, what does this error mean?", "what does this error mean?"),
    ("Hey Freefold scroll down", "scroll down"),
    ("Okay three fold set the timer for five minutes.", "set the timer for five minutes."),
    ("Or can freefall set a timer for five minutes", "set a timer for five minutes"),
    ("A free fold scroll down.", "scroll down."),
    ("Open the calculator free fall.", "Open the calculator"),
    ("Opens the calculator freefall.", "Opens the calculator"),
    ("Close this tab, please freefall.", "Close this tab"),
    ("What is fifteen per cent of two thousand freefall?", "What is fifteen per cent of two thousand"),
    ("Freefall, is the download finished?", "is the download finished?"),
    ("See you later. Hey Freefall, play some music", "play some music"),
    ("Freefall, Freefall, open Word", "open Word"),
]


@pytest.mark.parametrize("text,request_", NAMED)
def test_the_name_at_either_end_makes_it_a_request(text, request_):
    said = understand(text)
    assert (said.kind, said.text, said.named) == ("request", request_, True)


@pytest.mark.parametrize("text", ["Freefall", "Free fall.", "Hey, free fall.", "Okay Freefall!", "Freefall, dog."])
def test_the_name_alone(text):
    assert understand(text).kind == "name"


NOT_FOR_FREEFALL = [
    "Open the window, please.",
    "Scroll down.",
    "Stop.",
    "The market is in free fall.",
    "Free fall is the motion of a body under gravity.",
    "He went into free fall.",
    "What is free fall?",
    "Tell me about freefall",
    "Threefold increase in sales",
    "Three falls in one day.",
    "Feel free to fall asleep.",
    "It is a free for all.",
    "Please recall the first one.",
    "So I told him to open the calculator.",
    "[music]",
    "",
]


@pytest.mark.parametrize("text", NOT_FOR_FREEFALL)
def test_talk_is_not_for_freefall(text):
    assert understand(text).kind == "other"


@pytest.mark.parametrize(
    "text", ["Freefall stop", "Freefold stop.", "Stop it, Freefall.", "Free ball stop.", "freefall never mind"]
)
def test_a_stop_word_with_the_name(text):
    assert understand(text).kind == "stop"


def test_a_bare_stop_word_counts_only_while_something_runs_or_was_just_answered():
    assert understand("Stop.").kind == "other"
    assert understand("Stop.", busy=True).kind == "stop"
    assert understand("Never mind.", follow_up=True).kind == "stop"
    assert understand("Scroll down.", busy=True).kind == "other"


@pytest.mark.parametrize(
    "text",
    [
        "scroll down",
        "And type hello.",
        "the second one",
        "What's the weather tomorrow?",
        "I want the other one",
        "Undo.",
    ],
)
def test_right_after_an_answer_a_request_needs_no_name(text):
    said = understand(text, follow_up=True)
    assert (said.kind, said.text, said.named) == ("request", text, False)


@pytest.mark.parametrize(
    "text",
    [
        "Yes.",
        "Yeah, okay.",
        "Thank you.",
        "Hmm.",
        "The prime minister said today that he would resign.",
        "You know what I mean.",
        "And that is why we moved to another town when I was ten years old",
    ],
)
def test_right_after_an_answer_talk_is_still_talk(text):
    assert understand(text, follow_up=True).kind == "other"


def test_after_a_question_any_answer_counts():
    for text in ("Yes.", "Chrome.", "tomorrow at six"):
        assert understand(text, follow_up=True, asked=True).kind == "request"
    assert understand("Thank you.", follow_up=True, asked=True).kind == "other"


def test_its_own_reply_is_recognized():
    reply = "I opened Notepad and typed hello."
    assert echoes("opened notepad and typed hello", reply)
    assert echoes("I opened note pad and typed hello", reply)
    assert not echoes("open the calculator", reply)
    assert not echoes("", reply)


# ------------------------------------------------------- the name in Hindi speech

# What the two models on this computer wrote for Hindi voices.
IN_HINDI = [
    ("फ्रीफॉल, नोटपैड खोलो", "नोटपैड खोलो"),
    ("फ्री फॉल टाइम क्या हुआ है", "टाइम क्या हुआ है"),
    ("फिर फाइल volume कम करो", "volume कम करो"),
    ("half freefall brave खोलो", "brave खोलो"),
    ("Hiffe fall, brave Kolo.", "brave Kolo."),
    ("freefold नीचे scroll करो", "नीचे scroll करो"),
    ("note pad खोलो freefall", "note pad खोलो"),
    ("Freefall volume kam karo", "volume kam karo"),
]


@pytest.mark.parametrize("text, asked", IN_HINDI)
def test_the_name_is_heard_in_hindi_speech(text, asked):
    said = understand(text)
    assert (said.kind, said.text, said.named) == ("request", asked, True)


TO_EACH_OTHER = [
    "मम्मी को फोन कर लेना",
    "दरवाज़ा बंद कर दो",
    "मुझे पानी दे दो",
    "टीवी की आवाज़ कम करो",
    "t v की आवाज कम करो",
    "मैं थोड़ी देर में आता हूँ",
    "चलो बाहर चलते हैं",
    "फ्री में मिल रहा है",
]


@pytest.mark.parametrize("text", TO_EACH_OTHER)
def test_what_people_say_to_each_other_in_hindi_is_not_for_freefall(text):
    assert understand(text).kind == "other"
    assert understand(text, follow_up=True).kind == "other"


@pytest.mark.parametrize("text", ["नोटपैड खोलो", "volume कम करो", "नीचे scroll करो", "गाना चलाओ"])
def test_a_command_in_hindi_needs_no_name_right_after_an_answer(text):
    assert understand(text).kind == "other"
    assert understand(text, follow_up=True).kind == "request"
