"""A stand-in for Freefall.exe in tests: a whole-screen client that works in
one app after the other (capabilities `open`, `system`, `ax.follow`,
`text.read`, `draw`). It answers lines as the Windows engine does, with a
frame, an element table and its state after each. Nothing is opened or posted.
"""

from __future__ import annotations

import asyncio
import json
from contextlib import asynccontextmanager
from dataclasses import dataclass, field

from brain_host import as_brain_host
from freefall.config import Config
from freefall.decide.fake import FakeDecider
from freefall.server import Hub
from test_server import frame, send
from ws_test_server import APP_OWNER_TOKEN, owner_fields, socket_dir, ws_connection

CAPABILITIES = ["ax.query", "ax.elements", "ax.follow", "open", "system", "text.read", "draw", "draw.visible"]
APPS = {"notepad": "Notepad", "calculator": "Calculator", "chrome": "Google Chrome", "word": "Word"}


@dataclass
class Asked:
    """What one request did."""

    state: str = ""
    note: str = ""
    lines: list = field(default_factory=list)  # the lines that reached the client
    confirms: list = field(default_factory=list)  # the questions the user saw
    says: list = field(default_factory=list)
    errors: list = field(default_factory=list)  # (code, message)


class Pc:
    def __init__(self, ws, session):
        self.ws, self.s = ws, session
        self.apps = dict(APPS)
        self.app = "Word"  # the app worked in
        self.yes = True  # the user's answer to every question
        self.focus = {"role": "field", "title": "Text editor"}
        self.screens = {}  # app -> its controls (screens.rows), else one place to write
        self.said = {}  # line -> observed.text
        self.errors = {}  # line -> error
        self.held = None  # why the client holds frames back
        self.again = 0.0  # seconds after a line for a second look at the screen
        self.text = {"selection": None, "document": None}
        self.queries = []
        self.seq = 17
        self.ran = []  # every line that reached the client, in order
        self.events = []
        self.news = asyncio.Event()

    async def look(self, after=None):
        """A frame, the table of the app worked in and the client's state."""
        self.seq += 1
        await self.ws.send(frame(self.seq))
        await send(self.ws, "media.frame.meta", seq=self.seq, display=7)
        await self.table()
        await self.state(after)

    async def state(self, after=None, wait=0.0):
        await asyncio.sleep(wait)
        more = dict(ax_focus=dict(self.focus, **({"after_cmd": after} if after else {}))) if self.focus else {}
        if self.held:
            more["frames_held"] = self.held
        await send(self.ws, "client.state", held=[], frontmost_app=self.app, **more)

    async def look_again(self, after):
        await self.state(after, 0.05)
        if self.again:
            await asyncio.sleep(self.again)
            await self.look(after)

    async def table(self, **fields):
        elements = self.screens.get(self.app)
        if callable(elements):
            elements = elements(self)  # what it shows follows from what was done
        if elements is None:
            elements = [dict(n=1, role="field", title="Text editor", x=10, y=10, w=60, h=20)]
        data = dict(table=f"t{self.seq}", frame_seq=self.seq, frame=[128, 96], elements=elements)
        if not self.s.target_app:
            data["app"] = self.app
        await send(self.ws, "ax.elements", **(data | fields))

    def answer(self, c):
        line = c["line"]
        if line in self.errors:
            return dict(ok=False, error=self.errors[line])
        if self.s.mode == "dry-run":
            return dict(ok=True, observed=dict(via="dry-run", planned=[line]))
        if line.startswith("open "):
            name = json.loads(line[5:])
            if "://" in name:
                self.app = "Google Chrome"
                return dict(ok=True, observed=dict(via="open", open="url", opened_app=self.app))
            if name.lower() not in self.apps:
                return dict(ok=False, error=f'open_not_found: No app or folder named "{name}"')
            self.app = self.apps[name.lower()]
            return dict(ok=True, observed=dict(via="open", open="app", opened_app=self.app))
        observed = dict(via="system" if line.startswith("system") else "messages")
        if line in self.said:
            observed["text"] = self.said[line]
        return dict(ok=True, observed=observed)

    async def listen(self):
        async for raw in self.ws:
            e = json.loads(raw)
            kind, d = e["type"], e["data"]
            self.events.append((kind, d))
            self.news.set()
            if kind == "computer.commands":
                for c in d["cmds"]:
                    result = dict(cmd_id=c["cmd_id"], at=1, **self.answer(c))
                    self.ran.append(c["line"])
                    await send(self.ws, "computer.command.results", results=[result])
                    await self.look(after=c["cmd_id"])
                    # Again a moment later, as the app does: a report that
                    # comes with the answer may be older than the line.
                    self.later = asyncio.create_task(self.look_again(c["cmd_id"]))
                    self.later.add_done_callback(lambda t: t.cancelled() or t.exception())
            elif kind == "confirm.request":
                if self.yes is not None:  # None: the user does not answer
                    await send(self.ws, "confirm.reply", confirm_id=d["confirm_id"], approved=self.yes)
            elif kind == "text.query":
                self.queries.append(d)
                text = self.text[d["what"]]
                await send(
                    self.ws,
                    "text.result",
                    query_id=d["query_id"],
                    app=self.app,
                    text=text[: d["max"]] if text else None,
                    truncated=bool(text) and len(text) > d["max"],
                )

    async def until(self, found, timeout=8):
        """Wait until `found(events)` is true."""
        async with asyncio.timeout(timeout):
            while not found(self.events):
                self.news.clear()
                await self.news.wait()

    async def ask(self, text, **fields) -> Asked:
        """Send a request and wait until its task is over (or it was refused)."""
        self.events.clear()
        await send(self.ws, "input.text.append", text=text, **fields)
        refused = ("bad_event", "missing_key", "dry_run_only")
        await self.until(
            lambda ev: any(
                (k == "task.updated" and d["state"] in ("done", "stopped") and d["title"] == text)
                or (k == "error" and d["code"] in refused)
                for k, d in ev
            )
        )
        while self.s.job is not None and not self.s.job.done():
            await asyncio.sleep(0.01)
        await asyncio.sleep(0.02)  # what it sent last is here too
        return self.result()

    def result(self) -> Asked:
        out = Asked()
        for kind, d in self.events:
            if kind == "task.updated":
                out.state = d["state"]
                out.note = d["notes"][-1] if d["notes"] else ""
            elif kind == "computer.commands":
                out.lines += [c["line"] for c in d["cmds"]]
            elif kind == "confirm.request":
                out.confirms.append(d["summary"])
            elif kind == "say":
                out.says.append(d["text"])
            elif kind == "error":
                out.errors.append((d["code"], d["message"]))
        return out


