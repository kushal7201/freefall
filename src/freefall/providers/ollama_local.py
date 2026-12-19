"""A model on this computer's Ollama, asked through its own API (`/api/chat`).

The OpenAI-compatible way (openai_compatible.py) cannot say how the model is
loaded, and a request that asks for other settings than the last one loads it
again, which takes seconds. Here every request says the same (`OPTIONS`), and
so does the app when it loads the model ahead (clients/windows/src/services/
ollama.rs): keep the two in step.
"""

from __future__ import annotations

import json
from collections.abc import AsyncIterator, Sequence
from functools import lru_cache
from typing import Any

import httpx

from ..commands import PIXELS
from ..config import Config, split_spec
from ..first_model import VISION_HINTS
from ..redact import redact_provider_text
from ._http import _safe_error_text, client, model_not_found_hint
from .base import Frame, Message, ProviderError, StreamTiming, ToolSpec

# num_ctx: the longest request is about 2,500 tokens. num_batch: the server
# saves its place once a batch, and a model with a running state (LFM2, Granite
# H) can only go back to a saved place; with the usual 512 it would read the
# part that never changes again for every request.
OPTIONS: dict[str, Any] = {"num_ctx": 4096, "num_batch": 64}
# A model without one goes back to any word, and reads faster in large pieces.
LARGE_BATCH = 256
# How long it stays in memory unused. The large one takes most of a minute to
# come back from a hard disk: it stays while Freefall runs, and when another
# program needs the memory Windows puts it aside.
KEEP_ALIVE, KEEP_LARGE = "30m", "8h"
# A plan is short, and the likeliest one is wanted; a text may vary.
TEMPERATURE, PLAN_TOKENS = 0.2, 128
# Asked in words only, though they have eyes: without a graphics card a look at
# the screen takes them a minute. Keep in step with clients/windows/src/
# services/ollama.rs.
_IN_WORDS = ("gemma4:e2b", "freefall/gemma4-e2b")


def in_words(model: str) -> bool:
    return model.lower().startswith(_IN_WORDS)


def options(model: str) -> dict[str, Any]:
    """How `model` is loaded: the same in every request, or it loads again."""
    return {**OPTIONS, "num_batch": LARGE_BATCH} if in_words(model) else dict(OPTIONS)


def root(config: Config) -> str:
    """`http://127.0.0.1:11434` of `http://localhost:11434/v1`. By number: for
    the name every new connection tries IPv6 first, where Ollama does not
    listen, and loses a quarter of a second."""
    base = config.base_url("ollama").rstrip("/").removesuffix("/v1").rstrip("/")
    return base.replace("://localhost:", "://127.0.0.1:")


@lru_cache(maxsize=32)
def _looks_small_eyed(model: str) -> bool:
    return any(h in model.lower() for h in VISION_HINTS)


_sees: dict[tuple[str, str], bool] = {}


async def sees(model: str, config: Config) -> bool:
    """Does `model` take pictures? Ollama says; its name does when Ollama
    does not answer."""
    key = (root(config), model)
    if key in _sees:
        return _sees[key]
    try:
        reply = await client(key[0]).post(f"{key[0]}/api/show", json={"model": model}, timeout=3.0)
        can = reply.json().get("capabilities") if reply.status_code == 200 else None
    except (httpx.HTTPError, ValueError):
        can = None
    if not isinstance(can, list):
        return _looks_small_eyed(model)
    _sees[key] = "vision" in can
    return _sees[key]


def small(spec: str) -> str | None:
    """The model of an `ollama:` spec, else None."""
    vendor, model = split_spec(spec)
    return model if vendor == "ollama" and model else None


class OllamaLocal:
    """Streams plain text from `/api/chat`, thinking off, without pictures."""

    supports_images = False
    supports_audio_in = False
    vendor = "ollama"
    coordinate_space = PIXELS

    def __init__(self, model: str, config: Config):
        self.model = model
        self.name = f"ollama:{model}"
        self.base = root(config)
        self.timing = StreamTiming()
        self._think = False  # sent until a model refuses the switch

    def payload(self, messages: Sequence[Message], max_tokens: int, stop: Sequence[str] = ()) -> dict[str, Any]:
        warmth = TEMPERATURE if max_tokens > PLAN_TOKENS else 0.0
        body: dict[str, Any] = {
            "model": self.model,
            "messages": [{"role": m.role, "content": m.content} for m in messages],
            "stream": True,
            "keep_alive": KEEP_LARGE if in_words(self.model) else KEEP_ALIVE,
            "options": {**options(self.model), "temperature": warmth, "num_predict": max_tokens},
        }
        if stop:
            body["options"]["stop"] = list(stop)
        if self._think is not None:
            body["think"] = self._think
        return body

    async def stream(
        self,
        messages: Sequence[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 300,
        stop: Sequence[str] = (),
    ) -> AsyncIterator[str]:
        self.timing = StreamTiming()
        for _ in range(2):
            refused = False
            async with client(self.base).stream(
                "POST", f"{self.base}/api/chat", json=self.payload(messages, max_tokens, stop)
            ) as resp:
                self.timing.mark_headers()
                if resp.status_code >= 400:
                    text = _safe_error_text(await resp.aread())
                    if resp.status_code == 400 and "think" in text.lower() and self._think is not None:
                        self._think, refused = None, True  # no switch to turn off
                    else:
                        said = f"HTTP {resp.status_code} from Ollama: {text}"
                        if resp.status_code == 404:
                            said += model_not_found_hint(self.name)
                        raise ProviderError(said, status=resp.status_code)
                if not refused:
                    async for piece in self._read(resp):
                        yield piece
                    return

    async def _read(self, resp: httpx.Response) -> AsyncIterator[str]:
        async for line in resp.aiter_lines():
            if not line.strip():
                continue
            try:
                event = json.loads(line)
            except ValueError:
                continue
            if not isinstance(event, dict):
                continue
            if error := event.get("error"):
                raise ProviderError(f"ollama error: {redact_provider_text(str(error))[:200]}")
            text = (event.get("message") or {}).get("content")
            if text:
                self.timing.mark_token()
                yield text
            if event.get("done"):
                self.timing.truncated = event.get("done_reason") == "length"
                self.timing.input_tokens = event.get("prompt_eval_count")
                self.timing.output_tokens = event.get("eval_count")
        self.timing.mark_done()
