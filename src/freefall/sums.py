"""Sums and units, worked out here instead of by a model: a small one writes
wrong numbers with full confidence.

    "what is 15 percent of 240"     -> "15 % of 240 = 36"
    "seven times eight"             -> "7 × 8 = 56"
    "convert 5 miles to km"         -> "5 miles = 8.0467 km"
    "how many grams are in a pound" -> "1 pound = 453.592 grams"

Pure. Anything that is not plainly a sum is None.
"""

from __future__ import annotations

import ast
import math
import operator
import re

from .spoken import NUMBER, number, wording

_ASKS = re.compile(
    r"^(?:(?:what(?:'?s|\s+is|\s+are)?|how\s+much\s+is|how\s+much\s+are|calculate|compute|work\s+out|solve|tell\s+me|find|evaluate)\s+)+",
    re.I,
)
_WORDS = (
    (r"\bto\s+the\s+power\s+(?:of\s+)?", "**"),
    (r"\bsquared\b", "**2"),
    (r"\bcubed\b", "**3"),
    (r"\b(?:multiplied|times)\s+by\b|\b(?:times|multiplied)\b", "*"),
    (r"\bdivided\s+by\b|\bover\b", "/"),
    (r"\bplus\b|\band\b(?=\s*[\d(])", "+"),
    (r"\bminus\b|\bless\b", "-"),
    (r"\bmod(?:ulo)?\b", "%%"),
    (r"(?<=[\d)])\s*[x×✕·]\s*(?=[\d(])", "*"),
    (r"÷", "/"),
    (r"−|–", "-"),
    (r"\^", "**"),
)
_PERCENT_OF = re.compile(r"^(.+?)\s*(?:%|percent|per\s+cent)\s+(?:of|off)\s+(.+)$", re.I)
_PERCENT_OFF = re.compile(r"^(.+?)\s*(?:%|percent|per\s+cent)\s+off(?:\s+of)?\s+(.+)$", re.I)
_WITH_PERCENT = re.compile(r"^(.+?)\s*([+-]|\bplus\b|\bminus\b)\s*([\d.,]+)\s*(?:%|percent|per\s+cent)$", re.I)
_PART = re.compile(r"^what\s+(?:percent(?:age)?|per\s+cent)\s+(?:of\s+(.+?)\s+is\s+(.+)|is\s+(.+?)\s+of\s+(.+))$", re.I)
_ROOT = re.compile(r"^(?:the\s+)?(square|cube)\s+root\s+of\s+(.+)$", re.I)
_HALF = {
    "half": 0.5,
    "a half": 0.5,
    "a third": 1 / 3,
    "a quarter": 0.25,
    "a fifth": 0.2,
    "a tenth": 0.1,
    "twice": 2,
    "double": 2,
    "triple": 3,
}
_SHARE = re.compile(rf"^({'|'.join(sorted(_HALF, key=len, reverse=True))})(?:\s+of)?\s+(.+)$", re.I)

_OPS = {
    ast.Add: operator.add,
    ast.Sub: operator.sub,
    ast.Mult: operator.mul,
    ast.Div: operator.truediv,
    ast.Pow: operator.pow,
    ast.Mod: operator.mod,
}
_LONGEST = 160


class _No(ValueError):
    pass


def _value(node: ast.AST) -> float:
    if isinstance(node, ast.Constant) and type(node.value) in (int, float):
        return node.value
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, (ast.USub, ast.UAdd)):
        v = _value(node.operand)
        return -v if isinstance(node.op, ast.USub) else v
    if isinstance(node, ast.BinOp) and type(node.op) in _OPS:
        a, b = _value(node.left), _value(node.right)
        if isinstance(node.op, ast.Pow) and (abs(b) > 100 or abs(a) > 1e6):
            raise _No
        return _OPS[type(node.op)](a, b)
    raise _No


def _digits(text: str) -> str:
    """Numbers in words become digits: "seven times eight" -> "7 times 8"."""

    def put(m: re.Match[str]) -> str:
        n = number(m[0])
        return m[0] if n is None else show(n, plain=True)

    return re.sub(rf"\b{NUMBER}\b", put, text, flags=re.I)


def _number(text: str) -> float:
    s = re.sub(r"(?<=\d),(?=\d{3}\b)", "", text.strip().strip("$€£₹ "))
    n = number(s)
    if n is not None:
        return n
    if re.fullmatch(r"-?\d+(?:\.\d+)?", s):
        return float(s)
    v = _expression(s)
    if v is None:
        raise _No
    return v


