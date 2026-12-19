"""Small talk, what people ask about Freefall itself, and what they told it of
themself.

    "hello"               -> "Hello! What can I do for you? …"
    "what can you do?"    -> what to say, by example
    "are you free?"       -> where the model runs and what leaves the computer

Fixed answers, without a model. A small one on this computer takes "good
morning" for something to do, and makes up what Freefall can do.

Pure. Anything else is None.
"""

from __future__ import annotations

import re

from .spoken import wording

_NAMES = (
    r"(?:there|free ?fall|again|buddy|friend|my friend|everyone|all|bro|man|mate|dear|sir|computer|pc|you|assistant|ji)"
)
_GREET = (
    r"(?:h+i+|he+y+|hell+o+|hiya|howdy|yo|greetings|hola|hallo|bonjour|salut|ciao|ola|namaste|namaskar|salaam|salam"
    r"|good (?:morning|afternoon|evening|day)|morning|evening)"
)
_PLAIN: list[tuple[re.Pattern[str], str]] = [
    (re.compile(f"(?:{pattern})$"), what)
    for pattern, what in (
        (rf"{_GREET}(?: {_GREET})*(?: {_NAMES})*", "hello"),
        (
            rf"(?:{_GREET}(?: {_NAMES})* )?(?:how are (?:you|things)|how(?:'?s| is) it going|how do you do|what'?s up|sup)"
            r"(?: (?:doing|today|now))*",
            "how",
        ),
        (
            r"(?:(?:ok|okay|no|great|nice|cool|perfect|good) )?(?:(?:many |a lot of )?thanks?|thank (?:you|u)|thx|ty|thnx|merci|gracias|danke"
            r"|dhanyavaad|dhanyavad|shukriya|i appreciate (?:it|that)|much appreciated)"
            rf"(?: (?:so much|very much|a lot|a ton|a million|again|for (?:that|this|it|the help|your help|helping)|{_NAMES}))*",
            "thanks",
        ),
        (
            r"(?:good ?night|good ?bye|bye(?: ?bye)?|see (?:you|ya)(?: (?:later|soon|tomorrow|around))?|see u|take care|later|cya"
            rf"|have a (?:good|great|nice) (?:day|night|evening|one|weekend)|i(?:'m| am) (?:done|finished|leaving))(?: {_NAMES})*",
            "bye",
        ),
        (
            r"(?:(?:that(?:'?s| is| was) |this is |it(?:'?s| is) |you(?:'?re| are) |so |very |really |pretty )*"
            r"(?:nice|great|cool|awesome|wow|perfect|excellent|amazing|brilliant|super|superb|fantastic|wonderful|good|smart"
            r"|the best|helpful|clever|fast|lovely)(?: (?:job|work|one|stuff|answer))?|well done|good (?:job|work)|i (?:love|like) (?:it|this|that|you)"
            rf"|love (?:it|this|you)|haha+|lol|wah|shabash)(?: {_NAMES})*",
            "praise",
        ),
        (r"(?:i(?:'m| am) )?sorry|my (?:bad|mistake)|oops", "sorry"),
        (
            r"(?:can|do) you (?:hear|see|understand) me(?: now)?|are you (?:there|here|on|awake|listening|working|ready|alive)"
            r"|(?:(?:mic|microphone|sound|voice) )?(?:test|testing)(?: (?:1|2|3|one|two|three|test|testing|123))*|(?:mic|sound|voice) check|is this (?:on|working)"
            r"|anyone there|you there",
            "here",
        ),
        (
            r"(?:(?:so|and|ok) )?what (?:all )?(?:can|do|could|else can) (?:you|u|freefall|this(?: app)?) (?:do|help(?: me)? with)(?: for me)?(?: here)?"
            r"|what (?:can|should|do) i (?:say|ask|do here|do with (?:you|this|freefall))(?: (?:to )?you)?|help(?: me)?|commands?|features?|examples?"
            r"|(?:show|tell|give)(?: me)? (?:what you can do|(?:some |the |your )?(?:commands?|examples?|features?|tricks))"
            r"|(?:what are|list|tell me)(?: all)? (?:you|your|the) (?:commands?|features?|skills|abilities|capabilities|functions)"
            r"|how (?:do|can|should) i (?:use|work with|talk to|start with|get started with) (?:you|this|it|this app|freefall)|how (?:do|does) (?:you|this|it|this app|freefall) work"
            r"|(?:get|getting) started|how can you help(?: me)?|what(?:'?s| is) (?:this app|freefall)(?: for)?|i need (?:some |your )?help",
            "can",
        ),
        (
            r"who (?:are|r) (?:you|u)|what (?:are|r) (?:you|u)(?: exactly)?|what(?:'?s| is) your name|(?:tell me|talk) about your ?self|introduce your ?self|do you have a name"
            r"|are you (?:an? )?(?:real|human|person|robot|bot|ai|alive|siri|alexa|cortana|chatgpt|gpt|google|claude|copilot)(?: (?:person|human|being))?"
            r"|who (?:made|created|built|developed|wrote|is behind) (?:you|this|freefall)",
            "who",
        ),
        (
            r"are you (?:free|offline|online|private|safe|secure|spying(?: on me)?|recording(?: me)?)(?: to use)?|do you (?:cost(?: (?:money|anything))?|work offline|work without (?:the )?internet"
            r"|(?:need|use) (?:the |an )?internet(?: connection)?|(?:record|spy on|track|watch|listen to) me|send my data(?: anywhere)?|(?:save|store|keep|share|sell) my data)|is (?:this|it|freefall) (?:free|private|safe|offline|secure)(?: to use)?"
            r"|how much (?:do you|does (?:this|it|freefall)) cost|(?:what|which) (?:ai |language )?(?:model|llm|ai) (?:are you|do you use|are you using|is this|is it|runs you)"
            r"|where do(?:es)? (?:my|the) (?:data|voice|words|text) go|do i (?:need|have) to pay",
            "free",
        ),
        (
            r"(?:let us |let'?s |lets |can we |i want to )?(?:talk|chat)(?: (?:to|with) (?:me|you))?(?: (?:a bit|a little|for a while|now))?",
            "talk",
        ),
        (
            r"how (?:do|can|should) i (?:stop|cancel|interrupt|shut) (?:you|this|it|freefall)(?: up)?|how (?:do|can) i make you stop",
            "stop",
        ),
        (
            r"(?:no )?(?:that|this|it|you)(?:'?s| is| was| are|'?re| were)? (?:wrong|incorrect|not (?:right|correct|working|true|what i (?:want|wanted|meant|asked|said)(?: for)?))"
            r"|(?:that|this|it) (?:did not|didn'?t|does not|doesn'?t|is not|isn'?t) (?:work|working|right|help)|not (?:what i (?:want|wanted|meant|asked)(?: for)?|working|right|that|good)"
            r"|(?:no )?wrong(?: one| app| answer| window)?|bad|you (?:did|got) (?:it|that) wrong|you made a mistake|nothing happened|why (?:did you do|would you do) that",
            "wrong",
        ),
        (
            r"(?:you(?:'?re| are) |so |such an? |very |too )*(?:stupid|dumb|useless|idiot|slow|terrible|awful|annoying|hopeless)(?: {_NAMES})*".replace(
                "{_NAMES}", _NAMES
            ),
            "insult",
        ),
    )
]
# An answer to nothing, unless a question is open (server/steps.py asks first).
_REPLIES = re.compile(
    r"(?:yes|yeah|yep|yup|sure|ok|okay|okey|k|alright|all right|fine|right|no|nope|nah|never ?mind|nothing|nothing else|not now|no thanks"
    r"|that'?s (?:all|it|fine)|got it|i see|i know|understood|hm+|um+|uh+|ah+|oh+|maybe|whatever|forget it|leave it|go ahead|do it|continue|cancel)"
    rf"(?: (?:please|thanks|{_NAMES}))*$"
)


