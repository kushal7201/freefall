"""Days and dates, worked out here: a small model counts them wrong.

    "what day is tomorrow"            -> "Tomorrow is Sunday, 20 December 2026"
    "how many days until Christmas"   -> "6 days until Christmas: Friday, 25 December 2026"
    "what date is it in 45 days"      -> "In 45 days it is Tuesday, 2 February 2027"
    "what day was 4 July 1999"        -> "4 July 1999 was a Sunday"

Pure. A feast that moves every year is None here: that is looked up.
"""

from __future__ import annotations

import datetime as dt
import re

from .spoken import NUMBER, number, wording

_MONTHS = "january february march april may june july august september october november december".split()
_WEEK = "monday tuesday wednesday thursday friday saturday sunday".split()
_MONTH = r"(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)"
_DAY = r"(?P<{0}>\d{{1,2}})(?:st|nd|rd|th)?"
_WRITTEN = re.compile(
    rf"^(?:the\s+)?(?:{_DAY.format('d1')}\s+(?:of\s+)?(?P<m1>{_MONTH})|(?P<m2>{_MONTH})\s+(?:the\s+)?{_DAY.format('d2')})\.?(?:\s*,?\s*(?P<y>\d{{4}}))?$",
    re.I,
)
_ISO = re.compile(r"^(\d{4})-(\d{1,2})-(\d{1,2})$")
# The same day every year.
_FEASTS = {
    "christmas": (12, 25, "Christmas"),
    "christmas day": (12, 25, "Christmas"),
    "xmas": (12, 25, "Christmas"),
    "christmas eve": (12, 24, "Christmas Eve"),
    "new year": (1, 1, "New Year"),
    "new years": (1, 1, "New Year"),
    "new year's": (1, 1, "New Year"),
    "new year's day": (1, 1, "New Year"),
    "new years day": (1, 1, "New Year"),
    "new year's eve": (12, 31, "New Year's Eve"),
    "new years eve": (12, 31, "New Year's Eve"),
    "valentine's day": (2, 14, "Valentine's Day"),
    "valentines day": (2, 14, "Valentine's Day"),
    "valentine's": (2, 14, "Valentine's Day"),
    "halloween": (10, 31, "Halloween"),
    "republic day": (1, 26, "Republic Day"),
    "gandhi jayanti": (10, 2, "Gandhi Jayanti"),
    "women's day": (3, 8, "Women's Day"),
    "earth day": (4, 22, "Earth Day"),
    "april fools day": (4, 1, "April Fools' Day"),
    "april fools": (4, 1, "April Fools' Day"),
}
_NEAR = {
    "today": 0,
    "tomorrow": 1,
    "yesterday": -1,
    "the day after tomorrow": 2,
    "day after tomorrow": 2,
    "the day before yesterday": -2,
    "day before yesterday": -2,
}


def _said(day: dt.date) -> str:
    return f"{_WEEK[day.weekday()].capitalize()}, {day.day} {_MONTHS[day.month - 1].capitalize()} {day.year}"


def _short(day: dt.date) -> str:
    return f"{day.day} {_MONTHS[day.month - 1].capitalize()} {day.year}"


def _more(name: str, day: dt.date) -> str:
    """What the name of a day leaves out."""
    if re.search(r"\d{4}$", name):
        return f", a {_WEEK[day.weekday()].capitalize()}"
    return f": {_short(day) if name.lower() in _WEEK else _said(day)}"


def _plural(n: int, unit: str) -> str:
    return f"{n:,} {unit}" + ("" if n == 1 else "s")


def _made(y: int, m: int, d: int) -> dt.date | None:
    try:
        return dt.date(y, m, d)
    except ValueError:
        return None


