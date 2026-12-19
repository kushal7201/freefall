"""Speech models on a slow line and a small disk: downloads that go on where
they stopped, mirrors, a cancel, a damaged model, and memory given back."""

import hashlib
import json
import os
import shutil
import sys
import threading
import time
from collections import namedtuple

import httpx
import pytest

from freefall.audio import local_speech
from freefall.audio.local_speech import LocalModel, LocalSpeechError
from freefall.cli import main

SPEC = "parakeet:110m"
BIG = bytes(range(256)) * 12_000  # about 3 MB: several blocks
DATA = {"tokens.txt": b"a 0\n", "encoder.onnx": BIG}


@pytest.fixture
def folder(monkeypatch, tmp_path):
    files = {n: (n, len(d), hashlib.sha256(d).hexdigest()) for n, d in DATA.items()}
    model = LocalModel(
        "small",
        "first/repo",
        "1" * 40,
        files,
        "whisper",
        "int8",
        mirrors=(("second/repo", "2" * 40),),
        name="Small",
        note="Tiny.",
    )
    monkeypatch.setitem(local_speech.MODELS, SPEC, model)
    monkeypatch.setenv("FREEFALL_MODELS_DIR", str(tmp_path / "models"))
    monkeypatch.setattr(local_speech, "RETRY_WAITS_S", (0.0, 0.0, 0.0))
    monkeypatch.setattr(local_speech, "python_supported", lambda: True)
    monkeypatch.setattr(local_speech, "runtime_available", lambda: True)
    return tmp_path / "models/small"


class Cut(httpx.SyncByteStream):
    """Some of the file, then the line goes dead."""

    def __init__(self, data):
        self.data = data

    def __iter__(self):
        yield self.data
        raise httpx.ReadError("gone")


def server(asked, *, cut=(), missing=(), ranges=True):
    """`cut`: bytes to give before each lost connection."""
    cut = list(cut)

    def handler(request):
        path, start = request.url.path, 0
        if ranges and (wanted := request.headers.get("range")):
            start = int(wanted.removeprefix("bytes=").rstrip("-"))
        asked.append((path.split("/")[1], path.rsplit("/", 1)[-1], start))
        if any(path.startswith(f"/{repo}/") for repo in missing):
            return httpx.Response(404)
        data = DATA[path.rsplit("/", 1)[-1]]
        status = 206 if start else 200
        if cut and data is BIG:
            return httpx.Response(status, stream=Cut(data[start : start + cut.pop(0)]))
        return httpx.Response(status, content=data[start:])

    return httpx.Client(transport=httpx.MockTransport(handler))


def parts(folder):
    return [p.name for p in folder.glob("*.part")]


def test_a_lost_connection_goes_on_where_it_stopped(folder):
    asked, steps = [], []
    local_speech.install(SPEC, steps.append, http=server(asked, cut=[1_500_000, 700_000]))
    assert [start for _, name, start in asked if name == "encoder.onnx"] == [0, 1_500_000, 2_200_000]
    assert (folder / "encoder.onnx").read_bytes() == BIG and parts(folder) == []
    assert steps == sorted(steps) and steps[-1] == 1.0


def test_what_arrived_before_the_line_went_dead_is_used_next_time(folder):
    with pytest.raises(LocalSpeechError, match="Download failed .ReadError.. Check your connection"):
        local_speech.install(SPEC, http=server([], cut=[2_000_000, 0, 0]))
    assert len(parts(folder)) == 1 and not local_speech.installed(SPEC)
    asked = []
    local_speech.install(SPEC, http=server(asked))
    assert asked == [("first", "encoder.onnx", 2_000_000)]  # the small file is there already
    assert local_speech.installed(SPEC) and parts(folder) == []


@pytest.mark.parametrize("ranges", [True, False])
def test_a_damaged_part_is_thrown_away(folder, ranges):
    folder.mkdir(parents=True)
    sha = hashlib.sha256(BIG).hexdigest()
    (folder / f"encoder.onnx.{sha[:8]}.part").write_bytes(b"x" * 1_000_000)
    local_speech.install(SPEC, http=server([], ranges=ranges))
    assert (folder / "encoder.onnx").read_bytes() == BIG and parts(folder) == []


def test_a_mirror_answers_when_the_first_place_is_gone(folder):
    asked = []
    local_speech.install(SPEC, http=server(asked, missing=["first"]))
    assert local_speech.installed(SPEC)
    assert [(repo, name) for repo, name, _ in asked] == [
        ("first", "tokens.txt"),
        ("second", "tokens.txt"),
        ("first", "encoder.onnx"),
        ("second", "encoder.onnx"),
    ]


def test_a_cancel_leaves_no_partial_file(folder):
    def cancelled(p):
        if p > 0.5:
            sys.exit(143)

    with pytest.raises(SystemExit):
        local_speech.install(SPEC, cancelled, http=server([]))
    assert parts(folder) == [] and not local_speech.installed(SPEC)


