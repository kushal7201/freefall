"""Speech-to-text on this computer: a small catalog of open models, run by
ONNX Runtime on the CPU through onnx-asr.

Specs: `parakeet:110m`, `shruti:hinglish` (Hindi, English and both mixed: two
small models), `parakeet:v3`, `canary:180m-flash`, `whisper:small`,
`whisper:turbo`, and `local`: the best of them that is on this computer.
A model is fetched once with `freefall speech-model install <spec>`, pinned to
one revision and checked against the hashes below. After that nothing leaves
the machine to transcribe. FREEFALL_MODELS_DIR moves the models to another
folder, for example on another disk.

One model is in memory at a time. It is freed after a few idle minutes
(Parakeet 110M takes about 400 MB) and loaded again while the next request is
still being spoken.

Needs the `local-stt` extra (onnx-asr, onnxruntime, numpy). Freefall.dmg's
brain ships with it (hashed in scripts/brain-lock.txt) and install.sh adds it
on Python 3.12 or 3.13. Nothing installs Python packages at runtime: only
the model files are downloaded, each checked against its SHA-256.
"""

from __future__ import annotations

import _thread
import asyncio
import errno
import hashlib
import importlib.metadata
import os
import shutil
import signal
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import BinaryIO, Callable, Iterable

import httpx

from .. import pipes

RATE = 16_000
# More is slower for Parakeet on the machines measured. Two on Windows, so a
# small laptop stays usable while it listens.
THREADS = 2 if sys.platform == "win32" else 4
CHUNK = 1 << 20
IDLE_S = 600.0  # the model leaves memory after this long without a request
RETRY_WAITS_S = (0.0, 1.0, 3.0, 8.0)  # before each try of a download that was cut off
SPARE_BYTES = 64 << 20  # left free on the disk after a download
# A longer recording is cut at a quiet moment: Whisper hears 30 s at most, and
# the memory the others take grows with the length.
PIECE_S = 24


UNSUPPORTED = (
    "On-device speech needs Python 3.12 or 3.13; Freefall runs on "
    f"{sys.version_info[0]}.{sys.version_info[1]} here. Install Python 3.13, delete the .venv folder in the Freefall folder, then run: make app"
)


NO_CPP = (
    "Speech recognition needs the Microsoft Visual C++ runtime, and this PC has none or an old one. "
    "Install it from https://aka.ms/vs/17/release/vc_redist.x64.exe, then start Freefall again."
)


NO_RUNTIME = (
    "On-device speech is not part of this brain (the local-stt extra). Freefall.dmg includes it; "
    "for a source install with Python 3.12 or 3.13, run in the Freefall folder: make app"
)


@dataclass(frozen=True)
class LocalModel:
    folder: str
    repo: str
    revision: str
    files: dict[str, tuple[str, int, str]]  # saved name: (name in the repo, bytes, sha256)
    kind: str  # onnx-asr's model type, or SPLIT
    variant: str  # the file name suffix onnx-asr looks for
    languages: tuple[str, ...] = ()  # must be told the language, one of these; () detects it
    mirrors: tuple[tuple[str, str], ...] = ()  # (repo, revision) with the same files, when the first is gone
    speaks: tuple[str, ...] = ()  # understands only these languages; () many
    name: str = ""  # in the app's list
    note: str = ""
    beside: str = ""  # the model that listens with it, downloaded with it


