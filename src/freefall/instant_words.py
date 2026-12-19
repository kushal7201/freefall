"""What an instant command does, in a few words for the user: before it ran
("open Notepad", for a dry run) and after ("Opened Notepad"). Pure."""

from __future__ import annotations

from .instant import Intent

_SYSTEM = {
    "mute on": ("mute the sound", "Sound off"),
    "mute off": ("turn the sound on", "Sound on"),
    "mute toggle": ("mute or unmute the sound", "Muted or unmuted"),
    "media play": ("play or pause", "Played or paused"),
    "media next": ("play the next one", "Next one"),
    "media previous": ("play the previous one", "Previous one"),
    "media stop": ("stop the music", "Stopped the music"),
    "window minimize": ("minimize the window", "Minimized the window"),
    "window maximize": ("maximize the window", "Maximized the window"),
    "window restore": ("restore the window", "Restored the window"),
    "window close": ("close the window", "Closed the window"),
    "window left": ("move the window to the left half", "Moved the window to the left"),
    "window right": ("move the window to the right half", "Moved the window to the right"),
    "window screenshot": ("take a screenshot of the window", "Took a screenshot of the window"),
    "window next": ("switch to the next window", "Switched windows"),
    "desktop": ("show the desktop", "Showed the desktop"),
    "screenshot": ("take a screenshot", "Took a screenshot"),
    "lock": ("lock the computer", "Locked the computer"),
    "sleep": ("put the computer to sleep", "Going to sleep"),
    "restart": ("restart the computer", "Restarting"),
    "shutdown": ("shut down the computer", "Shutting down"),
    "signout": ("sign out", "Signing out"),
    "battery": ("check the battery", "Checked the battery"),
    "theme dark": ("turn on dark mode", "Dark mode is on"),
    "theme light": ("turn on light mode", "Light mode is on"),
    "timer cancel": ("cancel the timer", "Timer cancelled"),
}
_KEYS = {
    "control": "Ctrl",
    "ctrl": "Ctrl",
    "option": "Alt",
    "cmd": "Win",
    "return": "Enter",
    "escape": "Esc",
    "delete": "Backspace",
    "forwarddelete": "Delete",
    "pageup": "Page Up",
    "pagedown": "Page Down",
    "capslock": "Caps Lock",
}
_MAC_KEYS = {"control": "Control", "option": "Option", "cmd": "Cmd", "return": "Return", "delete": "Delete"}


def _time(seconds: int) -> str:
    """600 -> "10 minutes", 5400 -> "1 hour 30 minutes"."""
    parts = []
    for size, unit in ((3600, "hour"), (60, "minute"), (1, "second")):
        n, seconds = divmod(seconds, size)
        if n:
            parts.append(f"{n} {unit}" + ("s" if n > 1 else ""))
    return " ".join(parts)


def _system(line: str) -> tuple[str, str]:
    if found := _SYSTEM.get(line):
        return found
    what, how, *rest = line.split(" ", 2)
    if what == "timer":
        return f"set a timer for {_time(int(how))}", f"Timer set for {_time(int(how))}"
    n = rest[0] if rest else ""
    if how == "set":
        return f"set the {what} to {n} %", f"{what.capitalize()} {n} %"
    return f"turn the {what} {how} by {n} %", f"Turned the {what} {how}"


def keys(chord: tuple[str, ...], platform: str | None = None) -> str:
    """("control", "shift", "t") -> "Ctrl+Shift+T"."""
    names = _KEYS | _MAC_KEYS if platform == "macos" else _KEYS
    return "+".join(names.get(k, k.upper() if len(k) == 1 else k.capitalize()) for k in chord)


def short(text: str, limit: int = 60) -> str:
    text = " ".join(text.split())
    return text if len(text) <= limit else text[: limit - 1].rstrip() + "…"


def words(step: Intent, platform: str | None = None, opened: str | None = None) -> tuple[str, str]:
    """(what `step` does, what it did). `opened`: the app the client says is
    in front after an `open`."""
    if step.kind == "open":
        does = step.said or f"open {short(step.text)}"
        if opened and not step.said:
            return does, f"Opened {short(opened)}"
        return does, does.replace("search ", "Searched ", 1) if does.startswith("search ") else f"Opened {does[5:]}"
    if step.kind == "system":
        return _system(step.text)
    if step.kind == "press":
        what = keys(step.keys, platform) + (f" {step.count} times" if step.count > 1 else "")
        return f"press {what}", f"Pressed {what}"
    if step.kind == "type":
        return f"type “{short(step.text)}”", f"Typed “{short(step.text)}”"
    if step.kind in ("scroll", "repeat"):
        way = "down" if (step.dy or step.pages) > 0 else "up"
        return f"scroll {way}", f"Scrolled {way}"
    if step.kind == "click":
        how = {"right": "right-click"}.get(step.button, "double-click" if step.count == 2 else "click")
        return how, how.capitalize() + "ed"
    return step.kind, step.kind.capitalize()
