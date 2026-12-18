"""Web sites by the names people say, and web searches as addresses.

    "YouTube", "you tube"           -> https://www.youtube.com/
    search("youtube", "lofi beats") -> https://www.youtube.com/results?search_query=lofi+beats
    "example dot com"               -> https://example.com

Pure: nothing is looked up or opened here. The client opens the address with
an `open "..."` line, which the safety gate checks like any other.
"""

from __future__ import annotations

import re
import unicodedata
from dataclasses import dataclass
from urllib.parse import quote_plus

from .commands import MAX_OPEN_CHARS
from .open_links import instant_link


@dataclass(frozen=True)
class Site:
    name: str
    url: str
    # Its search page; {q} is what to look for. "": it has none that works
    # without signing in or clicking.
    search: str = ""


# names (the first is how it is shown) | address | search address
_TABLE = """
YouTube, yt | https://www.youtube.com/ | https://www.youtube.com/results?search_query={q}
YouTube Music | https://music.youtube.com/ | https://music.youtube.com/search?q={q}
Google, Google Search | https://www.google.com/ | https://www.google.com/search?q={q}
Google Images | https://images.google.com/ | https://www.google.com/search?tbm=isch&q={q}
Google Maps | https://www.google.com/maps | https://www.google.com/maps/search/?api=1&query={q}
Google News | https://news.google.com/ | https://news.google.com/search?q={q}
Google Translate | https://translate.google.com/ |
Google Drive | https://drive.google.com/ | https://drive.google.com/drive/search?q={q}
Google Docs | https://docs.google.com/document/ |
Google Sheets | https://docs.google.com/spreadsheets/ |
Google Slides | https://docs.google.com/presentation/ |
Google Calendar | https://calendar.google.com/ |
Google Photos | https://photos.google.com/ |
Google Meet | https://meet.google.com/ |
Google Keep | https://keep.google.com/ |
Google Classroom | https://classroom.google.com/ |
Gmail, Google Mail | https://mail.google.com/ |
Wikipedia, Wiki | https://www.wikipedia.org/ | https://en.wikipedia.org/w/index.php?search={q}
Amazon | https://www.amazon.com/ | https://www.amazon.com/s?k={q}
Flipkart | https://www.flipkart.com/ | https://www.flipkart.com/search?q={q}
eBay | https://www.ebay.com/ | https://www.ebay.com/sch/i.html?_nkw={q}
Facebook | https://www.facebook.com/ |
Messenger, Facebook Messenger | https://www.messenger.com/ |
Instagram, Insta | https://www.instagram.com/ |
Twitter, X | https://x.com/ | https://x.com/search?q={q}
Reddit | https://www.reddit.com/ | https://www.reddit.com/search/?q={q}
LinkedIn | https://www.linkedin.com/ |
Pinterest | https://www.pinterest.com/ | https://www.pinterest.com/search/pins/?q={q}
TikTok | https://www.tiktok.com/ | https://www.tiktok.com/search?q={q}
Twitch | https://www.twitch.tv/ | https://www.twitch.tv/search?term={q}
Quora | https://www.quora.com/ | https://www.quora.com/search?q={q}
WhatsApp, WhatsApp Web | https://web.whatsapp.com/ |
Telegram, Telegram Web | https://web.telegram.org/ |
Discord | https://discord.com/app |
Slack | https://app.slack.com/ |
Microsoft Teams, Teams | https://teams.microsoft.com/ |
Zoom | https://zoom.us/ |
Outlook, Hotmail | https://outlook.live.com/ |
Yahoo | https://www.yahoo.com/ | https://search.yahoo.com/search?p={q}
Yahoo Mail | https://mail.yahoo.com/ |
Netflix | https://www.netflix.com/ | https://www.netflix.com/search?q={q}
Prime Video, Amazon Prime, Amazon Prime Video | https://www.primevideo.com/ |
Disney Plus, Disney+ | https://www.disneyplus.com/ |
Hotstar, JioHotstar | https://www.hotstar.com/ |
Spotify | https://open.spotify.com/ |
SoundCloud | https://soundcloud.com/ | https://soundcloud.com/search?q={q}
GitHub | https://github.com/ | https://github.com/search?q={q}
Stack Overflow | https://stackoverflow.com/ | https://stackoverflow.com/search?q={q}
Hacker News | https://news.ycombinator.com/ | https://hn.algolia.com/?q={q}
ChatGPT, Chat GPT | https://chatgpt.com/ |
Claude | https://claude.ai/ |
Gemini, Google Gemini | https://gemini.google.com/ |
Perplexity | https://www.perplexity.ai/ | https://www.perplexity.ai/search?q={q}
Notion | https://www.notion.so/ |
Figma | https://www.figma.com/ |
Canva | https://www.canva.com/ |
Trello | https://trello.com/ |
Dropbox | https://www.dropbox.com/ |
Bing | https://www.bing.com/ | https://www.bing.com/search?q={q}
DuckDuckGo | https://duckduckgo.com/ | https://duckduckgo.com/?q={q}
IMDb | https://www.imdb.com/ | https://www.imdb.com/find/?q={q}
BBC, BBC News | https://www.bbc.com/ |
CNN | https://www.cnn.com/ |
"""