SPLIT = "parakeet-split"  # audio/parakeet.py
BOTH = "hindi-english"  # audio/shruti.py beside an English model (audio/bilingual.py)
MODELS = {
    # The default on Windows: on a two-core laptop it answers in about half a
    # second, where v3 needs 1.5 s and more than twice the memory. The files
    # are the k2-fsa project's release for sherpa-onnx; several people keep
    # the same bytes on Hugging Face, and the hashes decide.
    "parakeet:110m": LocalModel(
        "parakeet-tdt-110m-en-int8",
        "akm9191/sherpa-onnx-parakeet-tdt-110m-int8",
        "c15c8bf5d4d9b189fb45b423b285a2dffae39064",
        {
            "tokens.txt": ("tokens.txt", 9953, "450e56bd2f036fe5b6aa821865838cc5aa9d8b0106134ce9a9ba0664abe6cd10"),
            "joiner.int8.onnx": (
                "joiner.int8.onnx",
                1411403,
                "bf7dff69e9f2cdbe9943d70da358f38b361c115ba0105bae7e908e0d6ec782f6",
            ),
            "decoder.int8.onnx": (
                "decoder.int8.onnx",
                3955863,
                "f7c331c5504c2e593c76ed22b728e3f554af6c4a383dde862e719ced08b1da19",
            ),
            "encoder.int8.onnx": (
                "encoder.int8.onnx",
                131113202,
                "0f35509ddeb9b39002fb077d979a9fe74f06eb0bc4dd5c34f512f82e5111d657",
            ),
        },
        SPLIT,
        "int8",
        mirrors=(
            (
                "punitd/sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8",
                "66a4fa70643dc7ce25c9b38b2f87e1b35ddad33d",
            ),
            ("krut42/voice-parakeet-tdt-110m-en-int8", "d5b332d3956a2cae93c092425e7c7d3418be5361"),
        ),
        speaks=("en",),
        name="Parakeet 110M",
        note="English. Small and quick, for laptops without a graphics card.",
    ),
    # Shruti-1 Hindi by Udgam Labs (Apache 2.0): its int8 export. On the same
    # two cores it writes a sentence of three seconds in 0.4 s, and gets six
    # words in a hundred of read Hindi wrong, where Parakeet, which knows no
    # Hindi, gets two in three.
    "shruti:hinglish": LocalModel(
        "shruti-hi-int8",
        "udgamlabs/Shruti-ONNX",
        "a15d53d46583a36213432797e4f5318d9f552437",
        {
            "shruti.json": (
                "hi/onnx-int8/shruti.json",
                94153,
                "82aa655fef9ace280b626f5cfbbbe9a9e417c5c997a2708480e65d33ec3bdc45",
            ),
            "frontend.onnx": (
                "hi/onnx-int8/frontend.onnx",
                911143,
                "0457d948c74b62e12b5d652d275269331092e13b22a2cdf64d2773c639a2b276",
            ),
            "encoder.onnx": (
                "hi/onnx-int8/encoder.onnx",
                19633861,
                "b26a33cedf74ce11f13ad3854f3c0a34e7272c4e2dfd0d5cd2818185b029b996",
            ),
            "decoder.onnx": (
                "hi/onnx-int8/decoder.onnx",
                32293075,
                "777870e340af2c5a9513f8bef14ecf0c2d57ba7dbfe8682a99674ec58dbd6f70",
            ),
        },
        BOTH,
        "int8",
        speaks=("hi", "en"),
        name="Hindi + English",
        note="Hindi, English, and both in one sentence. Small and quick. Writes Hindi in Hindi letters.",
        beside="parakeet:110m",
    ),
    "parakeet:v3": LocalModel(
        "parakeet-tdt-0.6b-v3-int8",
        "istupakov/parakeet-tdt-0.6b-v3-onnx",
        "676e7dfc730a954fba4463b3c03611ab513fa273",
        {
            "config.json": ("config.json", 131, "7bca5613d27a6afbd685bc7fed04a216e75370c5e62db1d14dbd97bbdc8b29cd"),
            "vocab.txt": ("vocab.txt", 93939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
            "decoder_joint-model.int8.onnx": (
                "decoder_joint-model.int8.onnx",
                18202004,
                "eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70",
            ),
            "encoder-model.int8.onnx": (
                "encoder-model.int8.onnx",
                652183999,
                "6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09",
            ),
        },
        "nemo-conformer-tdt",
        "int8",
        speaks=tuple("en bg hr cs da nl et fi fr de el hu it lv lt mt pl pt ro sk sl es sv ru uk".split()),
        name="Parakeet v3",
        note="25 European languages. More accurate, but two to four times slower and about 1 GB of memory.",
    ),
    # The int8 encoder invents text on CPUs without VNNI (Intel Macs), so this
    # pairs the full-precision encoder with the int8 decoder.
    "canary:180m-flash": LocalModel(
        "canary-180m-flash-mix",
        "istupakov/canary-180m-flash-onnx",
        "a5a8427ca53ed2a2f3e7ef61b7bb5fe9c77b50cb",
        {
            "config.json": ("config.json", 193, "9aaa81c1b2c812b338e9ad4fbe008ce5e8f0dea54adcf7730b5409af0e494734"),
            "vocab.txt": ("vocab.txt", 53555, "2dae6fc7815f9640645e0c765522b278ee0cef49b482d91f6913e334628d3e77"),
            "decoder-model.mix.onnx": (
                "decoder-model.int8.onnx",
                85230868,
                "ee46ef52e0c998483814808e6fac5e7bb004e1356aadd478b237fb15798fc5bd",
            ),
            "encoder-model.mix.onnx": (
                "encoder-model.onnx",
                497185209,
                "26bb3b5d51019dc52ab2896204e39544b1df38612c36a9f653db44380fa37bff",
            ),
        },
        "nemo-conformer-aed",
        "mix",
        ("en", "de", "es", "fr"),
        speaks=("en", "de", "es", "fr"),
        name="Canary 180M Flash",
        note="English, French, German or Spanish.",
    ),
    "whisper:small": LocalModel(
        "whisper-small-quantized",
        "onnx-community/whisper-small",
        "36050c46d777d46dc4b5f43f6d90574fc38f8732",
        {
            "config.json": ("config.json", 2227, "457854d452f17661e197d74aee12b8e74fb75ba30ebfaa7426d0d61ea1e08a18"),
            "vocab.json": ("vocab.json", 1036584, "50d6a919f0a0601d56a04eb583c780d18553aa388254ba3158eb6a00f13e2c1a"),
            "added_tokens.json": (
                "added_tokens.json",
                34604,
                "9715fd2243b6f06a5858b5e32950d2853f73dd5bc201aafcf76f5082a2d8acd1",
            ),
            "encoder_model_quantized.onnx": (
                "onnx/encoder_model_quantized.onnx",
                92326160,
                "a43a83f3c5361cd591cfa7c36f14b43cf7cb22f47a415cc14a8d557be800fa92",
            ),
            "decoder_model_merged_quantized.onnx": (
                "onnx/decoder_model_merged_quantized.onnx",
                156750845,
                "ec07c3cbb64172c39791e26ee870a65ac22b458c36722bfe2776b3dbf741e0c9",
            ),
        },
        "whisper",
        "quantized",
        name="Whisper Small",
        note="99 languages. Slow on a small laptop and weak on single words.",
    ),
    "whisper:turbo": LocalModel(
        "whisper-large-v3-turbo-quantized",
        "onnx-community/whisper-large-v3-turbo",
        "360ebcde2559d60bb474678be3c1de9ef347d01a",
        {
            "config.json": ("config.json", 1332, "35cd83669f75bc2867f3b3a4461850392d5e308cd6ea951c3700539883c28df1"),
            "vocab.json": ("vocab.json", 1036558, "e2aa043ef015641d363d8288e7c241c85e36a5c761fb303598e0710233344387"),
            "added_tokens.json": (
                "added_tokens.json",
                34648,
                "3c51f66c4c21f9e126970078f11ae77a78c74aee8df606ee9daba86e467108e0",
            ),
            "encoder_model_quantized.onnx": (
                "onnx/encoder_model_quantized.onnx",
                644822195,
                "d2f853dc3254fdc0079f55dd4433ea716ac98ec5574d3b475f288f2a77cebba9",
            ),
            "decoder_model_merged_quantized.onnx": (
                "onnx/decoder_model_merged_quantized.onnx",
                439936716,
                "61481bd3be3a445d5a4b9070e8f8b2c6cc4fbbbbdc9f0e7ed048a132b8b84e0d",
            ),
        },
        "whisper",
        "quantized",
        name="Whisper Turbo",
        note="99 languages, accurate. Too slow without a fast computer; up to 4 GB of memory.",
    ),
}


def in_india() -> bool:
    """The region this Windows PC is set to, or a language of India among the
    user's: Hindi is spoken there next to English, often in one sentence."""
    if sys.platform != "win32":
        return False
    import winreg

    def value(path: str, name: str):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
                return winreg.QueryValueEx(key, name)[0]
        except OSError:
            return ""

    languages = value(r"Control Panel\International\User Profile", "Languages") or []
    return str(value(r"Control Panel\International\Geo", "Nation")) == "113" or any(
        str(tag).lower().startswith("hi") or str(tag).lower().endswith("-in") for tag in languages
    )


DEFAULT = "parakeet:v3" if sys.platform != "win32" else "shruti:hinglish" if in_india() else "parakeet:110m"
AUTO = "local"  # the best installed model, looked up for every request


class LocalSpeechError(RuntimeError):
    """The local model cannot run. The message is for the user.

    `detail`: the whole reason, for brain.log, when the message is the short
    line push to talk shows (the app's overlay fits 40 characters)."""

    def __init__(self, message: str, detail: str | None = None):
        super().__init__(message)
        self.detail = detail or message


def is_local(spec: str) -> bool:
    return spec == AUTO or spec in MODELS


def ranking() -> list[str]:
    """The models, best for this computer first. The one for Hindi is asked
    for by people who speak it: elsewhere it stands behind the others."""
    return sorted(MODELS, key=lambda spec: (spec != DEFAULT, MODELS[spec].kind == BOTH, MODELS[spec].speaks == ("en",)))


def pick(language: str = "") -> str | None:
    """What `local` stands for now: the best installed model that understands
    `language` (ISO 639-1; "" for none set), or None."""
    # One that was made for the language goes before one that knows a hundred.
    for spec in sorted(ranking(), key=lambda spec: bool(language) and language not in MODELS[spec].speaks):
        speaks = MODELS[spec].speaks
        if (not language or not speaks or language in speaks) and installed(spec):
            return spec
    return None


def models_root() -> Path:
    root = os.environ.get("FREEFALL_MODELS_DIR")
    if root:
        return Path(root).expanduser()
    if sys.platform == "darwin":
        return Path.home() / "Library/Application Support/Freefall/models"
    return Path.home() / ".freefall/models"


def model_dir(spec: str) -> Path:
    return models_root() / MODELS[spec].folder


def other_copies() -> list[Path]:
    """Model folders of another app that may hold the same files (Handy)."""
    return [Path.home() / "Library/Application Support/com.pais.handy/models"] if sys.platform == "darwin" else []


def python_supported() -> bool:
    """The versions the extra's pins have wheels for (pyproject.toml)."""
    return (3, 12) <= sys.version_info[:2] < (3, 14)


def runtime_available() -> bool:
    """Whether the `local-stt` extra is installed. pip and uv write INSTALLER
    after a package's files, so an interrupted install does not count."""
    try:
        return all(
            importlib.metadata.distribution(d).read_text("INSTALLER") for d in ("onnx-asr", "onnxruntime", "numpy")
        )
    except importlib.metadata.PackageNotFoundError:
        return False


def cpp_runtime_missing() -> bool:
    """ONNX Runtime needs Microsoft's C++ runtime; a fresh Windows has none."""
    if sys.platform != "win32":
        return False
    import ctypes

    try:
        for dll in ("vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll"):
            ctypes.WinDLL(dll)
    except OSError:
        return True
    return False


def problem(spec: str) -> str | None:
    """Why this model cannot run now and what to do about it, or None."""
    if not python_supported():
        return UNSUPPORTED
    if not runtime_available():
        return NO_RUNTIME
    if cpp_runtime_missing():
        return NO_CPP
    if spec == AUTO:
        if pick() is None:
            return (
                "No speech model is on this computer yet. Download one in Settings > Voice, or run: "
                f"freefall speech-model install {DEFAULT}"
            )
    elif not installed(spec):
        return (
            f"The speech model {spec} is not downloaded. Download it in Settings > Voice, or run: "
            f"freefall speech-model install {spec}"
        )
    return None


def downloaded(exclude: str = "") -> str | None:
    """A speech model on this computer that can run now, other than `exclude`:
    push to talk's fallback when the configured speech-to-text cannot work."""
    if exclude == AUTO:
        exclude = pick() or ""  # it has just been tried
    for spec in ranking():
        if spec != exclude and problem(spec) is None:
            return spec
    return None


def installed(spec: str) -> bool:
    """Sizes only: the hashes were checked when the files were written."""
    folder, model = model_dir(spec), MODELS[spec]
    return all(
        (folder / n).is_file() and (folder / n).stat().st_size == size for n, (_, size, _) in model.files.items()
    ) and (not model.beside or installed(model.beside))


def _size(spec: str) -> int:
    """Bytes, with the model that listens beside it."""
    model = MODELS[spec]
    return sum(size for _, size, _ in model.files.values()) + (_size(model.beside) if model.beside else 0)


def catalog() -> list[dict]:
    """The models as an app lists them, best for this computer first."""
    ready = python_supported() and runtime_available()
    return [
        {
            "id": spec,
            "name": MODELS[spec].name,
            "size_mb": round(_size(spec) / 1e6),
            "note": MODELS[spec].note,
            "state": "ready" if ready and installed(spec) else "missing",
            "default": spec == DEFAULT,
        }
        for spec in ranking()
    ]


# ------------------------------------------------------------------ download
def _claim(f: BinaryIO) -> bool:
    """Whether this program is the only one writing to `f`."""
    try:
        if sys.platform == "win32":
            import msvcrt

            f.seek(1 << 40)  # beyond any data: the lock must not block reading it
            msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
            f.seek(0)
        else:
            import fcntl

            fcntl.flock(f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        return False
    return True


def _open_part(target: Path, sha: str) -> tuple[BinaryIO, Path]:
    """The file a download grows in. Its name is always the same, so a
    download that was cut off goes on where it stopped; a second installer at
    the same time gets a file of its own."""
    path = target.with_name(f"{target.name}.{sha[:8]}.part")
    f = path.open("r+b" if path.exists() else "w+b")
    if _claim(f):
        return f, path
    f.close()
    fd, temp = tempfile.mkstemp(prefix=f"{target.name}.", suffix=".part", dir=target.parent)
    return os.fdopen(fd, "w+b"), Path(temp)


def _blocks(f: BinaryIO) -> Iterable[bytes]:
    f.seek(0)
    while chunk := f.read(CHUNK):
        yield chunk


def _intact(path: Path, sha: str, report: Callable[[int], None] = lambda _: None) -> bool:
    digest, got = hashlib.sha256(), 0
    with path.open("rb") as f:
        for chunk in _blocks(f):
            digest.update(chunk)
            got += len(chunk)
            report(got)
    return digest.hexdigest() == sha


def _download(
    client: httpx.Client, urls: list[str], target: Path, size: int, sha: str, report: Callable[[int], None]
) -> None:
    """One file, from the first address that has it. It appears under its name
    only after its hash matched. A lost connection is tried again, and what
    arrived stays for the next install; anything else (a cancel, a full disk,
    the wrong content) leaves nothing behind."""
    f, part = _open_part(target, sha)
    keep = False
    try:
        with f:
            digest, got = hashlib.sha256(), 0
            for chunk in _blocks(f):
                digest.update(chunk)
                got += len(chunk)
            fresh = got == 0  # nothing of an earlier download is in it

            def again() -> None:
                nonlocal digest, got, fresh
                f.seek(0)
                f.truncate()
                digest, got, fresh = hashlib.sha256(), 0, True

            for url in urls:
                lost: httpx.HTTPError | None = None
                for wait in RETRY_WAITS_S:
                    if got >= size and not (got == size and digest.hexdigest() == sha):
                        if fresh:
                            break  # all of it arrived and it is something else
                        again()
                    if got == size:
                        break
                    if lost is not None:
                        time.sleep(wait)
                    try:
                        with client.stream("GET", url, headers={"Range": f"bytes={got}-"} if got else {}) as resp:
                            resp.raise_for_status()
                            if got and resp.status_code != 206:  # the server sends all of it again
                                again()
                            for chunk in resp.iter_bytes():  # as it arrives: nothing is lost with the line
                                got += len(chunk)
                                if got > size:
                                    break
                                f.write(chunk)
                                digest.update(chunk)
                                report(got)
                        lost = None
                    except httpx.HTTPStatusError as exc:
                        lost = exc
                        break  # it is not there: the next address
                    except httpx.TransportError as exc:
                        lost = exc
                        if not got and wait:
                            break  # no connection at all: say so soon
                if not isinstance(lost, httpx.HTTPStatusError):
                    break
            if lost is not None:
                keep = got > 0
                raise LocalSpeechError(
                    f"Download failed ({type(lost).__name__}). Check your connection and try again."
                ) from lost
            if got != size or digest.hexdigest() != sha:
                raise LocalSpeechError(f"The downloaded file {target.name} is not the expected one. Try again.")
        part.replace(target)
    finally:
        if not keep:
            part.unlink(missing_ok=True)


def _sweep(folder: Path) -> None:
    """Parts nobody finished in a day: another version's, or another file's."""
    for part in folder.glob("*.part"):
        try:
            if time.time() - part.stat().st_mtime > 24 * 3600:
                part.unlink()
        except OSError:
            pass  # in use, or already gone


def _check_space(folder: Path, model: LocalModel) -> None:
    need = 0
    for name, (_, size, sha) in model.files.items():
        target = folder / name
        if not (target.is_file() and target.stat().st_size == size):
            part = target.with_name(f"{name}.{sha[:8]}.part")
            need += size - (part.stat().st_size if part.is_file() else 0)
    free = shutil.disk_usage(folder).free
    if need and free < need + SPARE_BYTES:
        raise LocalSpeechError(
            f"Not enough space on {folder.anchor or folder}: the speech model needs {need / 1e6:.0f} MB and "
            f"{free / 1e6:.0f} MB are free. Free some space, or set FREEFALL_MODELS_DIR to a folder on another disk."
        )


def install(
    spec: str,
    progress: Callable[[float], None] = lambda _: None,
    *,
    copies: Iterable[Path] | None = None,
    http: httpx.Client | None = None,
) -> Path:
    """Copy or download the model. A file appears under its name only after
    its hash matched, so a stopped download never looks installed."""
    model = MODELS[spec]
    folder = model_dir(spec)
    if model.beside and not installed(model.beside):
        share = _size(model.beside) / _size(spec)
        whole = progress
        install(model.beside, lambda part: whole(part * share), copies=copies, http=http)

        def progress(part: float) -> None:
            whole(share + part * (1 - share))

    try:
        folder.mkdir(parents=True, exist_ok=True)
    except OSError as exc:
        raise LocalSpeechError(f"Cannot create the speech model folder: {exc.strerror or exc}") from exc
    total = sum(size for _, size, _ in model.files.values())
    done = 0
    client = http or httpx.Client(follow_redirects=True, timeout=httpx.Timeout(30.0))
    try:
        _sweep(folder)
        _check_space(folder, model)
        for name, (remote, size, sha) in model.files.items():
            target = folder / name

            def report(got: int, done=done) -> None:
                progress(min(1.0, (done + got) / total))

            def same_size(path: Path, size=size) -> bool:
                return path.is_file() and path.stat().st_size == size

            if not (same_size(target) and _intact(target, sha, report)):
                for other in other_copies() if copies is None else copies:
                    copy = other / model.folder / remote
                    if same_size(copy) and _intact(copy, sha, report):
                        _copy(copy, target)
                        break
                else:
                    places = ((model.repo, model.revision), *model.mirrors)
                    urls = [f"https://huggingface.co/{repo}/resolve/{rev}/{remote}" for repo, rev in places]
                    _download(client, urls, target, size, sha, report)
            done += size
    except OSError as exc:
        if exc.errno == errno.ENOSPC or getattr(exc, "winerror", None) == 112:
            raise LocalSpeechError(
                f"The disk {folder.anchor or folder} is full. Free some space and try again."
            ) from exc
        raise LocalSpeechError(f"Cannot save the speech model: {exc.strerror or exc}") from exc
    finally:
        if http is None:
            client.close()
    return folder


def cancel_on_request() -> None:
    """Stop this program like a SIGTERM when its starter writes `cancel` on
    stdin: on Windows it has no other way to ask, and a program that is killed
    cannot delete its partial file."""
    try:
        fd = sys.stdin.fileno()
        if os.isatty(fd):
            return
    except (AttributeError, OSError, ValueError):
        return  # no stdin

    def watch() -> None:
        heard = b""
        try:
            for data in pipes.chunks(fd):  # not sys.stdin: it must not be locked when the program ends
                heard = (heard + data)[-256:]
                if b"cancel" in heard:
                    _thread.interrupt_main(signal.SIGTERM)
                    return
        except OSError:
            pass

    threading.Thread(target=watch, name="cancel", daemon=True).start()


def _copy(source: Path, target: Path) -> None:
    fd, temp = tempfile.mkstemp(prefix=f"{target.name}.", suffix=".part", dir=target.parent)
    os.close(fd)
    try:
        shutil.copyfile(source, temp)
        Path(temp).replace(target)
    finally:
        Path(temp).unlink(missing_ok=True)


def remove(spec: str) -> None:
    folder = model_dir(spec)
    unload(spec)
    try:
        shutil.rmtree(folder)
    except OSError as exc:
        if isinstance(exc, FileNotFoundError) and not folder.exists():
            return
        raise LocalSpeechError(f"Cannot remove the speech model: {exc.strerror or exc}") from exc


# --------------------------------------------------------------------- run it
def language(supported: tuple[str, ...]) -> str:
    """The user's first preferred language the model knows, else its first."""
    wanted = [os.environ.get("FREEFALL_SPEECH_LANGUAGE", "")]
    if sys.platform == "darwin":
        try:
            from Foundation import NSLocale

            wanted += list(NSLocale.preferredLanguages())
        except ImportError:
            pass
    wanted.append(os.environ.get("LANG", ""))
    for tag in wanted:
        code = tag.replace("_", "-").split("-")[0].lower()
        if code in supported:
            return code
    return supported[0]


def _options(threads: int):
    import onnxruntime as ort

    opts = ort.SessionOptions()
    opts.intra_op_num_threads = min(threads, os.cpu_count() or 1)
    opts.log_severity_level = 3
    if sys.platform == "win32":
        # Threads with nothing to do sleep instead of spinning: two cores have
        # other work. Without the arena Parakeet 110M keeps 230 MB instead of
        # the 510 MB its longest sentence needed, at the same speed.
        opts.add_session_config_entry("session.intra_op.allow_spinning", "0")
        opts.enable_cpu_mem_arena = False
    return opts


def _why_not_loaded(spec: str, exc: Exception) -> LocalSpeechError:
    """What to tell the user when the model's files are there and it does not load."""
    if isinstance(exc, ImportError):
        if "DLL load failed" in str(exc):
            return LocalSpeechError("Speech needs the Visual C++ runtime.", NO_CPP)
        return LocalSpeechError("Speech model not ready. See Settings.", f"{NO_RUNTIME} ({exc})")
    if isinstance(exc, MemoryError) or "bad allocation" in str(exc) or "allocate memory" in str(exc):
        return LocalSpeechError(
            "Not enough memory for speech.",
            "Not enough free memory to understand speech. Close a program or two and try again.",
        )
    damaged = []
    for name, (_, _, sha) in MODELS[spec].files.items():
        path = model_dir(spec) / name
        try:
            if not _intact(path, sha):
                path.unlink()  # so it counts as not downloaded, and is fetched again
                damaged.append(name)
        except OSError:
            damaged.append(name)
    if damaged:
        return LocalSpeechError(
            "Speech model damaged. Download it again.",
            f"The speech model {spec} was damaged on the disk ({', '.join(damaged)}). "
            "Download it again in Settings > Voice.",
        )
    return LocalSpeechError(
        "Speech model did not start.",
        f"The speech model {spec} did not start ({type(exc).__name__}). Restart Freefall; if it stays, "
        "remove the model in Settings > Voice and download it again.",
    )


def _pieces(np, wave):
    """`wave` in parts of at most PIECE_S, each cut at the quietest moment of
    its second half, which in speech is a pause."""
    while len(wave) > PIECE_S * RATE:
        step, start = RATE // 20, PIECE_S * RATE // 2
        levels = np.square(wave[start : PIECE_S * RATE].reshape(-1, step)).sum(axis=1)
        calm = np.convolve(levels, np.ones(6), "valid")  # over 0.3 s, so not inside a word
        cut = start + (int(calm.argmin()) + 3) * step
        yield wave[:cut]
        wave = wave[cut:]
    yield wave


class Model:
    def __init__(self, spec: str):
        m = MODELS[spec]
        self.spec = spec
        try:
            import numpy as np
            import onnx_asr

            self.np = np
            self.options = {"language": language(m.languages)} if m.languages else {}
            self.hints = m.languages
            if m.kind == BOTH:
                from ..live.address import without_name
                from .bilingual import Bilingual
                from .shruti import Shruti

                hindi = Shruti(model_dir(spec), _options(THREADS), _options(1))
                self.asr = Bilingual(hindi, Model(m.beside).asr, without_name)
                self.hints = m.speaks  # the user's own setting, if there is one
            elif m.kind == SPLIT:
                from .parakeet import SplitTransducer

                self.asr = SplitTransducer(model_dir(spec), _options(THREADS), _options(1))
            else:
                self.asr = onnx_asr.load_model(
                    m.kind,
                    str(model_dir(spec)),
                    quantization=m.variant,
                    sess_options=_options(THREADS),
                    providers=["CPUExecutionProvider"],
                )
        except LocalSpeechError:
            raise  # of the model beside it
        except Exception as exc:
            raise _why_not_loaded(spec, exc) from exc

    def transcribe(self, pcm: bytes, rate: int, language_hint: str = "") -> str:
        np = self.np
        wave = np.frombuffer(pcm[: len(pcm) // 2 * 2], np.int16).astype(np.float32) / 32768
        if rate != RATE and len(wave):
            at = np.arange(int(len(wave) * RATE / rate)) * rate / RATE
            wave = np.interp(at, np.arange(len(wave)), wave).astype(np.float32)
        if len(wave) < RATE // 10:
            return ""
        # The loaded model is shared. Override its default only for this utterance.
        options = {"language": language_hint} if language_hint in self.hints else self.options
        texts = (str(self.asr.recognize(part, sample_rate=RATE, **options)).strip() for part in _pieces(np, wave))
        return " ".join(t for t in texts if t)


_model: Model | None = None
_lock = threading.Lock()  # one load, and one utterance at a time
_used_t = 0.0  # when the model was last used
_kept = 0  # hands-free listens: the model stays however long nobody speaks
_sleeper: threading.Timer | None = None


def _run(spec: str, pcm: bytes | None, rate: int = RATE, language_hint: str = "") -> str:
    global _model, _used_t
    with _lock:
        if spec == AUTO:
            spec = pick(language_hint) or pick() or AUTO
        if _model is None or _model.spec != spec:
            if why := problem(spec):
                raise LocalSpeechError(why)
            _model = None  # free the other one first
            _model = Model(spec)
        try:
            return _model.transcribe(pcm, rate, language_hint) if pcm is not None else ""
        finally:
            _used_t = time.monotonic()
            _sleep_later()


def _sleep_later() -> None:
    global _sleeper
    if _sleeper is None or not _sleeper.is_alive():
        _sleeper = threading.Timer(IDLE_S, _sleep)
        _sleeper.daemon = True
        _sleeper.start()


def _sleep() -> None:
    """Free the model when nothing used it for IDLE_S, else look again later."""
    global _model, _sleeper
    with _lock:
        _sleeper = None
        if _model is None:
            return
        if not _kept and time.monotonic() - _used_t >= IDLE_S * 0.99:
            _model = None
        else:
            _sleep_later()


def unload(spec: str | None = None) -> None:
    """Free the model now (any, or only `spec`)."""
    global _model
    with _lock:
        if _model is not None and spec in (None, _model.spec):
            _model = None


def keep(yes: bool) -> None:
    """Hold the model in memory while something listens all the time."""
    global _kept
    with _lock:
        _kept = max(0, _kept + (1 if yes else -1))


def preload(spec: str) -> None:
    """Load the model in the background, so the first request does not wait."""

    def load():
        try:
            _run(spec, None)
        except LocalSpeechError:
            pass  # the request itself says why

    if problem(spec) is None:
        threading.Thread(target=load, name="speech-model", daemon=True).start()


class LocalTranscription:
    def __init__(self, spec: str, language_hint: str = ""):
        self.name = spec
        self.language_hint = language_hint
        self.last_ms = 0.0

    async def warm(self) -> None:
        """Load the model now (seconds), so the first request does not wait."""
        await asyncio.to_thread(_run, self.name, None)

    def wake(self) -> None:
        """Someone started to speak: load the model if it left memory."""
        if _model is None:
            preload(self.name)

    async def transcribe(self, pcm: bytes, rate: int) -> str:
        t0 = time.perf_counter()
        text = await asyncio.to_thread(_run, self.name, pcm, rate, self.language_hint)
        self.last_ms = (time.perf_counter() - t0) * 1000
        return text
