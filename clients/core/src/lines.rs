//! The command lines the brain sends in `computer.commands`, the same grammar
//! as the Python and Swift parsers:
//!
//! ```text
//! move X Y            click X Y [left|right|middle] [xN]    double X Y
//! drag X1 Y1 X2 Y2    scroll X Y DX DY                       type "text"
//! press KEY[+KEY]     hold KEY | release KEY                 wait MS
//! press #N            type #N "text"                         focus #N
//! open "App or folder"
//! system volume up 10 | system window left | system screenshot ...  (below)
//! inspect/say/done/note/task/point ...   (no input: acknowledged as noop)
//! ```
//!
//! `system` lines go only to a client with the `system` capability: the OS
//! does them, not keys or clicks ([`SystemAction`]).
//!
//! The brain strips bullets, backticks and `click(...)` brackets, then sends
//! most lines as the model wrote them: `hotkey ctrl+t`, `click 10, 20` and
//! `type hello` arrive like that and must mean here what the brain checked.
//! Element lines always arrive in the form above.
//!
//! Drawing lines (box, circle, arrow, step, label, card, pen, marker, erase,
//! clear, answer, point; `x-draw` in protocol/freefall-protocol.v1.json) are
//! [`Line::Draw`], read by [`crate::draw`]. Only a client with an overlay
//! sends the `draw` capability; the others acknowledge what they get as no input.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Move {
        x: i64,
        y: i64,
    },
    Click {
        x: i64,
        y: i64,
        button: Button,
        count: u32,
    },
    Double {
        x: i64,
        y: i64,
    },
    Drag {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
    },
    Scroll {
        x: i64,
        y: i64,
        dx: i64,
        dy: i64,
    },
    Type {
        text: String,
    },
    Press {
        keys: Vec<String>,
    },
    Hold {
        key: String,
    },
    Release {
        key: String,
    },
    Wait {
        ms: u64,
    },
    PressElement {
        n: u32,
    },
    TypeElement {
        n: u32,
        text: String,
    },
    FocusElement {
        n: u32,
    },
    /// Open or bring forward an app, or open a folder, by name. Posts no input
    /// events, but it acts.
    Open {
        target: String,
    },
    /// A setting or command of the computer itself.
    System {
        action: SystemAction,
    },
    /// `copy X Y W H`: the brain sends the picture with the line; the client
    /// puts it on the clipboard. Posts no input events, but it acts.
    Copy,
    /// A drawing on the overlay, as written ([`crate::draw`] reads it).
    Draw {
        line: String,
    },
    /// say, done, note, task, inspect, point: nothing is posted.
    NoInput {
        verb: String,
    },
}

/// What a `system ...` line asks for:
///
/// ```text
/// system volume up|down|set N          system mute on|off|toggle
/// system brightness up|down|set N      system media play|next|previous|stop
/// system window minimize|maximize|restore|close|left|right|next|screenshot
/// system desktop                       system screenshot
/// system lock | sleep | restart | shutdown | signout
/// system timer SECONDS "label"         system timer cancel
/// system battery                       system theme dark|light
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemAction {
    Volume(Level),
    /// None toggles.
    Mute(Option<bool>),
    Brightness(Level),
    Media(MediaKey),
    Window(WindowMove),
    /// Minimize everything, or bring it back.
    ShowDesktop,
    /// The whole screen, to Pictures and the clipboard.
    Screenshot,
    Lock,
    Sleep,
    Restart,
    ShutDown,
    SignOut,
    Timer {
        seconds: u32,
        label: String,
    },
    TimerCancel,
    Battery,
    /// The colors of the computer and its apps.
    Theme {
        dark: bool,
    },
}

