"""Two models listen, one text comes out (audio/bilingual.py), and the search
for Shruti's words (audio/shruti.py), with stand-ins for the models."""

from __future__ import annotations

import json

import pytest

from freefall.audio.bilingual import Bilingual, unlooped


class Hindi:
    def __init__(self, *readings):
        self.found, self.asked = list(readings), 0

    def readings(self, wave, language=""):
        self.asked += 1
        return self.found


class English:
    def __init__(self, text):
        self.text, self.asked = text, 0

    def recognize(self, wave, sample_rate=16_000):
        self.asked += 1
        return self.text


def both(hindi, english, hindi_first=False):
    ears = Bilingual(Hindi(*hindi), English(english))
    ears.hindi_first = hindi_first
    return ears


def test_an_english_command_needs_one_model():
    ears = both([("never asked", 0.0)], "Open Notepad.")
    assert ears.recognize(None) == "Open Notepad."
    assert (ears.english.asked, ears.hindi.asked) == (1, 0)


def test_hindi_is_taken_from_the_model_that_knows_it_and_that_one_listens_first_then():
    ears = both([("नोटपैड खोलो", -0.1)], "Note pad Carlo.")
    assert ears.recognize(None) == "नोटपैड खोलो"
    assert (ears.english.asked, ears.hindi.asked) == (1, 1)
    assert ears.recognize(None) == "नोटपैड खोलो"
    assert (ears.english.asked, ears.hindi.asked) == (1, 2)  # a command it is sure of


def test_words_that_are_no_command_keep_their_language():
    hindi = [("मम्मी आज बाज़ार गई थी", -0.1)]
    assert both(hindi, "Mummy are budget guy tea.").recognize(None) == hindi[0][0]
    english = both([("the train leaves it nine", -0.2)], "The train leaves at nine.", hindi_first=True)
    assert english.recognize(None) == "The train leaves at nine."
    assert not english.hindi_first


NOISE = [
    ("मौसम madam", -2.24),
    ("thank you very much", -0.47),
    ("हम्म हम्म हम्म हम्म हम्म", -0.19),
    ("बिल्कुल बिल्कुल बिल्कुल बिल्कुल", -0.36),
    ("नमस्ते नमस्ते नमस्ते", -0.63),
]


@pytest.mark.parametrize("reading", NOISE)
@pytest.mark.parametrize("hindi_first", [True, False])
def test_a_cough_is_nothing_whatever_the_hindi_model_writes(reading, hindi_first):
    assert both([reading], "", hindi_first).recognize(None) == ""


def test_what_is_hardly_heard_does_not_count():
    assert both([("मौसम", -1.17)], "Oh.", hindi_first=True).recognize(None) == "Oh."
    assert both([], "Down").recognize(None) == "Down"


def test_the_users_language_decides_when_it_is_set():
    ears = both([("नोटपैड खोलो", -0.1)], "Note pad Carlo.")
    assert ears.recognize(None, language="en") == "Note pad Carlo." and ears.hindi.asked == 0
    assert ears.recognize(None, language="hi") == "नोटपैड खोलो"


def test_a_model_that_lost_the_thread_is_cut_short():
    assert unlooped("आई आई आई आई आई") == "आई"
    assert unlooped("यदि आपके यदि आपके यदि आपके यदि आपके यदि") == "यदि आपके यदि"
    assert unlooped("बहुत बहुत धन्यवाद") == "बहुत बहुत धन्यवाद"


# ------------------------------------------------------------------ the search

VOCAB = ["<pad>", "</s>", "<s>", "<unk>", "▁open", "▁note", "pad", "▁खोलो", "<0xE0>", "<0xA4>", "<0x95>"]
TEXT = len(VOCAB)


def shruti(folder, steps):
    """The runner over a decoder that gives `steps[n][last token]` as the
    scores after n tokens."""
    import numpy as np

    from freefall.audio import shruti as module

    class Input:
        def __init__(self, name, shape):
            self.name, self.shape = name, shape

    class Session:
        def __init__(self, path, options, providers):
            self.path = path
            self.calls = []

        def get_inputs(self):
            return [Input("tokens", [1, 1]), Input("cross", [1, 4]), Input("pos", [1]), Input("kv", [1, 2])]

        def run(self, names, feed):
            self.calls.append(feed)
            if "audio" in feed:
                return [feed["audio"]]
            if "features" in feed:
                return [np.zeros((1, 4), np.float32)]
            n, tokens = int(feed["pos"][0]), feed["tokens"]
            scores = np.full((len(tokens), 1, TEXT + 2), -30.0, np.float32)
            for row, token in enumerate(tokens[:, -1]):
                for out, score in steps.get((n, int(token)), {1: 0.0}).items():
                    scores[row, 0, out] = score
            return [scores, feed["pos"] + tokens.shape[1], np.zeros((len(tokens), 2), np.float32)]

    import onnxruntime

    (folder / "shruti.json").write_text(
        json.dumps(
            {
                "vocab": VOCAB + ["<|en|>", "<|hi|>"],
                "config": {"text": TEXT, "languages": ["en", "hi"], "bos": 2, "eos": 1, "hop": 160, "max_tokens": 40},
            }
        ),
        encoding="utf-8",
    )
    real, onnxruntime.InferenceSession = onnxruntime.InferenceSession, Session
    try:
        return module.Shruti(folder, None, None)
    finally:
        onnxruntime.InferenceSession = real


def test_the_search_gives_the_likeliest_texts_in_order(tmp_path):
    np = pytest.importorskip("numpy")
    pytest.importorskip("onnxruntime")
    EN, HI = TEXT, TEXT + 1
    ears = shruti(
        tmp_path,
        {
            (0, 2): {EN: 1.0, HI: 3.0},  # Hindi, it says
            (1, HI): {5: 0.0, 4: -0.5},  # "note" or "open"
            (2, 5): {6: 0.0},  # "notepad"
            (2, 4): {1: 0.0},  # "open"
            (3, 6): {7: 0.0, 1: -1.0},  # "notepad खोलो", or the end
            (4, 7): {1: 0.0},
        },
    )
    wave = np.zeros(16_000, np.float32)
    assert ears.readings(wave) == [] and ears.recognize(wave) == ""  # silence asks no model
    wave[100] = 0.5
    found = ears.readings(wave)
    assert [text for text, _ in found[:3]] == ["notepad खोलो", "open", "notepad"]
    assert [score for _, score in found] == sorted((score for _, score in found), reverse=True)
    assert ears.recognize(wave) == "notepad खोलो"
    # One level for every voice.
    assert abs(ears.features.calls[-1]["audio"]).max() == pytest.approx(0.7)
    # The language as it was set.
    ears.decoder.calls.clear()
    ears.readings(wave, "en")
    assert ears.decoder.calls[0]["tokens"].tolist() == [[2, EN]]


def test_letters_that_are_spelled_in_bytes_become_one(tmp_path):
    pytest.importorskip("onnxruntime")
    ears = shruti(tmp_path, {})
    assert ears._words([8, 9, 10, 7]) == "क खोलो"
    assert ears._words([0, 2, 4, 1]) == "open"