def _date(text: str, today: dt.date, past: bool = False) -> tuple[dt.date, str] | None:
    """(the day `text` names, what to call it). One without a year is the next
    one, with `past` the last one."""
    s = " ".join(text.strip(" .,?!").split())
    low = s.lower()
    if low in _NEAR:
        return today + dt.timedelta(days=_NEAR[low]), low.removeprefix("the ")
    if m := _ISO.match(s):
        day = _made(int(m[1]), int(m[2]), int(m[3]))
        return (day, _said(day)) if day else None
    if m := re.fullmatch(rf"(?:(next|this|coming|last)\s+)?({'|'.join(_WEEK)})", low):
        ahead = (_WEEK.index(m[2]) - today.weekday()) % 7 or 7
        if m[1] == "last" or past:
            ahead -= 7
            ahead = ahead or -7
        return today + dt.timedelta(days=ahead), m[2].capitalize()
    if found := _FEASTS.get(low.removeprefix("the ")):
        month, d, name = found
    elif m := _WRITTEN.match(s):
        short = (m["m1"] or m["m2"])[:3].lower()
        month, d, name = next(i for i, n in enumerate(_MONTHS, 1) if n.startswith(short)), int(m["d1"] or m["d2"]), ""
        if m["y"]:
            day = _made(int(m["y"]), month, d)
            return (day, f"{d} {_MONTHS[month - 1].capitalize()} {m['y']}") if day else None
    else:
        return None
    for year in range(today.year, today.year + 9) if not past else range(today.year, today.year - 9, -1):
        day = _made(year, month, d)  # 29 February: not every year
        if day and (day <= today if past else day >= today):
            return day, name or f"{d} {_MONTHS[month - 1].capitalize()}"
    return None


_ASKS_DAY = re.compile(
    r"^(?:(?:what|which)\s+(?:day|date)(?:\s+of\s+the\s+week)?\s+(?:is\s+it\s+on|is\s+it|will\s+it\s+be|was\s+it|does|did|is|was|will|falls?\s+on)"
    r"|what(?:'?s|\s+is|\s+was)\s+the\s+(?:day|date)(?:\s+of)?|on\s+(?:what|which)\s+day\s+(?:is|was|does|will|did))\s+(?:on\s+)?(?P<when>.+?)(?:\s+(?:fall|falls|fell|be)(?:\s+on)?)?$"
    r"|^(?:what(?:'?s|\s+is)\s+)?(?P<when2>today|tomorrow|yesterday)'?s\s+(?:day|date)$"
    r"|^when\s+(?:is|was)\s+(?P<when3>.+)$",
    re.I,
)
_UNTIL = re.compile(
    r"^(?:(?:how\s+(?:many\s+(?P<unit>days|weeks|months)|long)(?:\s+(?:is\s+it|are\s+there|are\s+left|left|more|is\s+there|do\s+we\s+have))*)|(?P<unit2>days|weeks)|countdown)"
    r"\s+(?:until|till|til|to|before)\s+(?P<when>.+)$",
    re.I,
)
_SINCE = re.compile(
    r"^how\s+(?:many\s+(?P<unit>days|weeks)|long)(?:\s+(?:is\s+it|has\s+it\s+been|have\s+passed|ago\s+(?:was|is)))*\s*(?:since\s+)?(?P<when>.+)$",
    re.I,
)
_BETWEEN = re.compile(
    r"^how\s+many\s+days(?:\s+are(?:\s+there)?)?\s+(?:between|from)\s+(?P<a>.+?)\s+(?:and|to|until|till)\s+(?P<b>.+)$",
    re.I,
)
_SHIFT = re.compile(
    r"^(?:(?:(?:what|which)\s+(?:day|date)(?:\s+(?:is\s+it|will\s+it\s+be|was\s+it|is|was|will\s+be))?|what(?:'?s|\s+is)\s+the\s+date|what(?:'?s|\s+is)|when\s+(?:is|was))\s+)?"
    rf"(?:(?P<in>in|after)\s+)?(?P<n>a|an|{NUMBER})\s+(?P<unit>day|week|month|year)s?(?:\s+(?P<way>from\s+(?:now|today)|ago|before\s+today|after\s+today|later))?$",
    re.I,
)
_PLAIN = re.compile(
    r"^(?:what|which)\s+(?P<what>week|year|month)(?:\s+number)?\s+(?:is\s+(?:it|this)|are\s+we\s+in)(?:\s+now)?$|^what(?:'?s|\s+is)\s+the\s+(?P<what2>week\s+number|year|month)$",
    re.I,
)
_LEAP = re.compile(r"^is\s+(?P<y>\d{4}|this\s+year|next\s+year)\s+a\s+leap\s+year$|^is\s+it\s+a\s+leap\s+year$", re.I)