@asynccontextmanager
async def pc(monkeypatch, mode="background", *, capabilities=CAPABILITIES, config=None, **create):
    """A session of the fake app. Focus reports count at once, so no test
    waits the 1.2 s a real one takes to settle."""
    as_brain_host(monkeypatch, "windows")
    monkeypatch.setattr("freefall.server.dispatch.FOCUS_REPORT_LAG_S", 0.0)
    cfg = dict(provider="fake", decider="local", stt="fake:search", app_response_timeout_s=0.05) | (config or {})
    hub = Hub(Config(**cfg), owner_token=APP_OWNER_TOKEN)
    with socket_dir() as tmp:
        async with ws_connection(hub.websocket, tmp + "/ws") as ws:
            await send(
                ws,
                "session.create",
                mode=mode,
                modes=["dry-run", "background", "drive", "guide"],
                drive_consent=True,
                platform="windows",
                capabilities=list(capabilities),
                **create,
                **owner_fields(),
            )
            while not hub.sessions:
                await asyncio.sleep(0.01)
            client = Pc(ws, next(iter(hub.sessions)))
            listening = asyncio.create_task(client.listen())
            try:
                await client.look()
                await client.s.ring.wait_first()
                while "ax_focus" not in client.s.state:
                    await asyncio.sleep(0.01)
                yield client
            finally:
                listening.cancel()


def planner(monkeypatch, *turns, seen=None):
    """A model that writes turns[i] on its i-th call and records what it was
    sent in `seen` as (system, user) texts."""

    class Planner:
        name = "openai:test"
        timing = None
        coordinate_space = "pixels"
        supports_images = True
        calls = 0

        async def stream(self, messages, images=(), max_tokens=600, **kw):
            turn = turns[min(Planner.calls, len(turns) - 1)]
            Planner.calls += 1
            if seen is not None:
                seen.append((messages[0].content, messages[-1].content, len(images), max_tokens))
            if isinstance(turn, Exception):
                raise turn
            for part in [turn] if isinstance(turn, str) else turn:
                yield part

    one = Planner()
    monkeypatch.setattr("freefall.server.session.get_provider", lambda *a, **k: one)
    monkeypatch.setenv("OPENAI_API_KEY", "test-key")  # never used: the stub answers
    return one


MODEL = dict(provider="openai:test")
NO_VERDICT = FakeDecider