/// Percent points, 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Up(u8),
    Down(u8),
    Set(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKey {
    /// Play or pause, whichever is next.
    Play,
    Next,
    Previous,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMove {
    Minimize,
    Maximize,
    Restore,
    Close,
    /// Half the screen.
    Left,
    Right,
    /// The window behind this one, as Alt+Tab.
    Next,
    /// A picture of it, kept like one of the whole screen.
    Screenshot,
}

impl SystemAction {
    /// Ends the session, loses unsaved work or closes a window: the brain
    /// asks first, and the client refuses one that was not asked about.
    pub fn asks_first(&self) -> bool {
        matches!(
            self,
            SystemAction::Sleep
                | SystemAction::Restart
                | SystemAction::ShutDown
                | SystemAction::SignOut
                | SystemAction::Window(WindowMove::Close)
        )
    }
    /// Asked about even when the user turned confirmations off.
    pub fn always_asks(&self) -> bool {
        matches!(
            self,
            SystemAction::Restart | SystemAction::ShutDown | SystemAction::SignOut
        )
    }
    /// For the window of the app worked in, not the computer.
    pub fn needs_window(&self) -> bool {
        matches!(self, SystemAction::Window(_))
    }
}

/// "90 seconds", "10 minutes", "1 hour 30 minutes".
pub fn duration(seconds: u32) -> String {
    let unit = |n: u32, name: &str| match n {
        0 => None,
        1 => Some(format!("1 {name}")),
        n => Some(format!("{n} {name}s")),
    };
    if seconds < 120 && seconds != 60 {
        return unit(seconds, "second").unwrap_or_else(|| "0 seconds".into());
    }
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    [unit(h, "hour"), unit(m, "minute"), unit(s, "second")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

pub const MAX_TIMER_S: u32 = 24 * 60 * 60;
pub const MAX_TIMER_LABEL: usize = 80;

fn level(how: Option<&str>, n: Option<&str>) -> Result<Level, String> {
    let n = match n {
        Some(_) => int(n)?,
        None if how == Some("set") => return Err("set needs a number".into()),
        None => 10,
    };
    let n = u8::try_from(n)
        .ok()
        .filter(|n| *n <= 100)
        .ok_or("a level is 0 to 100")?;
    match how {
        Some("up") => Ok(Level::Up(n)),
        Some("down") => Ok(Level::Down(n)),
        Some("set") => Ok(Level::Set(n)),
        _ => Err("a level goes up, down or is set".into()),
    }
}

fn system(rest: &str) -> Result<SystemAction, String> {
    let lower = rest.to_ascii_lowercase();
    let mut toks = tokens(&lower);
    let what = toks.next().ok_or("system needs an action")?;
    let arg = toks.next();
    let arg2 = toks.next();
    let (action, used) = match what {
        "volume" => (SystemAction::Volume(level(arg, arg2)?), 2),
        "brightness" => (SystemAction::Brightness(level(arg, arg2)?), 2),
        "mute" => (
            SystemAction::Mute(match arg {
                Some("on") => Some(true),
                Some("off") => Some(false),
                Some("toggle") | None => None,
                _ => return Err("mute is on, off or toggle".into()),
            }),
            1,
        ),
        "media" => (
            SystemAction::Media(match arg {
                Some("play" | "pause") => MediaKey::Play,
                Some("next") => MediaKey::Next,
                Some("previous") => MediaKey::Previous,
                Some("stop") => MediaKey::Stop,
                _ => return Err("media is play, next, previous or stop".into()),
            }),
            1,
        ),
        "window" => (
            SystemAction::Window(match arg {
                Some("minimize") => WindowMove::Minimize,
                Some("maximize") => WindowMove::Maximize,
                Some("restore") => WindowMove::Restore,
                Some("close") => WindowMove::Close,
                Some("left") => WindowMove::Left,
                Some("right") => WindowMove::Right,
                Some("next") => WindowMove::Next,
                Some("screenshot") => WindowMove::Screenshot,
                _ => return Err("unknown window action".into()),
            }),
            1,
        ),
        "theme" => match arg {
            Some("dark") => (SystemAction::Theme { dark: true }, 1),
            Some("light") => (SystemAction::Theme { dark: false }, 1),
            _ => return Err("theme is dark or light".into()),
        },
        "timer" if arg == Some("cancel") => (SystemAction::TimerCancel, 1),
        "timer" => {
            let seconds = u32::try_from(int(arg)?)
                .ok()
                .filter(|s| (1..=MAX_TIMER_S).contains(s))
                .ok_or("a timer is 1 second to 24 hours")?;
            // The label as written, not lowercased: what follows the number.
            let after = rest.trim_start();
            let after = after.get("timer".len()..).unwrap_or_default().trim_start();
            let label = after.split_once(char::is_whitespace).map_or("", |(_, l)| l);
            let label = unquote(label)?;
            if label.chars().count() > MAX_TIMER_LABEL || label.chars().any(char::is_control) {
                return Err("timer label too long".into());
            }
            return Ok(SystemAction::Timer { seconds, label });
        }
        "desktop" => (SystemAction::ShowDesktop, 0),
        "screenshot" => (SystemAction::Screenshot, 0),
        "lock" => (SystemAction::Lock, 0),
        "sleep" => (SystemAction::Sleep, 0),
        "restart" => (SystemAction::Restart, 0),
        "shutdown" => (SystemAction::ShutDown, 0),
        "signout" => (SystemAction::SignOut, 0),
        "battery" => (SystemAction::Battery, 0),
        other => return Err(format!("unknown system action {other}")),
    };
    // Nothing may follow: `system lock the door` is not `system lock`.
    if tokens(&lower).count() > 1 + used {
        return Err(format!("system {what} takes no more than that"));
    }
    Ok(action)
}

pub const MAX_TYPE_CHARS: usize = 2_000;
pub const MAX_WAIT_MS: u64 = 10_000;
pub const MAX_OPEN_CHARS: usize = 200;

impl Line {
    pub fn is_element(&self) -> bool {
        matches!(
            self,
            Line::PressElement { .. } | Line::TypeElement { .. } | Line::FocusElement { .. }
        )
    }
    /// The frame-pixel point a pointer line acts on (first point for drag).
    pub fn point(&self) -> Option<(i64, i64)> {
        match *self {
            Line::Move { x, y } | Line::Click { x, y, .. } | Line::Double { x, y } | Line::Scroll { x, y, .. } => {
                Some((x, y))
            }
            Line::Drag { x1, y1, .. } => Some((x1, y1)),
            _ => None,
        }
    }
    /// The line acts, so the mode gate applies. Drawings, waits and words do not.
    pub fn posts_input(&self) -> bool {
        !matches!(self, Line::NoInput { .. } | Line::Wait { .. } | Line::Draw { .. })
    }
}

/// Arguments, separated by spaces or commas.
fn tokens(rest: &str) -> impl Iterator<Item = &str> {
    rest.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
}

/// A whole or decimal number in the i32 range, rounded half to even like the
/// Python and Swift parsers. No exponents.
fn int(tok: Option<&str>) -> Result<i64, String> {
    let t = tok.ok_or("missing number")?;
    let unsigned = t.strip_prefix('-').unwrap_or(t);
    let (whole, part) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    if [whole, part]
        .iter()
        .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("not a number".into());
    }
    let v = t.parse::<f64>().map_err(|_| "not a number")?;
    if !(i32::MIN as f64..=i32::MAX as f64).contains(&v) {
        return Err("number out of range".into());
    }
    Ok(v.round_ties_even() as i64)
}

/// `#N` and what follows it.
fn element_id(rest: &str) -> Result<(u32, &str), String> {
    let digits = rest.strip_prefix('#').ok_or("missing #N")?;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let (n, tail) = digits.split_at(end);
    match n.parse::<u32>() {
        Ok(n) if (1..=100_000).contains(&n) && !tail.starts_with(is_word) => Ok((n, tail.trim())),
        _ => Err("bad element id".into()),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_quoted(s: &str) -> bool {
    s.len() >= 2 && s.starts_with(['"', '\'']) && s.chars().next() == s.chars().last()
}

/// The text of a line: quoted (`"` or `'`, with `\\ \" \' \n \t` escapes) or as
/// written. An unknown escape stays as it is, so the client types exactly the
/// text the brain checked.
pub(crate) fn unquote(s: &str) -> Result<String, String> {
    let s = s.trim();
    let Some(quote) = s.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return Ok(s.into());
    };
    let mut escaped = false;
    let closed = s[1..].chars().any(|c| {
        let end = !escaped && c == quote;
        escaped = !escaped && c == '\\';
        end
    });
    if !closed {
        return Err("unterminated string".into());
    }
    if !is_quoted(s) {
        return Ok(s.into());
    }
    let mut out = String::new();
    let mut chars = s[1..s.len() - 1].chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(c @ ('"' | '\'' | '\\')) => out.push(c),
            Some(c) => out.extend(['\\', c]),
            None => out.push('\\'),
        }
    }
    Ok(out)
}

fn typed(text: String) -> Result<String, String> {
    match text.chars().count() {
        0 => Err("type needs text".into()),
        n if n > MAX_TYPE_CHARS => Err("text too long".into()),
        _ => Ok(text),
    }
}

/// `cmd+shift+t`, `ctrl + t`, `cmd++` (cmd and "+").
fn combo(rest: &str) -> Result<Vec<String>, String> {
    if !rest.contains('+') {
        return Ok(vec![tokens(rest).next().ok_or("missing key")?.to_ascii_lowercase()]);
    }
    let text = rest.split_whitespace().collect::<String>().to_ascii_lowercase();
    let mut keys: Vec<String> = text.split('+').map(String::from).collect();
    if text.ends_with("++") {
        keys.truncate(keys.len() - 2);
        keys.push("+".into());
    }
    if keys.iter().any(String::is_empty) {
        return Err("empty key in combo".into());
    }
    Ok(keys)
}

/// Other names the brain accepts for a verb and sends on unchanged.
fn canonical(verb: &str) -> &str {
    match verb {
        "doubleclick" | "double_click" | "dblclick" => "double",
        "rightclick" | "right_click" => "click",
        "mouse_move" | "hover" => "move",
        "key" | "hotkey" | "keypress" => "press",
        "sleep" => "wait",
        "finish" => "done",
        "write" => "type",
        v => v,
    }
}

pub fn parse(line: &str) -> Result<Line, String> {
    let line = line.trim();
    let end = line
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .unwrap_or(line.len());
    let (word, rest) = line.split_at(end);
    if rest.starts_with(is_word) {
        return Err(format!(
            "unknown verb {}",
            line.split_whitespace().next().unwrap_or_default()
        ));
    }
    let word = word.to_ascii_lowercase();
    let right = matches!(word.as_str(), "rightclick" | "right_click");
    let verb = canonical(&word);
    let rest = rest.trim();
    if verb == "focus" || (matches!(verb, "press" | "click" | "type") && rest.starts_with('#')) {
        return element(verb, right, rest);
    }
    let quoted = rest.strip_prefix(':').unwrap_or(rest); // `type: "text"` is accepted too
    let mut toks = tokens(rest);
    Ok(match verb {
        "move" => Line::Move {
            x: int(toks.next())?,
            y: int(toks.next())?,
        },
        "click" => {
            let (x, y) = (int(toks.next())?, int(toks.next())?);
            let mut button = if right { Button::Right } else { Button::Left };
            let mut count = 1;
            for t in toks {
                match t.to_ascii_lowercase().as_str() {
                    "left" => button = Button::Left,
                    "right" => button = Button::Right,
                    "middle" => button = Button::Middle,
                    "x1" => count = 1,
                    "x2" => count = 2,
                    "x3" => count = 3,
                    _ => return Err(format!("unknown click option {t}")),
                }
            }
            Line::Click { x, y, button, count }
        }
        "double" => Line::Double {
            x: int(toks.next())?,
            y: int(toks.next())?,
        },
        "drag" => Line::Drag {
            x1: int(toks.next())?,
            y1: int(toks.next())?,
            x2: int(toks.next())?,
            y2: int(toks.next())?,
        },
        "scroll" => Line::Scroll {
            x: int(toks.next())?,
            y: int(toks.next())?,
            dx: int(toks.next())?,
            dy: int(toks.next())?,
        },
        "type" => Line::Type {
            text: typed(unquote(quoted)?)?,
        },
        "press" => Line::Press { keys: combo(rest)? },
        "hold" | "release" => {
            let mut key = toks.next().ok_or("missing key")?.to_ascii_lowercase();
            if key == "mouse" {
                // hold mouse [left|right|middle] / release mouse [...]: a button, left by default.
                let button = toks
                    .next()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_else(|| "left".into());
                if !matches!(button.as_str(), "left" | "right" | "middle") {
                    return Err(format!("unknown mouse button {button:?}"));
                }
                key = format!("mouse_{button}");
            }
            if verb == "hold" {
                Line::Hold { key }
            } else {
                Line::Release { key }
            }
        }
        "wait" => match int(toks.next())? {
            ms if (0..=MAX_WAIT_MS as i64).contains(&ms) => Line::Wait { ms: ms as u64 },
            _ => return Err("wait out of range".into()),
        },
        "open" => {
            let target = unquote(quoted)?;
            if target.trim().is_empty()
                || target.chars().count() > MAX_OPEN_CHARS
                || target.chars().any(char::is_control)
            {
                return Err("open needs an app or folder name".into());
            }
            Line::Open { target }
        }
        "system" => Line::System { action: system(rest)? },
        "copy" => {
            for _ in 0..4 {
                int(toks.next())?;
            }
            Line::Copy
        }
        "inspect" | "say" | "done" | "note" | "task" => Line::NoInput { verb: verb.into() },
        // `point "Click the Apply button"` is the brain's own pointer lane.
        "point" if rest.starts_with(['"', '\'']) => Line::NoInput { verb: verb.into() },
        v if v == "point" || v == "ink" || freefall_lines::draw::is_draw_verb(&freefall_lines::draw::alias(v)) => {
            Line::Draw { line: line.into() }
        }
        "" => return Err("empty line".into()),
        other => return Err(format!("unknown verb {other}")),
    })
}

/// `press #N`, `click #N`, `type #N "text"`, `focus #N`.
fn element(verb: &str, right: bool, rest: &str) -> Result<Line, String> {
    let (n, tail) = element_id(rest)?;
    if verb == "type" {
        if !is_quoted(tail) {
            return Err("type #N needs quoted text".into());
        }
        return Ok(Line::TypeElement {
            n,
            text: typed(unquote(tail)?)?,
        });
    }
    if right || !tail.is_empty() {
        return Err(format!("{verb} #N takes no options"));
    }
    Ok(if verb == "focus" {
        Line::FocusElement { n }
    } else {
        Line::PressElement { n }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_demo_script_and_elements() {
        assert_eq!(parse("move 640 360").unwrap(), Line::Move { x: 640, y: 360 });
        assert_eq!(
            parse("click 640 360 right x2").unwrap(),
            Line::Click {
                x: 640,
                y: 360,
                button: Button::Right,
                count: 2
            }
        );
        assert_eq!(
            parse(r#"type "hello \"you\"\n""#).unwrap(),
            Line::Type {
                text: "hello \"you\"\n".into()
            }
        );
        assert_eq!(
            parse("press cmd+Space").unwrap(),
            Line::Press {
                keys: vec!["cmd".into(), "space".into()]
            }
        );
        assert_eq!(parse("press #3").unwrap(), Line::PressElement { n: 3 });
        assert_eq!(parse("click #3").unwrap(), Line::PressElement { n: 3 });
        assert_eq!(
            parse(r#"type #2 "Jev""#).unwrap(),
            Line::TypeElement {
                n: 2,
                text: "Jev".into()
            }
        );
        assert_eq!(parse("focus #9").unwrap(), Line::FocusElement { n: 9 });
        assert_eq!(
            parse(r#"say "This is a dry run.""#).unwrap(),
            Line::NoInput { verb: "say".into() }
        );
        assert_eq!(parse("drag 1 2 3 4").unwrap().point(), Some((1, 2)));
        assert_eq!(parse("hold Control").unwrap(), Line::Hold { key: "control".into() });
        assert_eq!(
            parse("hold mouse").unwrap(),
            Line::Hold {
                key: "mouse_left".into()
            }
        );
        assert_eq!(
            parse("hold mouse right").unwrap(),
            Line::Hold {
                key: "mouse_right".into()
            }
        );
        assert_eq!(
            parse("release mouse").unwrap(),
            Line::Release {
                key: "mouse_left".into()
            }
        );
        assert_eq!(parse("release all").unwrap(), Line::Release { key: "all".into() });
        assert!(parse("hold mouse sideways").is_err());
    }

    /// Lines the Python parser accepts and sends on unchanged.
    #[test]
    fn reads_lines_as_models_write_them() {
        let click = |x, y, button| Line::Click { x, y, button, count: 1 };
        assert_eq!(parse("CLICK 10, 20").unwrap(), click(10, 20, Button::Left));
        assert_eq!(parse("click 10.6 20.5").unwrap(), click(11, 20, Button::Left)); // half to even
        assert_eq!(parse("right_click 3 4").unwrap(), click(3, 4, Button::Right));
        assert_eq!(parse("double_click 3 4").unwrap(), Line::Double { x: 3, y: 4 });
        assert_eq!(parse("hover 3 4").unwrap(), Line::Move { x: 3, y: 4 });
        assert_eq!(parse("sleep 250 ms").unwrap(), Line::Wait { ms: 250 });
        for (line, keys) in [
            ("hotkey ctrl + t", ["ctrl", "t"]),
            ("press cmd++", ["cmd", "+"]),
            ("press cmd+,", ["cmd", ","]),
        ] {
            assert_eq!(
                parse(line).unwrap(),
                Line::Press {
                    keys: keys.map(String::from).into()
                },
                "{line}"
            );
        }
        for (line, text) in [
            ("type hello", "hello"),
            ("write 'hi'", "hi"),
            (r#"type: "a""#, "a"),
            (r#"type "it\'s""#, "it's"),
            (r#"type "C:\dir""#, r"C:\dir"),
            (r#"type "a" b"#, r#""a" b"#),
        ] {
            assert_eq!(parse(line).unwrap(), Line::Type { text: text.into() }, "{line}");
        }
    }

    #[test]
    fn parses_open() {
        let open = parse(r#"open "Notepad""#).unwrap();
        assert_eq!(
            open,
            Line::Open {
                target: "Notepad".into()
            }
        );
        assert!(open.posts_input(), "open acts, so the mode gate applies");
    }

    #[test]
    fn parses_system_lines() {
        use SystemAction as S;
        for (line, action) in [
            ("system volume up 10", S::Volume(Level::Up(10))),
            ("system volume down", S::Volume(Level::Down(10))),
            ("system volume set 40", S::Volume(Level::Set(40))),
            ("system mute toggle", S::Mute(None)),
            ("system mute on", S::Mute(Some(true))),
            ("system brightness set 100", S::Brightness(Level::Set(100))),
            ("system media play", S::Media(MediaKey::Play)),
            ("system window left", S::Window(WindowMove::Left)),
            ("System Window Close", S::Window(WindowMove::Close)),
            ("system window screenshot", S::Window(WindowMove::Screenshot)),
            ("system desktop", S::ShowDesktop),
            ("system theme dark", S::Theme { dark: true }),
            ("system theme light", S::Theme { dark: false }),
            ("system screenshot", S::Screenshot),
            ("system lock", S::Lock),
            ("system timer cancel", S::TimerCancel),
            (
                r#"system timer 600 "Check the Oven""#,
                S::Timer {
                    seconds: 600,
                    label: "Check the Oven".into(),
                },
            ),
            (
                "system timer 5",
                S::Timer {
                    seconds: 5,
                    label: String::new(),
                },
            ),
            ("system battery", S::Battery),
        ] {
            let parsed = parse(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(parsed, Line::System { action }, "{line}");
            assert!(parsed.posts_input(), "system lines act, so the mode gate applies");
        }
        for bad in [
            "system",
            "system format c:",
            "system volume",
            "system volume set",
            "system volume set 101",
            "system volume sideways 5",
            "system lock the door",
            "system window",
            "system timer 0",
            "system timer 90000",
            "system timer soon",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(S::ShutDown.asks_first() && S::Window(WindowMove::Close).asks_first());
        assert!(!S::Lock.asks_first() && !S::Window(WindowMove::Left).asks_first());
    }

    #[test]
    fn drawings_post_nothing_and_copy_acts() {
        for line in [
            r#"box 10 20 100 40 "Save""#,
            "circle #3",
            "arrow 1 2 3 4",
            "highlight 1 2 3 4",
            r#"point 10 20 "here""#,
            "point #4",
            r#"answer "Open Settings""#,
            "clear",
            "erase @a",
        ] {
            let parsed = parse(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(parsed, Line::Draw { line: line.into() });
            assert!(!parsed.posts_input());
        }
        assert_eq!(
            parse(r#"point "Click Apply""#).unwrap(),
            Line::NoInput { verb: "point".into() }
        );
        assert_eq!(parse("copy 1 2 30 40").unwrap(), Line::Copy);
        assert!(parse("copy 1 2").is_err());
    }

    #[test]
    fn rejects_malformed_lines() {
        for bad in [
            "",
            "click",
            "click 1",
            "click 1 2 sideways",
            "click 1 2 x9",
            "click 1e3 2",
            "click1 2",
            r#"type "cut off"#,
            r#"type """#,
            "press",
            "press a++b",
            "press +",
            "focus 3",
            "press #0",
            "press #3 x2",
            "right_click #3",
            "type #2 hello",
            "hold mouse sideways",
            "wait 99999",
            "scroll 0 0 0 2147483648",
            r#"open """#,
            "open \"a\nb\"",
            "rm -rf /",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let long = format!("type \"{}\"", "a".repeat(MAX_TYPE_CHARS + 1));
        assert!(parse(&long).is_err());
    }
}
