"""Shruti: Hindi, English, and both in one sentence, from 55 million
parameters (53 MB). It writes Hindi in Devanagari and the English words
between it in Latin letters: "youtube पर गाना चलाओ".

Four files: the sound's features, an encoder, a decoder that writes one token
at a time, and the vocabulary. The search over the decoder is here. It keeps a
few texts at once, so it knows the next best ones too: in a request one of
those is often the command that was meant ("नोटपैड खुलो", "नोटपैड खोलो").
"""

from __future__ import annotations

import json
from pathlib import Path

FILES = ("frontend.onnx", "encoder.onnx", "decoder.onnx", "shruti.json")
LANGUAGES = ("hi", "en")
BEAMS = 5
PEAK = 0.7  # the loudest sample: it was taught on speech brought to one level
SILENT = 1e-4
# Nobody says more tokens than this in a second.
TOKENS_PER_S = 12


class Shruti:
    """`readings(wave)`: float32 mono at 16 kHz to the likeliest texts."""

    def __init__(self, folder: Path, options, light_options):
        import numpy as np
        import onnxruntime as ort

        def session(name, opts):
            return ort.InferenceSession(str(folder / name), opts, providers=["CPUExecutionProvider"])

        frontend, encoder, decoder, vocabulary = FILES
        self.np = np
        self.features = session(frontend, light_options)
        self.encoder = session(encoder, options)
        self.decoder = session(decoder, options)
        about = json.loads((folder / vocabulary).read_text(encoding="utf-8"))
        config = about["config"]
        self.vocab: list[str] = about["vocab"]
        self.text_tokens: int = config["text"]  # the ones after these are the languages
        self.begin, self.end = config["bos"], config["eos"]
        self.hop, self.longest = config["hop"], config["max_tokens"]
        self.tags = {code: self.text_tokens + i for i, code in enumerate(config["languages"])}
        inputs = self.decoder.get_inputs()
        self.state_names = [i.name for i in inputs][2:]  # after the tokens and the sound
        self.shapes = {i.name: [d if isinstance(d, int) else 0 for d in i.shape] for i in inputs}

    def _step(self, tokens, sound, state):
        out = self.decoder.run(None, {"tokens": tokens, "cross": sound, **state})
        return out[0][:, 0], dict(zip(self.state_names, out[1:]))

    def _fresh(self) -> dict:
        np, state = self.np, {}
        for name in self.state_names:
            if name == "pos":
                state[name] = np.zeros(1, np.int64)
            else:
                state[name] = np.zeros([1, *self.shapes[name][1:]], np.int64 if name == "hist" else np.float32)
        return state

    def _chances(self, scores):
        """Log probabilities of the words: no language tag can follow one."""
        np = self.np
        scores = scores.copy()
        scores[:, self.text_tokens :] = -np.inf
        scores -= scores.max(-1, keepdims=True)
        return scores - np.log(np.exp(scores).sum(-1, keepdims=True))

    def _words(self, tokens) -> str:
        out = b""
        for i in tokens:
            piece = self.vocab[i]
            if len(piece) == 6 and piece.startswith("<0x"):
                out += bytes([int(piece[3:5], 16)])
            elif not (piece.startswith("<") and piece.endswith(">")):
                out += piece.encode("utf-8")
        return out.decode("utf-8", "ignore").replace("\u2581", " ").strip()

    def readings(self, wave, language: str = "") -> list[tuple[str, float]]:
        """(text, mean log probability of its tokens), the likeliest first; []
        for silence. `language`: "hi" or "en" when it is known."""
        np = self.np
        peak = float(np.abs(wave).max()) if len(wave) else 0.0
        if peak < SILENT:
            return []
        wave = (wave * (PEAK / peak)).astype(np.float32)
        features = self.features.run(None, {"audio": wave[None]})[0]
        frames = np.array([len(wave) // self.hop], np.int64)
        sound = self.encoder.run(None, {"features": features, "frames": frames})[0]
        state = self._fresh()
        if language not in LANGUAGES:
            scores, state = self._step(np.array([[self.begin]], np.int64), sound, state)
            language = max(LANGUAGES, key=lambda code: float(scores[0, self.tags[code]]))
            scores, state = self._step(np.array([[self.tags[language]]], np.int64), sound, state)
        else:
            scores, state = self._step(np.array([[self.begin, self.tags[language]]], np.int64), sound, state)
        return self._search(scores, sound, state, int(len(wave) / 16_000 * TOKENS_PER_S + 8))

    def _search(self, scores, sound, state, most: int) -> list[tuple[str, float]]:
        np = self.np
        first = self._chances(scores)[0]
        done: list[tuple[float, list[int]]] = []
        texts: list[list[int]] = []
        sums: list[float] = []
        for token in np.argsort(-first)[:BEAMS]:
            if token == self.end:
                done.append((float(first[token]), []))
            else:
                texts.append([int(token)])
                sums.append(float(first[token]))
        state = {n: v if n == "pos" else np.repeat(v, len(texts), 0) for n, v in state.items()}

        def mean(total: float, tokens: list[int]) -> float:
            return total / (len(tokens) + 1)

        for _ in range(min(self.longest - 2, most) - 1):
            if not texts:
                break
            scores, state = self._step(np.array([[t[-1]] for t in texts], np.int64), sound, state)
            totals = np.array(sums)[:, None] + self._chances(scores)
            flat = totals.ravel()
            best = np.argpartition(-flat, 2 * BEAMS)[: 2 * BEAMS]
            longer, longer_sums, source = [], [], []
            for at in best[np.argsort(-flat[best])]:
                row, token = divmod(int(at), totals.shape[1])
                if token == self.end:
                    done.append((float(flat[at]), texts[row]))
                else:
                    longer.append([*texts[row], token])
                    longer_sums.append(float(flat[at]))
                    source.append(row)
                if len(longer) == BEAMS:
                    break
            leader = max((mean(*d) for d in done), default=-np.inf)
            if len(done) >= BEAMS and max(map(mean, longer_sums, longer), default=-np.inf) < leader:
                break
            texts, sums = longer, longer_sums
            state = {n: v if n == "pos" else v[source] for n, v in state.items()}
        ranked = sorted(done or list(zip(sums, texts)), key=lambda d: -mean(*d))
        out: dict[str, float] = {}
        for total, tokens in ranked:
            if text := self._words(tokens):
                out.setdefault(text, mean(total, tokens))
        return list(out.items())[:BEAMS]

    def recognize(self, wave, sample_rate: int = 16_000, language: str = "") -> str:
        found = self.readings(wave, language)
        return found[0][0] if found else ""
