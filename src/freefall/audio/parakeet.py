"""Parakeet TDT the way sherpa-onnx exports it: encoder, predictor and joiner
in three files. onnx-asr reads only exports that join the last two, so the
decoding loop is here; the features are onnx-asr's.

The export's weights are unsigned. The signed int8 exports of the same model do
not load in ONNX Runtime on a CPU (its ConvInteger takes unsigned weights), and
signed weights lose accuracy on processors without VNNI, which is most laptops.
"""

from __future__ import annotations

from pathlib import Path

FILES = ("encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt")
# Tokens on one encoder frame before the decoder moves on by itself, as in NeMo.
MAX_PER_FRAME = 10


class SplitTransducer:
    """`recognize(wave)`: float32 mono at 16 kHz to text with punctuation."""

    def __init__(self, folder: Path, encoder_options, decoder_options):
        import numpy as np
        import onnxruntime as ort
        from onnx_asr.preprocessors.numpy_preprocessor import create_numpy_preprocessor

        def session(name, options):
            return ort.InferenceSession(str(folder / name), options, providers=["CPUExecutionProvider"])

        encoder, decoder, joiner, tokens = FILES
        self.np = np
        self.features = create_numpy_preprocessor("nemo80")
        self.encoder = session(encoder, encoder_options)
        self.decoder = session(decoder, decoder_options)
        self.joiner = session(joiner, decoder_options)
        lines = (folder / tokens).read_text(encoding="utf-8").splitlines()
        self.vocab = [line.rpartition(" ")[0].replace("\u2581", " ") for line in lines if line]
        self.blank = len(self.vocab) - 1  # "<blk>", always last
        self.names = [i.name for i in self.decoder.get_inputs()]  # token, its length, two states
        self.state_size = self.decoder.get_inputs()[2].shape[2]

    def _predict(self, token: int, state):
        np = self.np
        feed = (np.array([[token]], np.int32), np.array([1], np.int32), *state)
        out = self.decoder.run(None, dict(zip(self.names, feed)))
        return out[0], (out[2], out[3])

    def recognize(self, wave, sample_rate: int = 16_000) -> str:
        np = self.np
        features, lengths = self.features(wave[None], np.array([len(wave)], np.int64))
        encoded, frames = self.encoder.run(
            None, {"audio_signal": features.astype(np.float32), "length": lengths.astype(np.int64)}
        )
        zero = np.zeros((1, 1, self.state_size), np.float32)
        predicted, state = self._predict(self.blank, (zero, zero))
        words: list[str] = []
        t = on_frame = 0
        while t < int(frames[0]):
            scores = self.joiner.run(None, {"encoder_outputs": encoded[:, :, t : t + 1], "decoder_outputs": predicted})[
                0
            ].squeeze()
            # The first scores are the tokens and the blank, the rest how many
            # frames to move on.
            token, skip = int(scores[: self.blank + 1].argmax()), int(scores[self.blank + 1 :].argmax())
            if token != self.blank:
                words.append(self.vocab[token])
                predicted, state = self._predict(token, state)
                on_frame += 1
            if skip or token == self.blank or on_frame >= MAX_PER_FRAME:
                t += max(skip, 1)
                on_frame = 0
        return "".join(words).strip()