def _key(name: str) -> str:
    """A name as it is compared: speech writes "you tube" and "g mail" too."""
    return re.sub(r"[^\w+]", "", name.lower())


_SITES: dict[str, Site] = {}
for _row in _TABLE.strip().splitlines():
    _names, _url, _search = (part.strip() for part in _row.split("|"))
    _site = Site(_names.split(",")[0].strip(), _url, _search)
    for _name in _names.split(","):
        _SITES[_key(_name)] = _site


def site(name: str) -> Site | None:
    """The site people mean by `name` ("YouTube", "the youtube website")."""
    words = re.sub(r"^(?:the|my)\s+|\s+(?:web\s?site|site|web\s?page|home\s?page)$", "", name.strip(), flags=re.I)
    return _SITES.get(_key(words)) if _key(words) else None


def opened(url: str) -> Site | None:
    """The site at an address, when its own or a search page was opened."""
    host = re.sub(r"^https?://(?:www\.)?|[/?#].*$", "", url.lower(), flags=re.S)
    return next((s for s in _SITES.values() if re.sub(r"^https://(?:www\.)?|/.*$", "", s.url) == host), None)


def _encoded(query: str) -> tuple[str, str]:
    """`query` for an address: every letter escaped, and with the letters of
    other scripts as they are, which is a third as long."""
    return quote_plus(query), "".join(c if ord(c) > 127 else quote_plus(c) for c in query)


def fill(address: str, **words: str) -> str | None:
    """`address` with `words` in it, or None when it gets too long for an
    `open` line. Invisible characters, which no address may hold, go."""
    clean = {
        k: " ".join(
            "".join(" " if c.isspace() else c for c in v if unicodedata.category(c) not in ("Cf", "Cc")).split()
        )
        for k, v in words.items()
    }
    if not all(clean.values()):
        return None
    for i in (0, 1):
        url = address.format(**{k: _encoded(v)[i] for k, v in clean.items()})
        if len(url) <= MAX_OPEN_CHARS:
            return url
    return None


def directions(to: str, start: str = "") -> str | None:
    base = "https://www.google.com/maps/dir/?api=1&destination={to}"
    return fill(base + "&origin={start}", to=to, start=start) if start else fill(base, to=to)


_SPOKEN_DOT = re.compile(r"\s+dot\s+", re.I)
_SPOKEN_SLASH = re.compile(r"\s+(?:forward\s+)?slash\s+", re.I)


def address(text: str) -> str | None:
    """`text` as a web address people type or say ("example.com",
    "example dot com slash docs"), or None."""
    s = _SPOKEN_SLASH.sub("/", _SPOKEN_DOT.sub(".", text.strip()))
    bare = s.rstrip(".") if not re.search(r"[/?#]", s) else s
    if not bare or any(c.isspace() for c in bare):
        return None
    link = instant_link(bare)
    return link if link and link.lower().startswith(("https://", "http://", "mailto:")) else None