def _key(text: str) -> str:
    """The words, lower case, with nothing around them."""
    s = text.lower().replace("’", "'")
    s = re.sub(r"[^\w\s']|_", " ", s)
    return " ".join(s.split())


def _of(text: str) -> str | None:
    if not isinstance(text, str) or len(text) > 120:
        return None
    # As it was said first: `wording` takes "hey Freefall" off a request.
    for said in dict.fromkeys((_key(text), _key(wording(text)))):
        for pattern, what in _PLAIN:
            if pattern.match(said):
                return what
    return None


def asks_about_freefall(text: str) -> bool:
    """ "What can you do?", "who are you?", "are you free?" """
    return _of(text) in ("can", "who", "free", "stop")


CAN = """I do things on this computer when you ask. Try one of these:

- “open Notepad and write a poem about rain”
- “turn on dark mode” or “set the volume to 30”
- “play lofi beats” or “search the web for train times”
- “what is on my screen?” or “summarize this”
- “set a timer for 10 minutes” or “add milk to my shopping list”
- “dictate”, and everything you say is typed

You can ask me any question too. The whole list is under “What can I say?”."""


def reply(text: str, *, hour: int | None = None, model: str = "") -> str | None:
    """What to say to `text` when it is small talk or about Freefall, else
    None. `hour`: on the user's clock. `model`: the planner's name when it
    runs on this computer."""
    what = _of(text)
    if what is None:
        return None
    if what == "hello":
        said = _key(text)
        part = re.search(r"\b(?:good )?(morning|afternoon|evening)\b", said)
        hello = f"Good {part[1]}" if part else "Hello"
        if part and hour is not None:  # "good morning" in the evening: no remark, no echo
            right = "morning" if 4 <= hour < 12 else "afternoon" if 12 <= hour < 17 else "evening"
            hello = "Hello" if part[1] != right else hello
        return f"{hello}! What can I do for you? Try “open Notepad”, or ask me anything."
    if what == "who":
        runs = f" The model that writes my words, {model}, runs on this computer." if model else ""
        return (
            "I am Freefall, a helper on your computer. I open apps, press buttons, type, write and answer questions."
            f"{runs} Ask “what can you do?” for examples."
        )
    if what == "free":
        if model:
            return (
                f"Yes, free and private. The model, {model}, runs on this computer: no account, no cost, and it works "
                "without the internet. What you say and type stays here. Only what you look up on the web, or open there, "
                "goes out."
            )
        return (
            "Freefall itself is free. The model you picked in Settings runs at its provider, which gets what you ask and "
            "may charge for it. Pick a model on this computer to keep everything here."
        )
    return {
        "how": "All good, thank you. What can I do for you?",
        "thanks": "You are welcome.",
        "talk": "Sure. What is on your mind?",
        "bye": "Bye! I am here when you need me.",
        "praise": "Glad to help. What is next?",
        "sorry": "No problem at all.",
        "here": "Yes, I am here. What can I do for you?",
        "can": CAN,
        "stop": "Say or type “stop”, or press Esc twice, in any app.",
        "wrong": (
            "Sorry about that. Say “undo” to take back the last change, or tell me again in other words, one step at a time."
        ),
        "insult": "Sorry. Tell me what you wanted, one step at a time, and I try again.",
    }[what]


