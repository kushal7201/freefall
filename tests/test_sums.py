"""Sums and units worked out without a model (sums.py)."""

from __future__ import annotations

import pytest

from freefall import sums


@pytest.mark.parametrize(
    "asked, told",
    [
        ("what is 15 percent of 240", "15 % of 240 = 36"),
        ("What's 15% of 240?", "15 % of 240 = 36"),
        ("seven times eight", "7 × 8 = 56"),
        ("calculate 7 times 8", "7 × 8 = 56"),
        ("7*8+2", "7 × 8 + 2 = 58"),
        ("what's 12.5 x 4", "12.5 × 4 = 50"),
        ("(3+4)*5", "(3 + 4) × 5 = 35"),
        ("240 divided by 6", "240 ÷ 6 = 40"),
        ("5 minus 8", "5 − 8 = -3"),
        ("5 squared", "5^2 = 25"),
        ("what is 2 to the power of 10", "2^10 = 1,024"),
        ("square root of 144", "√144 = 12"),
        ("cube root of 27", "∛27 = 3"),
        ("half of 90", "half of 90 = 45"),
        ("100 plus 18%", "100 + 18 % = 118"),
        ("1,250 + 18 percent", "1,250 + 18 % = 1,475"),
        ("20% off 1500", "1,500 − 20 % = 1,200"),
        ("what percent of 80 is 20", "20 is 25 % of 80"),
        ("what percentage is 20 of 80", "20 is 25 % of 80"),
        ("two hundred and fifty times three", "250 × 3 = 750"),
        ("what is 1/3", "1 ÷ 3 = 0.333333"),
        ("convert 5 miles to km", "5 miles = 8.0467 km"),
        ("how many grams are in a pound", "1 pound = 453.5924 grams"),
        ("how many cm in an inch", "1 inch = 2.54 cm"),
        ("how many seconds in a day", "1 day = 86,400 seconds"),
        ("72 f in c", "72 °F = 22.22 °C"),
        ("what is 100 fahrenheit in celsius", "100 °F = 37.78 °C"),
        ("0 kelvin in celsius", "0 K = -273.15 °C"),
    ],
)
def test_it_tells_the_sum_with_its_result(asked, told):
    assert sums.answer(asked) == told


@pytest.mark.parametrize(
    "text",
    [
        "what is the capital of France",
        "open notepad",
        "i have 3 apples",
        "page 3",
        "2026-12-19",  # a date
        "98765 43210",  # a phone number
        "10/0",
        "9**999999",  # would take the computer down with it
        "9**9**9**9",
        "(" * 60 + "1" + ")" * 60,
        "square root of -4",
        "convert 5 miles to kg",
        "5 km to km",
        "__import__('os').system('dir')",
        "1 if 2 else 3",
        "what is " + "1+" * 200 + "1",
        "",
        None,
        12,
    ],
)
def test_anything_that_is_not_plainly_a_sum_is_left_to_others(text):
    assert sums.answer(text) is None


def test_numbers_read_as_a_person_writes_them():
    assert sums.show(1234567.0) == "1,234,567"
    assert sums.show(0.1 + 0.2) == "0.3"
    assert sums.show(1234.5) == "1,234.5"
    assert sums.show(float("inf")) == "too large"
    assert sums.show(1234.5, plain=True) == "1234.5"