def _expression(text: str) -> float | None:
    s = _digits(text)
    s = re.sub(r"(?<=\d),(?=\d{3}\b)", "", s)
    for pattern, sign in _WORDS:
        s = re.sub(pattern, f" {sign} ", s, flags=re.I)
    s = s.replace("%%", "%").strip()
    if not re.fullmatch(r"[\d\s.+\-*/()%]+", s) or not re.search(r"\d\s*(?:\*\*|[+\-*/%])", s):
        return None
    try:
        return float(_value(ast.parse(s, mode="eval").body))
    except (_No, SyntaxError, ValueError, OverflowError, ZeroDivisionError, RecursionError, MemoryError):
        return None


def show(n: float, plain: bool = False) -> str:
    """A number as a person writes it: no tail of nines, thousands apart."""
    if not math.isfinite(n):
        return "too large"
    if n == int(n) and abs(n) < 1e15:
        return str(int(n)) if plain else f"{int(n):,}"
    s = f"{n:.6g}" if abs(n) < 1 else f"{n:.4f}".rstrip("0").rstrip(".")
    if plain or "e" in s:
        return s
    whole, _, rest = s.partition(".")
    return f"{int(whole):,}" + (f".{rest}" if rest else "")


_SIGNS = ((r"\s*\*\*\s*", "^"), (r"\s*\*\s*", " × "), (r"\s*/\s*", " ÷ "), (r"\s*-\s*", " − "), (r"\s*\+\s*", " + "))


def _written(text: str) -> str:
    s = _digits(text)
    for pattern, sign in _WORDS:
        s = re.sub(pattern, f" {sign} ", s, flags=re.I)
    for pattern, sign in _SIGNS:
        s = re.sub(pattern, sign, s)
    return " ".join(s.split())


# ------------------------------------------------------------------- units

_UNITS: dict[str, tuple[str, float, str]] = {}


def _unit(kind: str, size: float, shown: str, *names: str) -> None:
    for name in (shown, *names):
        _UNITS[name.lower()] = (kind, size, shown)


for _row in (
    ("length", 1, "m", "meter", "meters", "metre", "metres"),
    ("length", 1000, "km", "kilometer", "kilometers", "kilometre", "kilometres", "kms"),
    ("length", 0.01, "cm", "centimeter", "centimeters", "centimetre", "centimetres", "cms"),
    ("length", 0.001, "mm", "millimeter", "millimeters", "millimetre", "millimetres"),
    ("length", 1609.344, "miles", "mile", "mi"),
    ("length", 0.9144, "yards", "yard", "yd"),
    ("length", 0.3048, "feet", "foot", "ft"),
    ("length", 0.0254, "inches", "inch", "in"),
    ("length", 1852, "nautical miles", "nautical mile"),
    ("weight", 1, "kg", "kilogram", "kilograms", "kilo", "kilos", "kgs"),
    ("weight", 0.001, "grams", "gram", "g", "gm", "gms"),
    ("weight", 0.000001, "mg", "milligram", "milligrams"),
    ("weight", 0.45359237, "pounds", "pound", "lb", "lbs"),
    ("weight", 0.028349523125, "ounces", "ounce", "oz"),
    ("weight", 1000, "tonnes", "tonne", "ton", "tons"),
    ("weight", 6.35029318, "stone", "stones"),
    ("volume", 1, "liters", "liter", "litre", "litres", "l"),
    ("volume", 0.001, "ml", "milliliter", "milliliters", "millilitre", "millilitres"),
    ("volume", 3.785411784, "gallons", "gallon", "gal"),
    ("volume", 0.473176473, "pints", "pint"),
    ("volume", 0.2365882365, "cups", "cup"),
    ("volume", 0.01478676478, "tablespoons", "tablespoon", "tbsp"),
    ("volume", 0.00492892159, "teaspoons", "teaspoon", "tsp"),
    ("volume", 0.0295735296, "fluid ounces", "fluid ounce", "fl oz"),
    ("speed", 1, "km/h", "kmh", "kph", "kilometers per hour", "kilometres per hour"),
    ("speed", 1.609344, "mph", "miles per hour"),
    ("speed", 3.6, "m/s", "meters per second", "metres per second"),
    ("speed", 1.852, "knots", "knot"),
    ("area", 1, "square meters", "square meter", "square metres", "square metre", "sq m", "m2"),
    ("area", 0.09290304, "square feet", "square foot", "sq ft", "ft2"),
    ("area", 4046.8564224, "acres", "acre"),
    ("area", 10000, "hectares", "hectare"),
    ("area", 1_000_000, "square kilometers", "square kilometres", "km2", "sq km"),
    ("data", 1, "bytes", "byte"),
    ("data", 1e3, "KB", "kilobyte", "kilobytes"),
    ("data", 1e6, "MB", "megabyte", "megabytes"),
    ("data", 1e9, "GB", "gigabyte", "gigabytes"),
    ("data", 1e12, "TB", "terabyte", "terabytes"),
    ("time", 1, "seconds", "second", "secs", "sec"),
    ("time", 60, "minutes", "minute", "mins", "min"),
    ("time", 3600, "hours", "hour", "hrs", "hr"),
    ("time", 86400, "days", "day"),
    ("time", 604800, "weeks", "week"),
    ("heat", 1, "°C", "c", "celsius", "centigrade", "degrees c", "degrees celsius"),
    ("heat", 2, "°F", "f", "fahrenheit", "degrees f", "degrees fahrenheit"),
    ("heat", 3, "K", "kelvin"),
):
    _unit(*_row)

