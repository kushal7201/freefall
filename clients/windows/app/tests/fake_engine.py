"""Stands in for `freefall-windows.exe engine` (APP.md): the same JSON lines on
stdin and stdout, made-up answers, nothing captured, posted or started.

    set FREEFALL_ENGINE="...\\python.exe" "...\\fake_engine.py" --log FILE
    Freefall.exe --test

What is asked picks the scenario:

    scroll down, open ...    one step, done at once
    search ...               four steps
    send ..., delete ...     a step, then a question (confirm)
    what ..., how ...        an answer in Markdown
    fail                     an answer that is a problem
    notice                   a notice with a button to the model settings
    slow                     goes on until it is stopped
    timer                    a timer that is over at once
    share                    data would go to someone new: consent
    garbage                  lines that are no JSON, then an answer
    flood                    thousands of events, then an answer
    crash                    the process ends with code 3
    hang                     stops reading; only a kill ends it

--log FILE: every line the app sent, as it came, after {"start": pid}.
--no-model, --no-speech: nothing is installed yet. --voice-ready: a speech model is.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import threading
import time

VERSION = "0.0.0-fake"
CONSENT_WORDS = "Freefall reads your screen, your voice and the text of the app you are using on this PC only, while it is running."


class Engine:
    def __init__(self, args: argparse.Namespace):
        self.args = args
        self.lock = threading.Lock()
        self.log = open(args.log, "a", encoding="utf-8") if args.log else None
        self.settings: dict = {}
        self.accepted: list[str] | None = None
        self.need = ["OpenAI"] if args.hosted else []
        self.waiting: list[dict] = []
        self.connected = False
        self.number = 0
        self.stop = threading.Event()
        self.answers: dict[str, bool] = {}
        self.asked = threading.Condition()
        self.models = [] if args.no_model else [{"name": "qwen3-vl:4b-instruct", "size": 3_300_000_000, "vision": True, "loaded": False}]
        ready = "missing" if args.no_speech else "ready"
        self.speech = [
            {"id": "whisper:small", "name": "Whisper Small", "size_mb": 250, "note": "99 languages.", "state": ready},
            {"id": "parakeet:v3", "name": "Parakeet v3", "size_mb": 670, "note": "25 European languages.", "state": "missing"},
        ]
        self.memory = [{"kind": "preference", "text": "always reply in English", "at": time.time() - 900}]
        self.notes = [{"app": "Outlook", "lines": ["Sign with: Best, Priya"]}]
        self.history: list[dict] = []
        self.cancel: dict[str, threading.Event] = {}
        self.note({"start": os.getpid()})

    # ---- lines ----

    def note(self, what: dict) -> None:
        if self.log:
            with self.lock:
                self.log.write(json.dumps(what, ensure_ascii=False) + "\n")
                self.log.flush()

    def raw(self, data: bytes) -> None:
        with self.lock:
            sys.stdout.buffer.write(data)
            sys.stdout.buffer.flush()

    def say(self, ev: str, **fields) -> None:
        self.raw((json.dumps({"ev": ev, **fields}, ensure_ascii=False) + "\n").encode("utf-8"))

    def run(self) -> int:
        self.say("ready", version=VERSION, pid=os.getpid())
        for line in sys.stdin.buffer:
            try:
                m = json.loads(line.decode("utf-8"))
            except ValueError:
                self.note({"bad": len(line)})
                continue
            self.note(m)
            verb = str(m.get("do", ""))
            if verb == "quit":
                self.note({"end": "quit"})
                return 0
            if verb == "ask" and m.get("text") == "hang":
                time.sleep(3600)
            handler = getattr(self, "do_" + verb, None)
            if handler:
                handler(m)
        self.note({"end": "input closed"})
        return 0

    @staticmethod
    def later(work, *args) -> None:
        threading.Thread(target=work, args=args, daemon=True).start()

    # ---- the app asks ----

    def do_configure(self, m: dict) -> None:
        self.settings = m.get("settings", {})
        c = self.settings.get("consent")
        if c is not None:
            self.accepted = list(c)

    def covered(self) -> bool:
        return self.accepted is not None and all(n in self.accepted for n in self.need)

    def ask_consent(self) -> None:
        new = [n for n in self.need if n not in (self.accepted or [])]
        self.say("consent", recipients=self.need, new=new, text="" if self.need else CONSENT_WORDS)

    def brain(self, state: str, note: str = "") -> None:
        provider = self.settings.get("provider") or (f"ollama:{self.models[0]['name']}" if self.models else "")
        self.say("brain", state=state, note=note, provider=provider, stt=self.settings.get("stt") or "whisper:small", decider="local",
                 recipients=self.need, voice_local=True)

    def do_connect(self, m: dict) -> None:
        if not self.covered():
            self.ask_consent()
            return
        self.brain("starting")
        self.brain("connected")
        self.connected = True
        self.say("front", app="Notepad", exe="notepad.exe", pid=4242, started=133_000_000_000_000_001, pinned=False)

    def do_consent(self, m: dict) -> None:
        self.accepted = sorted(set(self.accepted or []) | set(m.get("accept", [])))
        if not self.connected:
            self.do_connect(m)
        waiting, self.waiting = self.waiting, []
        for w in waiting:
            self.do_ask(w)

    def do_ask(self, m: dict) -> None:
        text = str(m.get("text", ""))
        dry = bool(m.get("replay"))
        # A dry run of a simple command looks at nothing, so it needs no yes (the first look).
        if not self.covered() and not (dry and text == "scroll down"):
            self.waiting.append(m)
            self.ask_consent()
            return
        if text == "crash":
            self.raw(b'{"ev":"activity","state":"thinking","text":""}\n')
            os._exit(3)
        self.stop.clear()
        self.later(self.play, text, dry)

    def do_stop(self, m: dict) -> None:
        self.stop.set()
        with self.asked:
            self.asked.notify_all()
        self.say("key", name="escape")
        self.say("activity", state="idle", text="Stopped")

    def do_confirm(self, m: dict) -> None:
        with self.asked:
            self.answers[m["id"]] = bool(m["approved"])
            self.asked.notify_all()

    def do_talk(self, m: dict) -> None:
        if m.get("on"):
            self.stop.clear()
            self.say("activity", state="listening", text="")
            self.later(self.levels)
        else:
            self.say("activity", state="thinking", text="")
            self.stop.set()
            self.later(self.play, "scroll down", False, "voice")

    def levels(self) -> None:
        for i in range(60):
            if self.stop.is_set():
                return
            self.say("level", v=round(0.2 + 0.6 * abs((i % 10) - 5) / 5, 2))
            time.sleep(0.05)

    def do_live(self, m: dict) -> None:
        on = bool(m.get("on"))
        self.say("live", on=on, detail="Listening" if on else "", error="")
        if on:
            self.say("transcript", role="user", text="Freefall, scroll down", final=True)

    def do_target(self, m: dict) -> None:
        pinned = bool(m.get("pid"))
        app = next((a for a in self.apps() if a["pid"] == m.get("pid")), self.apps()[0])
        self.say("front", app=app["app"], exe=app["exe"], pid=app["pid"], started=app["started"], pinned=pinned)

    @staticmethod
    def apps() -> list[dict]:
        return [
            {"app": "Notepad", "exe": "notepad.exe", "pid": 4242, "started": 133_000_000_000_000_001, "title": "list - Notepad"},
            {"app": "Google Chrome", "exe": "chrome.exe", "pid": 4343, "started": 133_000_000_000_000_002, "title": "Inbox - Gmail"},
        ]

    def do_list(self, m: dict) -> None:
        what = m.get("what")
        items = {
            "apps": self.apps,
            "mics": lambda: [{"id": "mic-1", "name": "Microphone Array", "default": True}, {"id": "mic-2", "name": "Headset", "default": False}],
            "models": lambda: self.models,
            "speech": lambda: self.speech,
            "memory": lambda: self.memory,
            "history": lambda: self.history,
            "notes": lambda: self.notes,
        }.get(what)
        if items:
            self.say("list", what=what, items=items(), note="No model is installed yet." if what == "models" and not self.models else "")

    def do_clear(self, m: dict) -> None:
        if m.get("what") == "memory":
            self.memory = []
        if m.get("what") == "history":
            self.history = []
        self.do_list(m)

    def do_note(self, m: dict) -> None:
        app, text = m.get("app"), m.get("text")
        kept = [n for n in self.notes if n["app"] != app]
        lines = next((n["lines"] for n in self.notes if n["app"] == app), [])
        self.notes = kept + ([{"app": app, "lines": lines + [text]}] if text else [])

    def do_report(self, m: dict) -> None:
        self.say("report", text="Freefall report (fake)\nnothing to see")

    def do_speech(self, m: dict) -> None:
        model = next((s for s in self.speech if s["id"] == m.get("id")), None)
        if model is None:
            return
        if m["op"] == "cancel":
            self.cancel.setdefault(model["id"], threading.Event()).set()
        elif m["op"] == "remove":
            model["state"] = "missing"
            self.say("speech", id=model["id"], state="missing", progress=0, error="")
        elif m["op"] == "install":
            self.later(self.install, model)

    def install(self, model: dict) -> None:
        over = self.cancel[model["id"]] = threading.Event()
        for i in range(1, 11):
            if over.wait(0.1):
                model["state"] = "missing"
                self.say("speech", id=model["id"], state="missing", progress=0, error="")
                return
            self.say("speech", id=model["id"], state="installing", progress=i / 10, error="")
        model["state"] = "ready"
        self.say("speech", id=model["id"], state="ready", progress=1, error="")

    def do_pull(self, m: dict) -> None:
        name = m.get("name")
        if not name:
            for e in self.cancel.values():
                e.set()
            return
        self.later(self.pull, name)

    def pull(self, name: str) -> None:
        over = self.cancel[name] = threading.Event()
        if "broken" in name:
            self.say("pull", name=name, state="error", progress=0, error="There is no model with that name.")
            return
        for i in range(1, 11):
            if over.wait(0.1):
                return
            self.say("pull", name=name, state="running", progress=i / 10, error="")
        self.models.append({"name": name, "size": 2_000_000_000, "vision": True, "loaded": False})
        self.say("pull", name=name, state="done", progress=1, error="")

    # ---- scenarios ----

    def task(self, state: str, title: str, origin: str, started: float, note: str = "") -> None:
        ms = int((time.time() - started) * 1000)
        self.say("task", id=str(self.number), title=title, state=state, origin=origin, note=note, started=int(started), ms=ms)
        if state in ("done", "stopped"):
            self.history.insert(0, {"title": title, "at": int(started), "ms": ms, "ok": state == "done", "origin": origin, "note": note,
                                    "mode": self.settings.get("mode", "background")})
            self.do_list({"what": "history"})

    def step(self, n: int, text: str, state: str, ms: int = 0) -> None:
        self.say("step", task=str(self.number), id=str(n), text=text, state=state, ms=ms)

    def play(self, text: str, dry: bool, origin: str = "text") -> None:
        self.number += 1
        started = time.time()
        words = text.lower()
        self.say("activity", state="thinking", text="")
        self.task("active", text, origin, started)

        def finish(ok: bool = True, note: str = "") -> None:
            self.task("done" if ok else "stopped", text, origin, started, note)
            if not self.stop.is_set():
                self.say("activity", state="done" if ok else "idle", text="")

        if words.startswith("search"):
            for i, s in enumerate(["Looked at the window", "Clicked the search field", "Typed the words", "Pressed Search"], 1):
                self.step(i, s, "active")
                self.say("activity", state="working", text="")
                if self.stop.wait(0.5):  # long enough to be seen on a slow PC
                    self.step(i, s, "failed", 10)
                    finish(False, "You stopped it.")
                    return
                self.step(i, s, "done", 150)
            finish()
        elif words.startswith(("send", "delete")):
            self.step(1, "Press the button", "waiting")
            self.say("activity", state="waiting", text="")
            seconds = float(self.settings.get("countdown", 15))
            key = f"c{self.number}"
            self.say("confirm", id=key, text=f"{text[0].upper()}{text[1:]}?", detail="Asked by the fake engine", seconds=seconds)
            end = time.time() + seconds
            with self.asked:
                while key not in self.answers and not self.stop.is_set() and time.time() < end:
                    self.asked.wait(0.1)
            yes = self.answers.get(key, False) and not self.stop.is_set()
            self.say("confirm_end", id=key, approved=yes)
            self.step(1, "Press the button", "done" if yes else "failed", 400)
            finish(yes, "" if yes else "You said no.")
        elif words.startswith(("what", "how")):
            self.say("answer", text="You can **ask** for things:\n\n- open apps\n- search the web\n\nUse `scroll down` for a start. \u2713 \U0001f680", problem=False)
            self.say("say", text="You can ask for things.")
            finish()
        elif words.startswith("read "):
            self.say("answer", text="Milk, eggs and bread.", problem=False, aloud=True)
            finish()
        elif words == "fail":
            self.say("answer", text="The model took too long, so I stopped. Try again, or pick a faster model.", problem=True)
            self.say("activity", state="error", text="Took too long, so I stopped")
            self.task("stopped", text, origin, started, "Took too long.")
        elif words == "notice":
            finish(False)
            self.say("notice", kind="error", short="No model is running", full="No model is running. Pick one in Settings > Model.", action="model")
        elif words == "slow":
            self.step(1, "Looking at the window", "active")
            self.stop.wait()
            self.step(1, "Looking at the window", "failed", 100)
            finish(False, "You stopped it.")
        elif words == "timer":
            finish()
            self.say("timer", label="tea", seconds=300)
        elif words == "share":
            self.need = ["OpenRouter (Google model)"]
            finish(False)
            self.ask_consent()
        elif words == "garbage":
            self.raw(b"this is not json\n\n[1,2,3]\n{\"no\": \"event\"}\n\xff\xfe\x00broken\n{\"ev\":\"from_the_future\",\"x\":[{}]}\n{\"ev\":\"task\"}\n{\"ev\":12}\n")
            self.raw(b"x" * 300_000 + b"\n")
            self.say("answer", text="Still here.", problem=False)
            finish()
        elif words == "flood":
            for i in range(4000):
                self.say("level", v=(i % 100) / 100)
            for i in range(300):
                self.step(i, f"Step {i}", "done", i)
            self.say("answer", text="After the flood.", problem=False)
            finish()
        else:
            self.step(1, ("Would do: " if dry else "Did: ") + text, "done", 60)
            finish()


def main() -> int:
    p = argparse.ArgumentParser()
    p.add_argument("--log", default="")
    p.add_argument("--no-model", action="store_true")
    p.add_argument("--no-speech", action="store_true")
    p.add_argument("--hosted", action="store_true", help="the planner sends data to OpenAI")
    return Engine(p.parse_args()).run()


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    os._exit(code)