def _months(day: dt.date, n: int) -> dt.date | None:
    at = day.year * 12 + day.month - 1 + n
    for d in (day.day, 30, 29, 28):
        if d <= day.day and 1 <= at // 12 <= 9999 and (made := _made(at // 12, at % 12 + 1, d)):
            return made
    return None


def _count(n: int, unit: str) -> str:
    if unit == "weeks" and n >= 7:
        weeks, rest = divmod(n, 7)
        return _plural(weeks, "week") + (f" and {_plural(rest, 'day')}" if rest else "")
    return _plural(n, "day")


def answer(text: str, today: dt.date) -> str | None:
    """The answer, or None. `today`: the user's."""
    if not isinstance(text, str) or len(text) > 120 or "\n" in text.strip():
        return None
    s = wording(text).strip(" .!?")
    if m := _PLAIN.match(s):
        what = (m["what"] or m["what2"]).split()[0].lower()
        if what == "week":
            return f"This is week {today.isocalendar()[1]}"
        return str(today.year) if what == "year" else f"{_MONTHS[today.month - 1].capitalize()} {today.year}"
    if m := _LEAP.match(s):
        y = today.year + ((m["y"] or "").lower() == "next year") if not (m["y"] or "").isdigit() else int(m["y"])
        leap = y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)
        return f"{'Yes' if leap else 'No'}, {y} is {'' if leap else 'not '}a leap year"
    if (m := _SHIFT.match(s)) and (m["in"] or m["way"]):
        n = 1 if m["n"].lower() in ("a", "an") else number(m["n"])
        if n is None or n != int(n) or not 0 < n <= 100_000:
            return None
        n, unit = int(n), m["unit"].lower()
        back = bool(m["way"] and re.match(r"ago|before", m["way"], re.I))
        step = -n if back else n
        try:
            day = (
                _months(today, step * (12 if unit == "year" else 1))
                if unit in ("month", "year")
                else today + dt.timedelta(days=step * (7 if unit == "week" else 1))
            )
        except OverflowError:
            return None
        if day is None:
            return None
        return f"{_plural(n, unit)} ago it was {_said(day)}" if back else f"In {_plural(n, unit)} it is {_said(day)}"
    if m := _BETWEEN.match(s):
        a, b = _date(m["a"], today), _date(m["b"], today)
        if a and b:
            first, last = a[0], b[0]
            if last < first and not re.search(r"\d{4}", m["b"]):
                last = _months(last, 12) or last
            return f"{_plural(abs((last - first).days), 'day')} between {_said(first)} and {_said(last)}"
        return None
    if (m := _UNTIL.match(s)) and (found := _date(m["when"], today)):
        day, name = found
        left = (day - today).days
        unit = (m["unit"] or m["unit2"] or "days").lower()
        if left < 0:
            return f"{name} was {_plural(-left, 'day')} ago{_more(name, day)}"
        if left == 0:
            return f"{name} is today"
        return f"{_count(left, unit)} until {name}{_more(name, day)}"
    if m := _ASKS_DAY.match(s):
        when = m["when"] or m["when2"] or m["when3"]
        was = bool(re.match(r"\S+\s+(?:\S+\s+){0,5}?(?:was|did)\b", s, re.I))
        found = _date(when, today, past=was)
        if found is None:
            return None
        day, name = found
        if name in ("today", "tomorrow", "yesterday") or name.startswith("day "):
            verb = "was" if day < today else "is"
            return f"{name.capitalize() if not name.startswith('day ') else 'The ' + name} {verb} {_said(day)}"
        verb = "was" if day < today else "is"
        if name.lower() in _WEEK:
            return f"The {'last' if day < today else 'next'} {name} {verb} {_short(day)}"
        if name[0].isdigit():
            return f"{_short(day)} {verb} a {_WEEK[day.weekday()].capitalize()}"
        return f"{name} {verb} on {_said(day)}"
    if re.match(r"^how\s+(?:many|long)\b.*\b(?:since|ago)\b", s, re.I) and (m := _SINCE.match(s)):
        if (found := _date(m["when"], today, past=True)) and (gone := (today - found[0]).days) >= 0:
            return f"{_count(gone, (m['unit'] or 'days').lower())} since {found[1]}{_more(found[1], found[0])}"
    return None
