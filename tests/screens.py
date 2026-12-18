"""Controls of apps as the Windows client reports them, for tests that find
one by its name. `screen` makes a table from short rows."""

from __future__ import annotations

from types import SimpleNamespace

from freefall.elements import parse_table


def rows(*given) -> list[dict]:
    """Elements for `ax.elements`: "role: name", or (that, {more fields})."""
    out = []
    for n, row in enumerate(given, 1):
        text, more = (row, {}) if isinstance(row, str) else row
        role, _, name = text.partition(": ")
        out.append(dict(n=n, role=role, title=name, x=4, y=2 + 3 * (n % 30), w=60, h=2) | more)
    return out


def screen(*given, app=None):
    """A table, as elements.py hands it to the rest."""
    elements = {e["n"]: e for e in rows(*given)}
    return SimpleNamespace(elements=elements, get=elements.get, app=app, frame_seq=1)


NOTEPAD = (
    "document: Text Editor",
    "menuitem: File",
    "menuitem: Edit",
    "button: Minimize",
    "button: Maximize",
    "button: Close",
)
SAVE_AS = (
    ("combobox: File name:", {"layer": "dialog"}),
    ("combobox: Save as type:", {"layer": "dialog"}),
    ("button: New folder", {"layer": "dialog"}),
    ("button: Save", {"layer": "dialog"}),
    ("button: Cancel", {"layer": "dialog"}),
)
COLORS = (
    "button: Home",
    "field: Find a setting",
    "link: Background",
    "link: Colors",
    ("combobox: Choose your color", {"value": "Light"}),
    ("checkbox: Transparency effects", {"value": "on"}),
)
COLORS_OPEN = (
    *COLORS,
    ("cell: Light", {"layer": "menu"}),
    ("cell: Dark", {"layer": "menu"}),
    ("cell: Custom", {"layer": "menu"}),
)
DISPLAY = (
    "link: Display",
    "link: Sound",
    "link: Battery",
    ("checkbox: Night light", {"value": "off"}),
    "link: Night light settings",
)
BLUETOOTH = (
    "link: Bluetooth & other devices",
    ("checkbox: Bluetooth", {"value": "off"}),
    "button: Add Bluetooth or other device",
    "row: JBL Flip 5",
)
YOUTUBE = (
    "button: Guide",
    "link: YouTube Home",
    "field: Search",
    "link: lofi hip hop radio - beats to relax/study to",
    "button: Subscribe",
    "button: Pause (k)",
    "button: Mute (m)",
    "button: Subtitles/closed captions (c)",
    "button: Full screen (f)",
    "button: like this video along with 1,234 other people",
)
WHATSAPP = (
    "field: Search or start a new chat",
    "button: New chat",
    "row: Mom",
    "row: Anna",
    "row: Family group",
    "field: Type a message",
)
EXPLORER = (
    "field: Search Projects",
    "row: Projects",
    "row: budget.xlsx",
    "row: trip plan.docx",
    "row: resume-final.docx",
    "button: New folder",
)
COOKIES = ("button: Accept all", "button: Reject all", "link: More options", "link: Privacy policy")


def table(*given, app="Word", seq=5):
    """The same through the parser that reads the client's message."""
    data = dict(table="t1", frame_seq=seq, frame=[128, 96], elements=rows(*given), app=app)
    return parse_table(data)