def test_the_word_cancel_on_stdin_stops_the_program(monkeypatch):
    read, write = os.pipe()
    monkeypatch.setattr(sys, "stdin", open(read))
    stopped = threading.Event()
    monkeypatch.setattr(local_speech._thread, "interrupt_main", lambda signum: stopped.set())
    local_speech.cancel_on_request()
    os.write(write, b"cancel\n")
    assert stopped.wait(5)


def test_a_full_disk_is_said_before_anything_is_downloaded(folder, monkeypatch, capsys):
    usage = namedtuple("usage", "total used free")
    monkeypatch.setattr(shutil, "disk_usage", lambda _: usage(10, 5, 5_000_000))
    with pytest.raises(LocalSpeechError, match="Not enough space on .*: the speech model needs 3 MB and 5 MB are free"):
        local_speech.install(SPEC, http=server([]))
    assert main(["speech-model", "install", SPEC]) == 1
    assert capsys.readouterr().out.startswith("error Not enough space")


def test_a_model_already_here_is_checked_and_not_written_again(folder):
    local_speech.install(SPEC, http=server([]))
    before = (folder / "encoder.onnx").stat().st_mtime_ns
    local_speech.install(SPEC, http=server([], missing=["first", "second"]))
    assert (folder / "encoder.onnx").stat().st_mtime_ns == before


def test_status_as_json_is_what_an_app_lists(folder, capsys):
    local_speech.install(SPEC, http=server([]))
    assert main(["speech-model", "status", "--json"]) == 0
    rows = json.loads(capsys.readouterr().out)
    assert {r["id"]: r["state"] for r in rows}[SPEC] == "ready"
    assert rows[0]["id"] == local_speech.DEFAULT and rows[0]["default"] and not rows[1]["default"]
    assert all(r["name"] and r["note"] and r["size_mb"] >= 0 for r in rows)
    assert main(["speech-model", "remove", "nope"]) == 2


# ------------------------------------------------------------------ automatic


def test_automatic_takes_the_best_model_that_knows_the_language(monkeypatch):
    here = set()
    monkeypatch.setattr(local_speech, "installed", lambda spec: spec in here)
    monkeypatch.setattr(local_speech, "DEFAULT", "parakeet:110m")  # of a Windows PC outside India
    assert local_speech.pick() is None and "No speech model" in (
        local_speech.problem("local") or local_speech.NO_RUNTIME
    )
    here.update({"whisper:small", "parakeet:v3", "parakeet:110m"})
    assert local_speech.pick() == local_speech.DEFAULT
    assert local_speech.pick("fr") == "parakeet:v3"  # the small one knows English only
    assert local_speech.pick("hi") == "whisper:small"
    here.add("shruti:hinglish")
    assert local_speech.pick() == "parakeet:110m" and local_speech.pick("hi") == "shruti:hinglish"
    monkeypatch.setattr(local_speech, "DEFAULT", "shruti:hinglish")
    assert local_speech.pick() == "shruti:hinglish"
    assert local_speech.is_local("local")


def test_the_model_for_hindi_brings_the_one_for_english(folder, monkeypatch):
    """Two models listen, so both are downloaded, and one alone does not count."""
    hindi = local_speech.MODELS["shruti:hinglish"]
    assert hindi.beside == "parakeet:110m"
    got, seen = [], []
    monkeypatch.setattr(local_speech, "_download", lambda client, urls, target, size, sha, report: got.append(target))
    monkeypatch.setattr(local_speech, "installed", lambda spec: spec in seen)
    local_speech.install("shruti:hinglish", http=server([]))
    folders = [p.parent.name for p in got]
    english = local_speech.MODELS["parakeet:110m"]
    assert folders == [english.folder] * len(english.files) + [hindi.folder] * len(hindi.files)
    got.clear()
    seen.append("parakeet:110m")
    local_speech.install("shruti:hinglish", http=server([]))
    assert {p.parent.name for p in got} == {hindi.folder}
    sizes = {m["id"]: m["size_mb"] for m in local_speech.catalog()}
    assert sizes["shruti:hinglish"] > sizes["parakeet:110m"]


@pytest.mark.skipif(sys.platform != "win32", reason="reads the registry of Windows")
def test_a_pc_in_india_gets_the_model_for_hindi(monkeypatch):
    import winreg

    values = {"Nation": "244", "Languages": ["en-US"]}

    class Key:
        def __enter__(self):
            return self

        def __exit__(*_):
            return None

    monkeypatch.setattr(winreg, "OpenKey", lambda *_: Key())
    monkeypatch.setattr(winreg, "QueryValueEx", lambda key, name: (values[name], 1))
    assert not local_speech.in_india()
    values["Languages"] = ["en-US", "en-IN"]
    assert local_speech.in_india()
    values.update(Nation="113", Languages=["en-US"])
    assert local_speech.in_india()


# ------------------------------------------------------- a model that does not start