_YES = re.compile(
    r"(?:yes|yeah|yep|yup|ya|sure|ok|okay|correct|right|exactly|of course|do it|go ahead|please do|haan|han|ha|ji|haa|theek hai|thik hai|sahi|bilkul|kar do|karo)"
    rf"(?: (?:yes|please|sure|do it|do that|that|correct|right|haan|ji|kar do|karo|{_NAMES}))*$"
)


def says_yes(text: str) -> bool:
    """ "Yes", "haan", "do it": the answer to a question that is open."""
    return isinstance(text, str) and bool(_YES.match(_key(text)))


def nothing_open(text: str) -> str | None:
    """What to say to "yes", "no" or "ok" when nothing waits for an answer."""
    if not isinstance(text, str) or not _REPLIES.match(_key(text)):
        return None
    if re.match(r"(?:no|nope|nah|never|nothing|not|that|forget|leave|cancel)\b", _key(text)):
        return "All right. I am here when you need me."
    return "All right. What shall I do? Nothing is waiting for an answer."


# A command that stops before it says of what: "open up", "search for".
_UNFINISHED: tuple[tuple[re.Pattern[str], str], ...] = (
    (
        re.compile(r"(?:can you |please |just )*(?:open|launch|start)(?: (?:up|the|a|an|my|it|this|that|please))*"),
        "Open what? Say for example “open Notepad” or “open YouTube”.",
    ),
    (
        re.compile(r"(?:can you |please )*(?:search|look|google|find|look up)(?: (?:up|for|the|a|me|something|it))*"),
        "Search for what? Say for example “search for train times”.",
    ),
    (
        re.compile(r"(?:can you |please )*(?:type|write)(?: (?:the|a|an|something|it|down))*"),
        "Write what? Say for example “type good morning” or “write a poem about rain in Notepad”.",
    ),
    (
        re.compile(r"(?:can you |please )*(?:turn|switch) (?:on|off)(?: (?:the|my|it))*"),
        "Turn what on or off? Say for example “turn on dark mode”.",
    ),
    (
        re.compile(r"(?:can you |please )*(?:close|quit|exit)(?: (?:the|my|up))*"),
        "Close what? Say “close this window” or “close Chrome”.",
    ),
    (
        re.compile(r"(?:can you |please )*(?:click|press|tap)(?: (?:on|the|a|it))*"),
        "Click what? Say the name that stands on it, for example “click Save”.",
    ),
    (
        re.compile(
            r"(?:can you |please )*(?:remind me|set (?:a |an )?(?:timer|alarm|reminder))(?: (?:to|for|at|in|about))*"
        ),
        "For when? Say for example “remind me in 10 minutes to call Sam”.",
    ),
    (
        re.compile(
            r"(?:can you |please )*(?:send|message|text|call|email)(?: (?:a|an|the|to|message|text|email|mail))*"
        ),
        "To whom, and what? Say for example “message Sam on WhatsApp that I am late”.",
    ),
)


def unfinished(text: str) -> str | None:
    """What to ask when a command does not say of what it is."""
    if not isinstance(text, str) or len(text) > 60:
        return None
    s = _key(wording(text))
    return next((ask for pattern, ask in _UNFINISHED if pattern.fullmatch(s)), None)


