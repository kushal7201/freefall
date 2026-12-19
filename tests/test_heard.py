"""What was said, out of the texts speech-to-text had for it (heard.py), by the
sound of the words (sounds.py, misheard.py). The sentences are what the two
models on this computer wrote for Hindi and Indian voices."""

from __future__ import annotations

import pytest

from freefall import heard, misheard, sounds

NEAR = [
    ("मेनिमाइज़", "minimize"),
    ("मेनिमाइज़", "मिनिमाइज़"),
    ("डाक मोट", "dark mode"),
    ("note पैड", "notepad"),
    ("nod pad", "notepad"),
    ("bright ने इस", "brightness"),
    ("स्क्रीन शॉप", "screenshot"),
    ("collo", "kholo"),
    ("खुलो", "kholo"),
    ("wave browser", "brave browser"),
    ("यूब ट्यूब", "यूट्यूब"),
]
FAR = [
    ("kholo", "band karo"),
    ("notepad", "downloads"),
    ("camera", "calculator"),
    ("music", "maps"),
    ("Photo Shop", "whatsapp"),
    ("दूध", "do"),
]


@pytest.mark.parametrize("a, b", NEAR)
def test_words_that_sound_alike_are_near(a, b):
    assert sounds.apart(a, b) == sounds.apart(b, a) < 0.28


@pytest.mark.parametrize("a, b", FAR)
def test_other_words_are_far(a, b):
    assert sounds.apart(a, b) > 0.35


def test_letters_do_not_matter_and_nothing_is_far_from_everything():
    assert sounds.apart("नोटपैड", "notepad") < 0.1
    assert sounds.apart("", "notepad") == sounds.apart("notepad", "...") == 1.0
    assert sounds.sounds("10") == sounds.sounds("ten")


MEANT = [
    ("note pad खुलो", "open notepad"),
    ("doc mode बंद करो", "turn off dark mode"),
    ("डाक मोट चालू करो", "turn on dark mode"),
    ("बालियुम कम करें", "turn the volume down"),
    ("settings collo", "open settings"),
    ("से टेंस खोलो", "open settings"),
    ("वहाँ साहब खोलो", "open whatsapp"),
    ("वापस चाँव", "go back"),
    ("brave browser खोल though", "open brave browser"),
    ("downloves फोल्डर खोलो", "open downloads folder"),
    ("Clause this window", "close this window"),
    ("Remind the mean in ten minutes to call my brother", "remind me in ten minutes to call my brother"),
]


@pytest.mark.parametrize("said, command", MEANT)
def test_a_sentence_that_means_nothing_is_the_command_it_sounds_like(said, command):
    """As it was heard, unless that is already the command."""
    if heard.sense(said) == heard.KNOWN:
        return
    found = heard.meant(said)
    assert found is not None and found[0] == command and found[1] <= heard.SURE


def test_a_guess_that_is_not_sure_says_so():
    """Two words put in: Freefall asks "Do you mean …?" before it does it."""
    command, far = heard.meant("naya tabh bholo")
    assert command == "open a new tab" and far > heard.SURE


@pytest.mark.parametrize(
    "said",
    [
        "यहाँ rest करो",  # "paste"; never a restart by guess
        "system shut dawn karo",
        "सब delete करो",
        "I had soup for lunch",
        "the train leaves at nine",
        "मम्मी आज बाज़ार गई थी",
        "वह बहुत अच्छा लड़का है",
        "",
    ],
)
def test_no_command_is_made_of_anything_else(said):
    found = heard.meant(said)
    assert found is None or not any(w in found[0] for w in ("restart", "shut", "delete")) and found[1] > heard.SURE


SENSE = [
    ("open notepad", heard.KNOWN),
    ("नोटपैड खोलो", heard.KNOWN),
    ("रुको", heard.KNOWN),
    ("awaaz kam karo", heard.KNOWN),
    ("go back", heard.KNOWN),
    ("youtube पर अरिजीत सिंह के गाने चलाओ", heard.WORDS),
    ("type hello world", heard.WORDS),
    ("what is the capital of France", heard.WORDS),
    ("open zorbix", heard.MAYBE),
    ("भाग भाग खोलो", heard.MAYBE),
    ("write ने इस कम कर दो", heard.NOTHING),
    ("the train leaves at nine", heard.NOTHING),
]


@pytest.mark.parametrize("said, sense", SENSE)
def test_how_much_of_a_command_a_text_is(said, sense):
    assert heard.sense(said) == sense


CHOSEN = [
    # The best text of a model, then its next ones: the command among them.
    (["doc mode बंद करो", "doc मोट बंद करो", "dark mode बंद करो"], "dark mode बंद करो"),
    (["volume 3s कर दो", "volume तीस कर दो", "volume 3 कर दो"], "volume तीस कर दो"),
    (["रिका", "रुको", "रुका"], "रुको"),
    (["आवास बंद करो", "आवाज बंद करो"], "आवाज बंद करो"),
    # The first one is a command already.
    (["youtube पर गाना चलाओ", "youtube पर गाना चला"], "youtube पर गाना चलाओ"),
    (["Open Notepad.", "open note pad"], "Open Notepad."),
    # None is: the one that sounds like a command, else the likeliest.
    (["मैं attack खुला", "note loud खोलो", "note पैड खोलो"], "note पैड खोलो"),
    (["मम्मी आज बाज़ार गई थी", "मम्मी आज बाजार गयी थी"], "मम्मी आज बाज़ार गई थी"),
    # Not a question when the same sounds are a command.
    (["What times it?", "what time is it"], "what time is it"),
    (["What is the capital of France?", "what time is it"], "What is the capital of France?"),
    ([], ""),
]


@pytest.mark.parametrize("readings, said", CHOSEN)
def test_the_text_that_is_a_command_is_what_was_said(readings, said):
    assert heard.choose(readings) == said


def test_the_name_is_taken_off_before_a_text_is_judged():
    from freefall.live.address import without_name

    texts = ["फ्री फॉल note loud खोलो", "फ्री फॉल नोटपैड खोलो"]
    assert heard.choose(texts, without_name) == texts[1]


def test_texts_a_model_is_much_less_sure_of_do_not_count():
    readings = [("बंद करो यह सब", -0.1), ("कम करो यह सब", -0.4), ("नोटपैड खोलो अब", -0.9)]
    assert heard.ranked(readings) == ["बंद करो यह सब", "कम करो यह सब"]
    # Of two it can hardly tell apart, the one with words that are known.
    close = [("ai गंजीनियर कोर्स का youtube tutorial", -0.18), ("ai इंजीनियर कोर्स का youtube tutorial", -0.19)]
    assert heard.ranked(close)[0] == close[1][0]
    assert heard.ranked([]) == []


def test_what_is_put_in_for_a_word_leaves_a_sentence_that_means_something():
    """ "search the wave for train tickets": no "wifi" and no "chrome"."""
    assert misheard.alike("search the wave और train tickets to move wave") == []
    assert misheard.alike("नोटपैड खोलो") == []
    assert misheard.strange("नोटपैड खोलो") == 0 < misheard.strange("zorbix खोलो")
