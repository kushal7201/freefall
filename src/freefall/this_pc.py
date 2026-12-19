"""Facts about this computer that no model knows: free space, memory, what is
open, what slows it down.

    "how much disk space do I have"  -> "C: 9 GB free of 118 GB …"
    "why is my computer so slow"     -> the memory left and the apps that take most

`match` only reads the request. `tell` asks the system, and takes up to a
second: run it in a thread. Nothing it finds leaves the computer, and nothing
is logged. Only for a brain on the user's own computer (server/session.py).
"""

from __future__ import annotations

import csv
import io
import os
import platform
import re
import shutil
import socket
import subprocess
import sys
import time

from .spoken import wording

_PC = r"(?:this|my|the)?\s*(?:computer|pc|laptop|machine|system|windows|desktop)"
_FACTS = [
    (what, re.compile(f"(?:{pattern})$", re.I))
    for what, pattern in (
        (
            "disk",
            r"(?:(?:check|show(?: me)?|what(?:'?s| is)|tell me|how (?:much|is)) )?(?:my |the )?(?:free |available |remaining )?(?:(?:disk|drive|storage|hard (?:disk|drive)|ssd) )?(?:space|storage|disk usage)"
            r"(?: (?:do i have|have i got|i have|is|are|left|free|available|remaining|there|on (?:my |the )?(?:(?P<drive>[a-z])(?: drive)?|computer|pc|laptop|disk|drive)))*"
            r"|(?:how full is|is) (?:my |the )?(?:disk|drive|storage|hard (?:disk|drive)|ssd|computer|laptop)(?: (?:almost )?full)?|am i (?:running )?(?:out of|low on) (?:disk )?space",
        ),
        (
            "memory",
            r"(?:(?:check|show(?: me)?|what(?:'?s| is)|tell me) )?(?:my |the )?(?:ram|memory)(?: (?:usage|use|status|left|free|available|size))+"
            r"|how much (?:free |available )?(?:ram|memory)(?: (?:do i have|have i got|is|are|left|free|available|used|in use|being used|there|does (?:my|this) (?:computer|pc|laptop) have|on (?:my|this) (?:computer|pc|laptop)))*",
        ),
        (
            "slow",
            rf"why (?:is|are|does) {_PC}(?: (?:so|running|run|very|this|getting|being))*(?: (?:slow|slowly|laggy|hanging|hang|stuck|freezing|lagging))+(?: today| now)?"
            rf"|{_PC} (?:is|runs|feels|keeps|has become)(?: (?:so|very|really|too|running|getting|being))*(?: (?:slow|slowly|laggy|hanging|stuck|freezing|lagging))+"
            rf"|what(?:'?s| is) (?:slowing (?:down )?{_PC}(?: down)?|(?:using|eating|taking|hogging)(?: up)?(?: (?:all|so much|most(?: of)?))*(?: (?:my|the|of|so|much|up))* (?:memory|ram|cpu|resources))"
            r"|which (?:app|apps|program|programs|process|processes) (?:use|uses|is using|are using|takes?|take up|takes up)(?: (?:the )?(?:most|all|so much))* (?:memory|ram|cpu|resources)",
        ),
        (
            "open",
            r"(?:what|which) (?:apps?|programs?|applications?|windows?)(?: (?:do i have|are|is|have i))*(?: (?:currently|now))?(?: (?:open|running))(?: (?:right )?now)?"
            r"|(?:list|show(?: me)?|tell me) (?:all )?(?:(?:the|my) )?(?:open|running) (?:apps|programs|windows|applications)|what do i have open|what(?:'?s| is) (?:open|running)(?: right now| now)?(?: on (?:my|this) (?:computer|pc|laptop))?",
        ),
        (
            "address",
            r"(?:(?:what(?:'?s| is)|show(?: me)?|tell me|check|find) )?(?:my |the )?(?:local |computer'?s? )?ip(?: ?address)?(?: of (?:my|this) (?:computer|pc|laptop))?",
        ),
        (
            "online",
            r"(?:am i|is (?:my|the|this) (?:computer|pc|laptop)|are we) (?:online|connected(?: to (?:the )?(?:internet|wi-?fi|network))?)"
            r"|(?:is|does) (?:my |the )?(?:internet|wi-?fi|network|connection)(?: connection)? (?:working|up|down|on|connected|work)|do i have (?:an? )?(?:internet|connection)(?: connection)?|check (?:my |the )?(?:internet|connection)(?: connection)?",
        ),
        (
            "specs",
            r"(?:(?:what(?:'?s| are| is)|show(?: me)?|tell me|check) )?(?:my |the |this )?(?:computer|pc|laptop|system)(?:'s)? (?:specs|specifications?|configuration|config|info|information|details)"
            r"|(?:what|which) (?:processor|cpu|graphics card|gpu|windows(?: version)?|version of windows|computer|laptop)(?: (?:do i have|have i got|is this|am i (?:using|on|running)|does (?:this|my) (?:computer|pc|laptop) have|is (?:in )?(?:this|my)(?: (?:computer|pc|laptop))?))+"
            r"|what(?:'?s| is) (?:my|the name of (?:my|this)|this) (?:computer|pc|laptop)(?:'?s)?(?: name)?|what(?:'?s| is) my (?:processor|cpu|graphics card|gpu|windows version)",
        ),
        (
            "screen",
            r"(?:what(?:'?s| is)|tell me|show(?: me)?|check) (?:my |the |this )?(?:screen|monitor|display)(?:'s)? (?:resolution|size|dimensions)"
            r"|(?:my )?screen resolution|(?:what|which) resolution (?:is|does|do) (?:my|this|the|i) (?:screen|monitor|display|have)(?: have)?",
        ),
        (
            "uptime",
            rf"how long (?:has|have) {_PC} been (?:on|running|up|turned on)|(?:system |computer )?uptime|when did (?:i|{_PC}) (?:last )?(?:start|restart|boot)(?: (?:this|my|the) (?:computer|pc|laptop))?",
        ),
    )
]