def test_a_damaged_model_is_named_and_counts_as_missing(folder):
    local_speech.install(SPEC, http=server([]))
    (folder / "encoder.onnx").write_bytes(b"\0" * len(BIG))
    assert local_speech.installed(SPEC)  # the size is right
    error = local_speech._why_not_loaded(SPEC, RuntimeError("INVALID_PROTOBUF"))
    assert str(error) == "Speech model damaged. Download it again." and "Settings > Voice" in error.detail
    assert not local_speech.installed(SPEC) and (folder / "tokens.txt").is_file()


@pytest.mark.parametrize(
    "exc,short,detail",
    [
        (ImportError("DLL load failed while importing onnxruntime_pybind11_state"), "Visual C++", "vc_redist.x64.exe"),
        (MemoryError(), "Not enough memory", "Close a program"),
        (RuntimeError("[ONNXRuntimeError] : 6 : bad allocation"), "Not enough memory", "Close a program"),
        (RuntimeError("something else"), "did not start", "Restart Freefall"),
    ],
)
def test_every_failure_is_one_plain_sentence(folder, exc, short, detail):
    local_speech.install(SPEC, http=server([]))
    error = local_speech._why_not_loaded(SPEC, exc)
    assert short in str(error) and len(str(error)) <= 40 and detail in error.detail
    assert local_speech.installed(SPEC)


# --------------------------------------------------------------------- memory


def test_the_model_leaves_memory_when_nobody_speaks_for_a_while(monkeypatch):
    loads = []

    class Model:
        def __init__(self, spec):
            self.spec = spec
            loads.append(spec)

        def transcribe(self, pcm, rate, hint=""):
            return "hello"

    def wait_until(done):
        deadline = time.monotonic() + 5
        while not done() and time.monotonic() < deadline:
            time.sleep(0.01)
        return done()

    monkeypatch.setattr(local_speech, "problem", lambda spec: None)
    monkeypatch.setattr(local_speech, "Model", Model)
    monkeypatch.setattr(local_speech, "_model", None)
    monkeypatch.setattr(local_speech, "_sleeper", None)
    monkeypatch.setattr(local_speech, "IDLE_S", 0.1)
    assert local_speech._run(SPEC, b"", 16000) == "hello"
    assert wait_until(lambda: local_speech._model is None)
    local_speech.LocalTranscription(SPEC).wake()  # somebody starts to speak
    assert wait_until(lambda: local_speech._model is not None) and loads == [SPEC, SPEC]
    local_speech.keep(True)  # hands-free listens
    time.sleep(0.35)
    assert local_speech._model is not None
    local_speech.keep(False)
    assert wait_until(lambda: local_speech._model is None)


def test_a_long_recording_is_cut_in_a_pause():
    np = pytest.importorskip("numpy")
    rate = local_speech.RATE
    wave = np.ones(60 * rate, np.float32)
    wave[20 * rate : 20 * rate + rate // 2] = 0.01  # the speaker breathes here ...
    wave[41 * rate : 41 * rate + rate // 2] = 0.01  # ... and here
    parts = list(local_speech._pieces(np, wave))
    assert [round(len(p) / rate) for p in parts] == [20, 21, 19]
    assert sum(map(len, parts)) == len(wave)
    assert len(list(local_speech._pieces(np, wave[: 24 * rate]))) == 1


# ------------------------------------------------------- the decoder of parakeet.py


def test_the_transducer_loop_moves_by_the_frames_it_is_told():
    np = pytest.importorskip("numpy")
    from freefall.audio.parakeet import SplitTransducer

    vocab = [" open", " note", "pad", "<blk>"]
    # frame: (token, frames to move on). Two tokens on frame 1; frame 2 is skipped.
    script = {0: [(3, 1)], 1: [(0, 0), (1, 2)], 3: [(2, 1)], 4: [(3, 0)], 5: [(3, 4)]}

    class Session:
        def __init__(self, run):
            self.run = run

    def join(_, feed):
        t = int(feed["encoder_outputs"][0, 0, 0])
        token, skip = script[t].pop(0)
        scores = np.zeros((1, 1, 1, 4 + 5), np.float32)
        scores[..., token] = scores[..., 4 + skip] = 1
        return [scores]

    tdt = SplitTransducer.__new__(SplitTransducer)
    tdt.np, tdt.vocab, tdt.blank, tdt.names, tdt.state_size = np, vocab, 3, ["t", "n", "a", "b"], 2
    tdt.features = lambda wave, n: (np.zeros((1, 80, 9)), np.array([9]))
    tdt.encoder = Session(lambda *_: (np.arange(6, dtype=np.float32).reshape(1, 1, 6), np.array([6])))
    tdt.decoder = Session(lambda *_: [np.zeros((1, 2, 1), np.float32)] * 4)
    tdt.joiner = Session(join)
    assert tdt.recognize(np.zeros(16000, np.float32)) == "open notepad"