_NAMES = "|".join(re.escape(n) for n in sorted(_UNITS, key=len, reverse=True))
_N = rf"(?:-?[\d.,]+|{NUMBER}|an?|one)"
_CONVERT = re.compile(
    rf"^(?:convert\s+|what(?:'?s|\s+is)\s+|how\s+much\s+is\s+|change\s+)?(?P<n>{_N})\s*(?P<a>{_NAMES})\s+(?:to|in|into|in\s+to|as)\s+(?P<b>{_NAMES})$",
    re.I,
)
_HOW_MANY = re.compile(
    rf"^how\s+many\s+(?P<b>{_NAMES})\s+(?:are\s+there\s+in|are\s+in|in|is|make|are)\s+(?P<n>{_N})\s*(?P<a>{_NAMES})$",
    re.I,
)


def _heat(n: float, a: float, b: float) -> float:
    c = n if a == 1 else (n - 32) * 5 / 9 if a == 2 else n - 273.15
    return c if b == 1 else c * 9 / 5 + 32 if b == 2 else c + 273.15


def _convert(s: str) -> str | None:
    m = _CONVERT.match(s) or _HOW_MANY.match(s)
    if not m:
        return None
    (kind, size, shown), (kind2, size2, shown2) = _UNITS[m["a"].lower()], _UNITS[m["b"].lower()]
    if kind != kind2 or shown == shown2:
        return None
    n = 1.0 if m["n"].lower() in ("a", "an", "one") else _number(m["n"])
    out = _heat(n, size, size2) if kind == "heat" else n * size / size2
    if n == 1 and (
        one := {"miles": "mile", "feet": "foot", "inches": "inch"}.get(
            shown, shown[:-1] if shown.endswith("s") and len(shown) > 3 else shown
        )
    ):
        shown = one
    return f"{show(n)} {shown} = {show(round(out, 2) if kind == 'heat' else out)} {shown2}"


def answer(text: str) -> str | None:
    """The sum in `text` with its result, or None."""
    if not isinstance(text, str) or len(text) > _LONGEST:
        return None
    s = wording(text).strip().rstrip("?=. ").strip()
    try:
        if found := _convert(s):
            return found
        if m := _PART.match(s):
            whole, part = (m[1], m[2]) if m[1] else (m[4], m[3])
            a, b = _number(part), _number(whole)
            return f"{show(a)} is {show(a / b * 100)} % of {show(b)}" if b else None
        core = _ASKS.sub("", s)
        if m := _PERCENT_OFF.match(core):
            p, n = _number(m[1]), _number(m[2])
            return f"{show(n)} − {show(p)} % = {show(n * (1 - p / 100))}"
        if m := _PERCENT_OF.match(core):
            p, n = _number(m[1]), _number(m[2])
            return f"{show(p)} % of {show(n)} = {show(n * p / 100)}"
        if m := _WITH_PERCENT.match(core):
            n, p = _number(m[1]), _number(m[3])
            up = m[2] in ("+",) or m[2].lower() == "plus"
            return f"{show(n)} {'+' if up else '−'} {show(p)} % = {show(n * (1 + (p if up else -p) / 100))}"
        if m := _ROOT.match(core):
            n = _number(m[2])
            if n < 0:
                return None
            root = math.sqrt(n) if m[1].lower() == "square" else round(n ** (1 / 3), 10)
            return f"{'√' if m[1].lower() == 'square' else '∛'}{show(n)} = {show(root)}"
        if m := _SHARE.match(core):
            n = _number(m[2])
            return f"{m[1].lower()} of {show(n)} = {show(n * _HALF[m[1].lower()])}"
    except (_No, ZeroDivisionError, OverflowError):
        return None
    v = _expression(core)
    # "2026-12-19" and a phone number are no sums to anyone.
    if v is None or (s == core and re.fullmatch(r"[\d\s-]+", core) and not re.search(r"\s-\s", core)):
        return None
    return f"{_written(core)} = {show(v)}"