def match(text: str) -> tuple[str, str] | None:
    """(the fact asked for, the drive it is about or ""), or None."""
    if not isinstance(text, str) or len(text) > 120 or "\n" in text.strip():
        return None
    s = " ".join(wording(text).strip(" .!?").lower().split())
    for what, pattern in _FACTS:
        if m := pattern.match(s):
            if what == "disk" and s in ("space", "storage", "my space", "the space", "my storage", "the storage"):
                return None
            return what, (m.groupdict().get("drive") or "").upper()
    return None


def _gb(n: float) -> str:
    n /= 1 << 30
    return f"{n:.0f} GB" if n >= 20 else f"{n:.1f} GB"


def _drives() -> list[str]:
    if sys.platform != "win32":
        return ["/"]
    import ctypes

    have = ctypes.windll.kernel32.GetLogicalDrives()
    letters = [f"{chr(65 + i)}:\\" for i in range(26) if have >> i & 1]
    return [d for d in letters if ctypes.windll.kernel32.GetDriveTypeW(d) == 3]  # fixed: no stick, no network


def disk(only: str = "") -> str:
    lines, full = [], []
    for drive in _drives():
        if only and not drive.startswith(only):
            continue
        try:
            use = shutil.disk_usage(drive)
        except OSError:
            continue  # an empty or locked drive
        name = drive.rstrip("\\") if len(drive) > 1 else "The disk"
        lines.append(f"{name} {_gb(use.free)} free of {_gb(use.total)}")
        if use.free < max(use.total * 0.1, 5 << 30):
            full.append(name.rstrip(":"))
    if not lines:
        return f"There is no drive {only}." if only else "I could not read the drives."
    said = "\n".join(f"- {line}" for line in lines) if len(lines) > 1 else lines[0] + "."
    if full:
        which = " and ".join(full)
        said += (
            f"\n\n{which} {'is' if len(full) == 1 else 'are'} getting full. Say “open storage settings” to make room."
        )
    return said


def _memory() -> tuple[int, int]:
    """(free, all) in bytes; (0, 0) when the system does not say."""
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes

        class Status(ctypes.Structure):
            _fields_ = [("length", wintypes.DWORD), ("load", wintypes.DWORD)] + [
                (n, ctypes.c_ulonglong) for n in ("all", "free", "page_all", "page_free", "own_all", "own_free", "more")
            ]

        s = Status(length=ctypes.sizeof(Status))
        return (s.free, s.all) if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(s)) else (0, 0)
    try:
        page = os.sysconf("SC_PAGE_SIZE")
        return page * os.sysconf("SC_AVPHYS_PAGES"), page * os.sysconf("SC_PHYS_PAGES")
    except (ValueError, OSError, AttributeError):
        return 0, 0