# ------------------------------------------------- what the user told of themself

# "call me a cab" and "call me tomorrow" name nobody, nor does "my name is on the list".
_CALLED = (
    r"(?!(?:an?|the|on|in|at|if|when|by|back|later|now|not|soon|today|tonight|tomorrow|maybe|please|again|asap|up|out)\b)"
    r"[^\W\d][\w'.-]*(?:\s+[^\W\d][\w'.-]*){0,3}"
)
_REMEMBER = re.compile(
    rf"^(?:remember(?:\s+that|:)?\s+(?!to\b)(?P<fact>.+)|(?P<name>(?:my\s+name\s+is|call\s+me|i\s+am\s+called|i'm\s+called)\s+{_CALLED}))$",
    re.I,
)
# "Remember this page": something on the screen, not a fact.
_POINTS = re.compile(r"^(?:me|you|it|this|that|these|those|him|her|them)\b(?!\s*:)(?:\s+\w+)?$", re.I)
_WHO_AM_I = re.compile(r"^(?:what(?:'?s| is) my name|who am i|do you know (?:my name|who i am))$")
_ABOUT_ME = re.compile(
    r"^(?:what do you (?:know|remember) (?:about|of) me|do you (?:know|remember) me|what (?:have i told you|did i tell you)(?: about me)?"
    r"|what do you remember|show(?: me)? (?:your|my) memory)$"
)
_FORGET = re.compile(
    r"^(?:forget (?:everything|all(?: of it)?|me|about me|what (?:you know|i told you))(?: .*)?|clear (?:your|my) memory|delete (?:your|my) memory)$"
)
FORGET = "Settings > Privacy > Memory shows everything I remember. “Clear” there forgets all of it."


def remembers(text: str) -> str | None:
    """The fact in "remember that I am vegetarian", "my name is Anna"."""
    m = _REMEMBER.match(wording(text).strip(" .!")) if isinstance(text, str) and len(text) <= 300 else None
    if not m or _POINTS.match(m["fact"] or ""):
        return None
    return " ".join((m["fact"] or m["name"]).split())


def told(memory: str) -> list[str]:
    """What the user stated, of the memory the app sends (core store.rs)."""
    for line in memory.splitlines():
        if line.startswith("Stated preferences:"):
            return [p.strip() for p in line.partition(":")[2].split(" | ") if p.strip()]
    return []


def about_me(text: str, memory: str) -> str | None:
    """An answer about the user, from what they told; None for anything else."""
    s = _key(wording(text)) if isinstance(text, str) and len(text) <= 120 else ""
    if _FORGET.match(s):
        return FORGET
    known = told(memory)
    if _WHO_AM_I.match(s):
        for fact in known:
            if m := re.search(r"(?:my name is|call me|i am called|i'm called)\s+(.{1,60})$", fact, re.I):
                return f"You are {m[1].strip(' .')}."
        return "You have not told me. Say “remember that my name is …”, and I know it from then on."
    if _ABOUT_ME.match(s):
        if not known:
            return "Nothing yet. Say “remember that …” with something about you, like “remember that I am vegetarian”."
        return "You told me:\n\n" + "\n".join(f"- {fact[0].upper()}{fact[1:]}" for fact in known)
    return None


_MINE = re.compile(
    r"^(?:(?:what|which|when|where|who)(?:'?s| is| are| was| were)|(?:do you know|tell me)(?: (?:what|when|where|who))?) my (?P<what>[\w][\w' ]{1,40}?)(?: is| are)?$"
)


_ON_SCREEN = re.compile(
    r"\b(?:tabs?|windows?|e ?mails?|mails?|messages?|notifications?|calendar|meetings?|appointments?|schedule|orders?|mouse|pointer|cursor"
    r"|balance|score|files?|photos?|location)\b"
)


def of_mine(text: str, memory: str) -> str | None:
    """ "What is my favourite food?": only what the user told. A model makes
    one up. None when the question is about something else."""
    m = _MINE.match(_key(wording(text))) if isinstance(text, str) and len(text) <= 120 else None
    if not m:
        return None
    if re.search(r"\b(?:password|passcode|pin|cvv)s?\b", m["what"]):
        return "I do not know your passwords, and I keep none."
    plain = lambda t: {w.replace("favorite", "favourite").rstrip("s") for w in _key(t).split()}  # noqa: E731
    what = plain(m["what"])
    for fact in told(memory):
        if what <= plain(fact):
            return f"You told me: {fact[0].lower() if not fact.startswith('I ') else fact[0]}{fact[1:]}."
    if _ON_SCREEN.search(m["what"]):
        return "I can only see it when it is open. Open it, then ask “what is on my screen?”."
    return f"You have not told me. Say “remember that my {m['what']} is …”, and I know it from then on."
