"""The client for a model on this computer's Ollama (ollama_local.py)."""

from __future__ import annotations

import asyncio
import json

import httpx
import pytest

from freefall.config import Config
from freefall.providers import ollama_local
from freefall.providers.base import ProviderError
from freefall.types import Message

HELLO = [Message("system", "short"), Message("user", "hi")]


def served(monkeypatch, answer):
    """Every request to the server goes to `answer(path, body)`."""
    seen = []

    def handle(request):
        body = json.loads(request.content)
        seen.append((request.url.path, body))
        return answer(request.url.path, body)

    one = httpx.AsyncClient(transport=httpx.MockTransport(handle))
    monkeypatch.setattr(ollama_local, "client", lambda base: one)
    monkeypatch.setattr(ollama_local, "_sees", {})
    return seen


def lines(*events):
    return httpx.Response(200, content="\n".join(json.dumps(e) for e in events) + "\n")


def write(provider, **kw):
    async def go():
        return "".join([part async for part in provider.stream(HELLO, **kw)])

    return asyncio.run(go())


def test_every_request_asks_for_the_model_in_the_same_way(monkeypatch):
    """Another number and Ollama loads the model again, which takes seconds.
    clients/windows/src/services/ollama.rs loads it ahead with these."""
    seen = served(
        monkeypatch,
        lambda path, body: lines(
            {"message": {"content": "Hel"}}, {"message": {"content": "lo"}}, {"done": True, "eval_count": 2}
        ),
    )
    p = ollama_local.OllamaLocal("tiny:1b", Config())
    assert write(p) == "Hello" and write(p, max_tokens=9, stop=("\n\n",)) == "Hello"
    for _, body in seen:
        assert {k: body["options"][k] for k in ("num_ctx", "num_batch")} == {"num_ctx": 4096, "num_batch": 64}
        assert body["stream"] is True and body["think"] is False and "images" not in str(body)
    assert seen[1][1]["options"]["num_predict"] == 9 and seen[1][1]["options"]["stop"] == ["\n\n"]
    assert seen[0][0] == "/api/chat" and p.timing.output_tokens == 2


def test_the_load_ahead_in_the_app_asks_for_the_same_numbers():
    from pathlib import Path

    rust = Path(__file__).parent.parent / "clients/windows/src/services/ollama.rs"
    text = rust.read_text(encoding="utf-8")
    small, large = ollama_local.OPTIONS["num_batch"], ollama_local.LARGE_BATCH
    assert f"let batch = if in_words(model) {{ {large} }} else {{ {small} }};" in text
    assert f'"num_ctx": {ollama_local.OPTIONS["num_ctx"]}, "num_batch": batch' in text
    assert f'KEEP_LARGE: &str = "{ollama_local.KEEP_LARGE}"' in text
    assert f'KEEP_ALIVE: &str = "{ollama_local.KEEP_ALIVE}"' in text
    for name in ollama_local._IN_WORDS:
        assert f'starts_with("{name}")' in text, "both know the same models"


def test_a_model_that_knows_no_thinking_switch_is_asked_without_it(monkeypatch):
    def answer(path, body):
        if "think" in body:
            return httpx.Response(400, json={"error": '"tiny" does not support thinking'})
        return lines({"message": {"content": "ok"}}, {"done": True})

    seen = served(monkeypatch, answer)
    p = ollama_local.OllamaLocal("tiny", Config())
    assert write(p) == "ok" and write(p) == "ok"
    assert ["think" in body for _, body in seen] == [True, False, False]


@pytest.mark.parametrize(
    "reply, said",
    [
        (httpx.Response(404, json={"error": "model 'tiny' not found"}), "HTTP 404"),
        (httpx.Response(500, json={"error": "out of memory"}), "HTTP 500"),
        (lines({"message": {"content": "He"}}, {"error": "the runner died"}), "the runner died"),
    ],
)
def test_what_went_wrong_is_told(monkeypatch, reply, said):
    served(monkeypatch, lambda path, body: reply)
    with pytest.raises(ProviderError, match=said):
        write(ollama_local.OllamaLocal("tiny", Config()))


def test_a_cut_answer_is_known_and_noise_is_skipped(monkeypatch):
    reply = httpx.Response(
        200, content='\nnot json\n[1]\n{"message": {"content": "a"}}\n{"done": true, "done_reason": "length"}\n'
    )
    served(monkeypatch, lambda path, body: reply)
    p = ollama_local.OllamaLocal("tiny", Config())
    assert write(p) == "a" and p.timing.truncated


def test_whether_a_model_sees_is_asked_once_and_guessed_only_without_an_answer(monkeypatch):
    can = {"eyes": ["completion", "vision"], "text": ["completion"]}

    def answer(path, body):
        assert path == "/api/show"
        return (
            httpx.Response(200, json={"capabilities": can[body["model"]]})
            if body["model"] in can
            else httpx.Response(404)
        )

    seen = served(monkeypatch, answer)

    async def go():
        cfg = Config()
        assert await ollama_local.sees("eyes", cfg) and not await ollama_local.sees("text", cfg)
        assert await ollama_local.sees("eyes", cfg) and len(seen) == 2
        assert await ollama_local.sees("qwen3-vl:4b", cfg), "its name says so"
        assert not await ollama_local.sees("lfm2.5:1b", cfg)

    asyncio.run(go())


def test_only_an_ollama_model_is_small():
    assert ollama_local.small("ollama:LiquidAI/lfm2.5-1.2b-instruct:q4_0") == "LiquidAI/lfm2.5-1.2b-instruct:q4_0"
    assert ollama_local.small("openai:gpt") is None and ollama_local.small("ollama:") is None
    assert ollama_local.root(Config()) == "http://127.0.0.1:11434"


def test_a_model_without_a_running_state_reads_in_larger_pieces_and_in_words_only():
    for name in ("freefall/gemma4-e2b:text", "gemma4:e2b-it-qat", "Gemma4:E2B"):
        assert ollama_local.in_words(name) and ollama_local.options(name)["num_batch"] == ollama_local.LARGE_BATCH
        # It takes most of a minute to come back from a hard disk.
        body = ollama_local.OllamaLocal(name, Config()).payload([], 10)
        assert body["keep_alive"] == ollama_local.KEEP_LARGE != ollama_local.KEEP_ALIVE
    assert not ollama_local.in_words("gemma4:26b")
    assert ollama_local.options("LiquidAI/lfm2.5-1.2b-instruct:q4_0") == ollama_local.OPTIONS