def memory() -> str:
    free, whole = _memory()
    if not whole:
        return "This computer does not say how much memory is free."
    return f"{_gb(free)} of {_gb(whole)} of memory is free ({round(100 * (1 - free / whole))} % in use)."


def _tasks() -> dict[str, int]:
    """Bytes of memory by program, all its processes together."""
    if sys.platform != "win32":
        return {}
    try:
        out = subprocess.run(
            [
                os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", "tasklist.exe"),
                "/fo",
                "csv",
                "/nh",
            ],
            capture_output=True,
            timeout=8,
            stdin=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NO_WINDOW,
        ).stdout.decode("mbcs", "replace")
    except (OSError, subprocess.SubprocessError):
        return {}
    used: dict[str, int] = {}
    for row in csv.reader(io.StringIO(out)):
        if len(row) >= 5 and (kb := re.sub(r"\D", "", row[4])):
            used[row[0]] = used.get(row[0], 0) + int(kb) * 1024
    return used


_KNOWN = {
    "chrome.exe": "Google Chrome",
    "msedge.exe": "Microsoft Edge",
    "msedgewebview2.exe": "Edge inside other apps",
    "firefox.exe": "Firefox",
    "brave.exe": "Brave",
    "code.exe": "Visual Studio Code",
    "explorer.exe": "File Explorer",
    "msmpeng.exe": "Windows Security",
    "memory compression": "Windows (compressed memory)",
    "llama-server.exe": "Freefall's model",
    "ollama.exe": "Ollama",
    "ollama_llama_server.exe": "Freefall's model",
    "winword.exe": "Word",
    "excel.exe": "Excel",
    "powerpnt.exe": "PowerPoint",
    "whatsapp.exe": "WhatsApp",
    "searchapp.exe": "Windows Search",
    "svchost.exe": "Windows services",
    "node.exe": "Node.js",
    "claude.exe": "Claude",
}


def _program(exe: str) -> str:
    return _KNOWN.get(exe.lower()) or re.sub(r"\.exe$", "", exe, flags=re.I)


def _busy() -> float | None:
    """How much of the processor is in use, measured for a moment."""
    if sys.platform != "win32":
        return None
    import ctypes

    def read() -> tuple[int, int]:
        t = [ctypes.c_ulonglong() for _ in range(3)]
        ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(x) for x in t))
        return t[0].value, t[1].value + t[2].value  # idle; kernel (with idle) and user

    a = read()
    time.sleep(0.4)
    b = read()
    return 100 * (1 - (b[0] - a[0]) / (b[1] - a[1])) if b[1] > a[1] else None


def slow() -> str:
    """What takes the most of this computer right now."""
    free, whole = _memory()
    busy = _busy()
    top = sorted(_tasks().items(), key=lambda t: -t[1])[:5]
    lines = []
    if whole:
        short = free < whole * 0.15
        lines.append(
            f"- Memory: {_gb(free)} of {_gb(whole)} free"
            + (": that is little, close what you do not need" if short else "")
        )
    if busy is not None:
        lines.append(f"- Processor: {busy:.0f} % busy" + (": something works hard right now" if busy > 80 else ""))
    if top:
        lines.append(
            "- Most memory: "
            + ", ".join(f"{_program(n)} {_gb(b) if b >= 1 << 30 else f'{b >> 20} MB'}" for n, b in top)
        )
    try:
        use = shutil.disk_usage(os.environ.get("SystemDrive", "C:") + "\\" if sys.platform == "win32" else "/")
        if use.free < max(use.total * 0.1, 5 << 30):
            lines.append(f"- The system disk is nearly full: {_gb(use.free)} left")
    except OSError:
        pass
    if not lines:
        return "This computer does not say what slows it down."
    return "Right now:\n\n" + "\n".join(lines) + "\n\nSay “open task manager” to see more or to end a program."


