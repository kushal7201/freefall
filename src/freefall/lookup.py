"""What changes from day to day: news, scores, prices, trains. A model on this
computer does not know it and would make it up, so it is looked up.

    "latest cricket score"     -> a web search for it
    "price of gold today"      -> the same
    "what is 20 usd in inr"    -> the same

Pure: `query` says what to search for, or None.
"""

from __future__ import annotations

import re

from .spoken import wording

_SPORT = (
    r"(?:cricket|football|soccer|tennis|basketball|hockey|baseball|rugby|kabaddi|f1|formula (?:1|one)|ipl|nba|nfl|fifa|ufc|world cup"
    r"|premier league|champions league|la liga|olympics?|match|game|race|league)"
)
_MONEY = (
    r"(?:usd|us dollars?|dollars?|inr|indian rupees?|rupees?|eur|euros?|gbp|british pounds?|pounds sterling|jpy|yen|cny|yuan|aed|dirhams?"
    r"|cad|aud|sgd|chf|francs?|riyals?|sar|pkr|bdt|taka|krw|won|btc|bitcoins?|eth|\$|€|£|₹)"
)
_COIN = r"(?:bitcoin|btc|ethereum|eth|dogecoin|doge|solana|crypto(?:currency)?)"
_LOOKS: tuple[str, ...] = (
    # news
    r"\b(?:news|headlines?)\b",
    r"^what(?:'?s| is) (?:happening|going on|trending)\b(?!.*\b(?:here|screen|this)\b)",
    r"^what happened (?:today|yesterday|in \w+|with \w+|at \w+)",
    # sports
    rf"\b{_SPORT}\b.*\b(?:scores?|results?|schedule|fixtures?|standings|points table|winner|highlights)\b|\blive scores?\b|^scores? (?:of|for|in)\b",
    r"^who (?:won|is winning|scored|is playing|plays|is leading)\b",
    rf"^(?:when|what time) (?:is|does|do|are) .*\b{_SPORT}\b",
    # money
    r"\b(?:price|prices|cost|rate|value) (?:of|for) (?!this\b|that\b|it\b)\w+",
    r"\b\w+ (?:price|prices|share price|stock price|exchange rate)(?: (?:today|now|in \w+))?$",
    rf"\b(?:dollar|rupee|euro|pound|yen|gold|silver|petrol|diesel|oil|gas|interest|exchange) (?:rate|price)s?\b|^{_COIN}$",
    r"\b(?:sensex|nifty|nasdaq|dow jones|s&p 500|stock market|share market)\b",
    r"^how much (?:is|are|does|do|would|will) (?!this\b|that\b|it\b|\d).*\b(?:cost|worth|sell for)\b",
    rf"^(?:convert |what(?:'?s| is| are) |how much (?:is|are) |how many \w+ (?:is|are|in) )?[$€£₹]?\s?[\d.,]+\s?(?:k|thousand|lakh|crore|million|billion)?\s?{_MONEY}? (?:in|to|into) (?:an? )?{_MONEY}$",
    # weather, beyond what phrases.py opens
    r"^how (?:hot|cold|warm|humid|windy) (?:is it|will it be|is)\b",
    r"^is it (?:raining|snowing|hot|cold|sunny|windy)\b",
    r"\b(?:temperature|humidity|air quality|aqi|sunrise|sunset|moonrise|uv index)\b(?: (?:today|tomorrow|tonight|now|outside|time|in|of|at|for)\b|$)(?!.*\b(?:boil|freez|melt|cpu|gpu|oven|body|sun|star|planet)\w*)",
    # around here, and on the way
    r"\b(?:near me|nearby|near here|around here|closest|nearest)\b",
    r"\b(?:next|last|first) (?:train|bus|flight|metro|ferry|tram)\b|\b(?:train|bus|flight|metro|movie|show|prayer) (?:times?|timings?|timetable|schedule|status|tickets?)\b|\b(?:trains|buses|flights) (?:to|from|between)\b|\bshow ?times?\b",
    r"\b(?:opening|business|visiting) hours\b|^(?:is|are) .+ open (?:now|today|on \w+day)$|^(?:when|what time) (?:does|do) .+ (?:open|close)$",
    r"^(?:what time is it|what(?:'?s| is) the time|time|current time) (?:in|at) (?!this\b|my\b)\w+",
    # who or what it is now
    r"\b(?:current|latest|newest|recent) (?!window|tab|page|app|file|folder|line|paragraph|document|song|track|slide|message|e-?mail|download|photo|screenshot)\w+",
    r"\b(?:release date|coming out|box office|top charts|results? of the (?:election|exam|lottery))\b|\belection results?\b|\blottery\b",
    r"^when (?:is|will|does) (?:the )?(?:next|diwali|deepavali|holi|eid|ramadan|ramzan|easter|thanksgiving|chinese new year|lunar new year|black friday|navratri|dussehra|durga puja"
    r"|ganesh chaturthi|raksha bandhan|janmashtami|onam|pongal|lohri|mother'?s day|father'?s day|super bowl|olympics|election)\b",
)
_LOOK = re.compile("|".join(f"(?:{p})" for p in _LOOKS), re.I)
# About what is on the screen, on this computer or only known to the user.
_HERE = re.compile(
    r"\b(?:this|that|these|those|here|my|our|selected|highlighted|on (?:the )?screen|in the (?:text|page|document|file|email|table))\b",
    re.I,
)
_NOT = re.compile(
    r"^(?:write|type|open|close|click|press|set|make|create|add|delete|send|tell|reply|play|save|explain|define|translate|summari[sz]e|why|how (?:do|does|did|to)"
    r"|fake|draft|compose)\b",
    re.I,
)
_LEAD = re.compile(
    r"^(?:(?:tell|show|give|get|find)(?: me)?(?: about)?|what(?:'?s| is| are)|do you know|check|look up|i want to know)\s+(?:the\s+)?(?=\S)",
    re.I,
)


IN_GUIDE = (
    "That changes from day to day, and the model on this computer does not know it. Switch to Background and ask "
    "again: then I look it up on the web."
)


def query(text: str) -> str | None:
    """What to look up for `text`, or None when it is no question about now."""
    if not isinstance(text, str) or len(text) > 160 or "\n" in text.strip():
        return None
    s = wording(text).strip(" .!?")
    plain = re.sub(r"^(?:tell|show|give|get|find)\s+(?:me\s+)?(?:about\s+)?", "", s, flags=re.I)
    if not plain or _NOT.match(plain) or _HERE.search(plain) or not _LOOK.search(plain):
        return None
    return s if re.match(r"what(?:'?s| is) (?:happening|going on|trending)\b", s, re.I) else _LEAD.sub("", s) or s