def windows() -> list[tuple[str, str]]:
    """The open windows of this PC: their titles, and the file names of their
    programs without ".exe"."""
    if sys.platform != "win32":
        return []
    import ctypes
    from ctypes import wintypes

    user, kernel = ctypes.windll.user32, ctypes.windll.kernel32
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel.QueryFullProcessImageNameW.argtypes = (
        wintypes.HANDLE,
        wintypes.DWORD,
        wintypes.LPWSTR,
        ctypes.POINTER(wintypes.DWORD),
    )
    found: list[tuple[str, str]] = []

    def program(window) -> str:
        pid = wintypes.DWORD()
        user.GetWindowThreadProcessId(window, ctypes.byref(pid))
        process = kernel.OpenProcess(0x1000, False, pid.value)  # only its name
        if not process:
            return ""
        try:
            path, size = ctypes.create_unicode_buffer(1024), wintypes.DWORD(1024)
            return (
                os.path.basename(path.value)[:-4].lower()
                if kernel.QueryFullProcessImageNameW(process, 0, path, ctypes.byref(size))
                else ""
            )
        finally:
            kernel.CloseHandle(process)

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(window, _):
        if not user.IsWindowVisible(window) or user.GetWindow(window, 4):  # 4: a window owned by another one
            return True
        hidden = ctypes.c_int(0)  # an app of the Store that only sleeps has a window nobody sees
        ctypes.windll.dwmapi.DwmGetWindowAttribute(window, 14, ctypes.byref(hidden), 4)
        if hidden.value or user.GetWindowLongW(window, -20) & 0x80:  # a tool window
            return True
        size = user.GetWindowTextLengthW(window)
        if size:
            text = ctypes.create_unicode_buffer(size + 1)
            user.GetWindowTextW(window, text, size + 1)
            if text.value not in ("Program Manager", "Windows Input Experience"):
                found.append((" ".join(text.value.split()), program(window)))
        return True

    user.EnumWindows(each, 0)
    return found


# Programs that are called something else.
_PROGRAMS = {
    "word": "winword",
    "microsoft word": "winword",
    "powerpoint": "powerpnt",
    "edge": "msedge",
    "microsoft edge": "msedge",
    "google chrome": "chrome",
    "vs code": "code",
    "vscode": "code",
    "visual studio code": "code",
    "file explorer": "explorer",
    "files": "explorer",
    "paint": "mspaint",
    "task manager": "taskmgr",
    "whatsapp": "whatsapp",
    "command prompt": "cmd",
    "settings": "systemsettings",
}


def has_window(name: str, among: list[tuple[str, str]] | None = None) -> tuple[str, str] | None:
    """(title, program) of an open window of the app called `name`, or of the
    page with that name in a browser; None when there is none."""
    said = " ".join(re.sub(r"\s+(?:app|browser)$", "", name.lower()).split())
    want, words = _PROGRAMS.get(said, re.sub(r"[^a-z0-9]", "", said)), set(re.findall(r"\w+", said))
    rows = windows() if among is None else among
    for title, program in rows:
        if program and program == want:
            return title, program
    for title, program in rows:
        # "Untitled - Notepad", "Lofi beats - YouTube - Brave"
        if words and any(
            words <= set(re.findall(r"\w+", part.lower())) for part in re.split(r"\s+[-–—|]\s+", title)[-3:]
        ):
            return title, program
    return None


def open_windows() -> str:
    """The apps with a window, as their titles name them."""
    if sys.platform != "win32":
        return "I can only list open windows on Windows."
    titles = [title for title, _ in windows()]
    if not titles:
        return "No window is open."
    shown = [t if len(t) <= 80 else t[:79].rstrip() + "…" for t in dict.fromkeys(titles)]
    more = f"\n- and {len(shown) - 15} more" if len(shown) > 15 else ""
    return f"{len(shown)} open:\n\n" + "\n".join(f"- {t}" for t in shown[:15]) + more


def address() -> str:
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))  # picks the way out; nothing is sent
            here = s.getsockname()[0]
    except OSError:
        return "This computer is not connected to a network."
    return f"{here} in your own network. For the address the internet sees, say “google what is my ip”."


def online() -> str:
    if sys.platform != "win32":
        return address()
    import ctypes

    flags = ctypes.c_ulong(0)
    if ctypes.windll.wininet.InternetGetConnectedState(ctypes.byref(flags), 0):
        return "Yes, Windows says this computer is connected. If pages do not load, restart the router or say “open network status settings”."
    return "No, this computer is not connected. Say “open Wi-Fi settings” to pick a network."


def _registry(path: str, name: str) -> str:
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, path) as key:
            return str(winreg.QueryValueEx(key, name)[0]).strip()
    except OSError:
        return ""


def specs() -> str:
    _, whole = _memory()
    lines = [f"- Name: {platform.node()}"] if platform.node() else []
    if sys.platform == "win32":
        now = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"
        name, version = _registry(now, "ProductName"), _registry(now, "DisplayVersion") or _registry(now, "ReleaseId")
        build = sys.getwindowsversion().build
        if build >= 22000:
            name = name.replace("Windows 10", "Windows 11")  # what Windows 11 still writes there
        lines.append(f"- Windows: {name or 'Windows'}{', version ' + version if version else ''} (build {build})")
        if cpu := _registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"):
            lines.append(f"- Processor: {' '.join(cpu.split())}, {os.cpu_count()} threads")
        video = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
        cards = [c for i in range(4) if (c := _registry(rf"{video}\{i:04d}", "DriverDesc"))]
        if cards:
            lines.append(f"- Graphics: {', '.join(dict.fromkeys(cards))}")
    else:
        lines.append(f"- System: {platform.platform(terse=True)}, {os.cpu_count()} threads")
    if whole:
        lines.append(f"- Memory: {_gb(whole)}")
    space = disk().split("\n\n")[0]
    lines.append("- Disk: " + "; ".join(line.removeprefix("- ") for line in space.splitlines()).rstrip("."))
    return "\n".join(lines)


def screen() -> str:
    if sys.platform != "win32":
        return "I can only read the screen's size on Windows."
    import ctypes
    from ctypes import wintypes

    class Mode(ctypes.Structure):  # DEVMODEW
        _fields_ = [
            ("name", wintypes.WCHAR * 32),
            ("versions", wintypes.WORD * 2),
            ("size", wintypes.WORD),
            ("extra", wintypes.WORD),
            ("fields", wintypes.DWORD),
            ("place", wintypes.LONG * 4),
            ("printing", ctypes.c_short * 5),
            ("form", wintypes.WCHAR * 32),
            ("log_pixels", wintypes.WORD),
            ("bits", wintypes.DWORD),
            ("width", wintypes.DWORD),
            ("height", wintypes.DWORD),
            ("flags", wintypes.DWORD),
            ("hertz", wintypes.DWORD),
            ("rest", wintypes.DWORD * 8),
        ]

    mode = Mode(size=ctypes.sizeof(Mode))
    if not ctypes.windll.user32.EnumDisplaySettingsW(None, -1, ctypes.byref(mode)):  # -1: as it is now
        return "Windows does not say how large the screen is."
    return f"{mode.width} × {mode.height} pixels at {mode.hertz} Hz. Say “open display settings” to change it."


def uptime() -> str:
    if sys.platform == "win32":
        import ctypes

        tick = ctypes.windll.kernel32.GetTickCount64
        tick.restype = ctypes.c_ulonglong
        seconds = tick() // 1000
    else:
        seconds = int(time.monotonic())
    days, rest = divmod(seconds, 86400)
    hours, minutes = rest // 3600, rest % 3600 // 60
    parts = [
        f"{n} {unit}{'' if n == 1 else 's'}" for n, unit in ((days, "day"), (hours, "hour"), (minutes, "minute")) if n
    ]
    said = " and ".join(parts[:2]) or "less than a minute"
    tip = " A restart now and then helps a slow computer." if days >= 5 else ""
    return f"This computer has been on for {said}.{tip}"


_TELL = {
    "memory": memory,
    "slow": slow,
    "open": open_windows,
    "address": address,
    "online": online,
    "specs": specs,
    "screen": screen,
    "uptime": uptime,
}


def tell(ask: tuple[str, str]) -> str:
    """The answer to what `match` found."""
    what, drive = ask
    return disk(drive) if what == "disk" else _TELL[what]()
