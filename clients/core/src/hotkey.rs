//! The talk, open and stop keys: chords, and what a key press means for them.
//!
//! A setting is text: `ctrl+win`, `rctrl`, `f8`, `ctrl+alt+space`. The names
//! are those of the command lines (`freefall_lines::keys`), plus the sides of
//! the modifiers (`lctrl`, `ralt`) and some keys only a shortcut uses.
//!
//! [`Keys`] is fed every key event the low-level hook sees and says what it
//! means. It makes no OS call: what Windows believes about a key comes in as
//! `is_down`, so every order of presses is tested without a keyboard. Three
//! rules keep the user's keyboard working whatever happens:
//!
//! - A modifier always reaches the apps, down and up. Only the other key of a
//!   chord is kept from them, with its repeats and its release.
//! - A release is kept from the apps only when Windows believes the key is up
//!   already, so no key can stay down for Windows.
//! - Esc is never part of a chord.

use freefall_lines::keys::normalize_key;

/// The talk chord let go within this time was a tap.
pub const TAP_S: f64 = 0.180;
/// A key that joins a talk chord of modifiers within this time made it some
/// other shortcut (ctrl+win+arrow). Later it is a slip in the middle of a
/// sentence: the key does what it does, and what was said is kept.
pub const JOIN_S: f64 = 1.5;
/// A held key repeats at the latest after a second (the slowest setting). A
/// press that comes later than this is a new one: the release was missed.
const REPEAT_S: f64 = 1.2;

const VK_ESCAPE: u32 = 0x1B;
const CTRL: usize = 0;
const ALT: usize = 1;
const SHIFT: usize = 2;
const WIN: usize = 3;

/// The modifiers in the order people write them, with the codes Windows
/// reports for the left and the right one.
const MODIFIERS: [(&str, [u32; 2]); 4] = [
    ("Ctrl", [0xA2, 0xA3]),
    ("Alt", [0xA4, 0xA5]),
    ("Shift", [0xA0, 0xA1]),
    ("Win", [0x5B, 0x5C]),
];

/// Keys every app needs for typing and moving: a chord with one of them needs
/// Ctrl, Alt or Win. Name, virtual-key code, what people call it. Letters,
/// digits and the number pad's digits belong here too (`key_code`).
const TYPING: &[(&str, u32, &str)] = &[
    ("delete", 0x08, "Backspace"),
    ("tab", 0x09, "Tab"),
    ("return", 0x0D, "Enter"),
    ("escape", VK_ESCAPE, "Esc"),
    ("space", 0x20, "Space"),
    ("pageup", 0x21, "Page Up"),
    ("pagedown", 0x22, "Page Down"),
    ("end", 0x23, "End"),
    ("home", 0x24, "Home"),
    ("left", 0x25, "Left arrow"),
    ("up", 0x26, "Up arrow"),
    ("right", 0x27, "Right arrow"),
    ("down", 0x28, "Down arrow"),
    ("forwarddelete", 0x2E, "Delete"),
    (";", 0xBA, ";"),
    ("=", 0xBB, "="),
    ("+", 0xBB, "="),
    (",", 0xBC, ","),
    ("-", 0xBD, "-"),
    (".", 0xBE, "."),
    ("/", 0xBF, "/"),
    ("`", 0xC0, "`"),
    ("[", 0xDB, "["),
    ("\\", 0xDC, "\\"),
    ("]", 0xDD, "]"),
    ("'", 0xDE, "'"),
];

/// Keys that may be a shortcut alone, besides F1 to F24.
const FREE: &[(&str, u32, &str)] = &[
    ("pause", 0x13, "Pause"),
    ("capslock", 0x14, "Caps Lock"),
    ("printscreen", 0x2C, "Print Screen"),
    ("insert", 0x2D, "Insert"),
    ("help", 0x2F, "Help"),
    ("menu", 0x5D, "Menu"),
    ("numlock", 0x90, "Num Lock"),
    ("scrolllock", 0x91, "Scroll Lock"),
    ("mute", 0xAD, "Mute"),
    ("volumedown", 0xAE, "Volume Down"),
    ("volumeup", 0xAF, "Volume Up"),
    ("nexttrack", 0xB0, "Next Track"),
    ("previoustrack", 0xB1, "Previous Track"),
    ("playpause", 0xB3, "Play"),
];

/// Chords that already do something everywhere: their modifiers, their key,
/// and what they do.
const TAKEN: &[(&[usize], u32, &str)] = &[
    (&[CTRL, ALT], 0x2E, "is kept by Windows"),
    (&[WIN], 0x4C, "locks the computer"),
    (&[WIN], 0x09, "shows all windows"),
    (&[ALT], 0x09, "switches windows"),
    (&[CTRL, ALT], 0x09, "switches windows"),
    (&[ALT], 0x73, "closes windows"),
    (&[CTRL], 0x41, "selects everything"),
    (&[CTRL], 0x43, "copies"),
    (&[CTRL], 0x46, "searches"),
    (&[CTRL], 0x50, "prints"),
    (&[CTRL], 0x53, "saves"),
    (&[CTRL], 0x56, "pastes"),
    (&[CTRL], 0x58, "cuts"),
    (&[CTRL], 0x59, "repeats"),
    (&[CTRL], 0x5A, "undoes"),
];

/// The code of a key that is not a modifier.
fn key_code(name: &str) -> Option<u32> {
    let number = |prefix: &str| name.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
    if let Some(n @ 1..=24) = number("f") {
        return Some(0x6F + n);
    }
    if let Some(n @ 0..=9) = number("num") {
        return Some(0x60 + n);
    }
    // Names only a shortcut uses are not key names of the command lines.
    let name = normalize_key(name, true).unwrap_or_else(|| name.to_string());
    match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase() as u32),
        _ => TYPING
            .iter()
            .chain(FREE)
            .find(|(n, ..)| *n == name)
            .map(|(_, vk, _)| *vk),
    }
}

/// May be a shortcut without Ctrl, Alt or Win.
fn stands_alone(vk: u32) -> bool {
    (0x70..=0x87).contains(&vk) || FREE.iter().any(|(_, v, _)| *v == vk)
}

fn key_label(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x60..=0x69 => format!("Number pad {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => TYPING
            .iter()
            .chain(FREE)
            .find(|(_, v, _)| *v == vk)
            .map_or_else(|| format!("key {vk}"), |(.., label)| label.to_string()),
    }
}

/// Which modifier a code is.
fn modifier_of(vk: u32) -> Option<usize> {
    MODIFIERS.iter().position(|(_, codes)| codes.contains(&vk))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Either,
    Left,
    Right,
}

impl Side {
    fn codes(self, modifier: usize) -> &'static [u32] {
        let codes = &MODIFIERS[modifier].1;
        match self {
            Side::Either => codes,
            Side::Left => &codes[..1],
            Side::Right => &codes[1..],
        }
    }
}

/// `ctrl` (either side), `lctrl`, `rightalt`: which modifier, and which side.
fn modifier_named(name: &str) -> Option<(usize, Side)> {
    if name == "altgr" {
        return Some((ALT, Side::Right));
    }
    let plain = |name: &str| match normalize_key(name, true)?.as_str() {
        "control" => Some(CTRL),
        "option" => Some(ALT),
        "shift" => Some(SHIFT),
        "cmd" => Some(WIN),
        _ => None,
    };
    let sided = |prefixes: [&str; 2]| prefixes.iter().find_map(|p| plain(name.strip_prefix(p)?));
    plain(name)
        .map(|m| (m, Side::Either))
        .or_else(|| sided(["left", "l"]).map(|m| (m, Side::Left)))
        .or_else(|| sided(["right", "r"]).map(|m| (m, Side::Right)))
}

/// A shortcut: modifiers, and at most one other key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    modifiers: [Option<Side>; 4],
    key: Option<u32>,
}

impl Chord {
    /// Read a setting. The error is a sentence for the user.
    pub fn parse(text: &str) -> Result<Chord, String> {
        let text = text.to_lowercase().replace(' ', "");
        // `ctrl++` ends with the plus key.
        let (text, plus) = match text.strip_suffix('+') {
            Some(rest) if rest.is_empty() || rest.ends_with('+') => (rest.trim_end_matches('+'), true),
            _ => (text.as_str(), false),
        };
        let names = text
            .split('+')
            .filter(|_| !text.is_empty())
            .chain(plus.then_some("plus"));
        let mut chord = Chord {
            modifiers: [None; 4],
            key: None,
        };
        for name in names {
            if let Some((m, side)) = modifier_named(name) {
                if chord.modifiers[m].replace(side).is_some() {
                    return Err(format!("{} is in this shortcut twice.", MODIFIERS[m].0));
                }
                continue;
            }
            let key = match name {
                "" => return Err("This shortcut is not complete: a key is missing next to a plus sign.".into()),
                "fn" => return Err("Windows never sees the Fn key. Choose another key.".into()),
                _ => key_code(name),
            };
            let Some(vk) = key else {
                let name: String = name.chars().take(20).collect();
                return Err(format!(
                    "Freefall does not know the key \"{name}\". Use names such as ctrl, alt, shift, win, space or f8."
                ));
            };
            if chord.key.replace(vk).is_some() {
                return Err("A shortcut can have only one key besides Ctrl, Alt, Shift and Win.".into());
            }
        }
        match chord.refusal() {
            Some(why) => Err(why),
            None => Ok(chord),
        }
    }

    /// Why a chord cannot work, in a sentence for the user.
    fn refusal(&self) -> Option<String> {
        let held: Vec<usize> = (0..4).filter(|m| self.modifiers[*m].is_some()).collect();
        let typing = held.is_empty() || held == [SHIFT];
        let label = self.label();
        match self.key {
            Some(VK_ESCAPE) => Some("Esc is kept for stopping: Esc twice always stops everything.".into()),
            Some(vk) if typing && !stands_alone(vk) => Some(format!(
                "{label} alone cannot be a shortcut: every app needs it. Add Ctrl, Alt or Win."
            )),
            Some(vk) => TAKEN
                .iter()
                .find(|(m, v, _)| *v == vk && *m == held)
                .map(|(.., does)| format!("{label} {does}. Choose another shortcut.")),
            None if held.is_empty() => Some("This shortcut has no key.".into()),
            None if typing => {
                Some("Shift alone cannot be a shortcut: every app needs it. Add Ctrl, Alt or Win.".into())
            }
            None if held == [WIN] => Some("Win alone opens the Start menu. Add Ctrl, Alt or Shift.".into()),
            None => None,
        }
    }

    /// For people: "Ctrl+Win", "Right Ctrl", "Ctrl+Alt+Space".
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = (0..4)
            .filter_map(|m| {
                let name = MODIFIERS[m].0;
                Some(match self.modifiers[m]? {
                    Side::Either => name.to_string(),
                    Side::Left => format!("Left {name}"),
                    Side::Right => format!("Right {name}"),
                })
            })
            .collect();
        parts.extend(self.key.map(key_label));
        parts.join("+")
    }

    /// The codes that satisfy each part of the chord.
    fn parts(&self) -> impl Iterator<Item = &[u32]> {
        let modifiers = (0..4).filter_map(|m| Some(self.modifiers[m]?.codes(m)));
        modifiers.chain(self.key.as_ref().map(std::slice::from_ref))
    }

    fn has(&self, vk: u32) -> bool {
        self.parts().any(|codes| codes.contains(&vk))
    }

    /// The same keys press both.
    fn same(&self, other: &Chord) -> bool {
        self.key == other.key
            && self.modifiers.iter().zip(&other.modifiers).all(|pair| match pair {
                (Some(a), Some(b)) => a == b || *a == Side::Either || *b == Side::Either,
                (a, b) => a == b,
            })
    }

    /// `part` is the beginning of this chord: whoever presses this one
    /// presses all of `part` on the way.
    fn contains(&self, part: &Chord) -> bool {
        (part.key.is_none() || part.key == self.key)
            && part
                .modifiers
                .iter()
                .zip(&self.modifiers)
                .all(|(p, s)| p.is_none() || s.is_some())
    }
}

/// The three settings. None: no key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Chords {
    pub talk: Option<Chord>,
    pub open: Option<Chord>,
    pub stop: Option<Chord>,
}

impl Chords {
    /// Read `talk_key`, `open_key` and `stop_key`; empty is none. One that
    /// cannot work is left out and says why, so it never takes the others
    /// away with it.
    pub fn read(talk: &str, open: &str, stop: &str) -> (Chords, Vec<String>) {
        let mut problems = Vec::new();
        let mut good: Vec<(&str, Chord)> = Vec::new();
        let mut read = |what: &'static str, text: &str| {
            if text.trim().is_empty() {
                return None;
            }
            let chord = match Chord::parse(text) {
                Ok(c) => c,
                Err(why) => {
                    problems.push(format!("The {what} key does not work. {why}"));
                    return None;
                }
            };
            if let Some((other, _)) = good.iter().find(|(_, c)| c.same(&chord)) {
                problems.push(format!(
                    "The {what} key is the same as the {other} key, {}. Give each its own.",
                    chord.label()
                ));
                return None;
            }
            good.push((what, chord));
            Some(chord)
        };
        let chords = Chords {
            talk: read("talk", talk),
            open: read("open", open),
            stop: read("stop", stop),
        };
        (chords, problems)
    }

    fn each(&self) -> impl Iterator<Item = (KeyAction, Chord)> {
        [
            (KeyAction::TalkDown, self.talk),
            (KeyAction::Open, self.open),
            (KeyAction::Stop, self.stop),
        ]
        .into_iter()
        .filter_map(|(action, chord)| Some((action, chord?)))
    }

    fn have(&self, vk: u32) -> bool {
        self.each().any(|(_, c)| c.has(vk))
    }
}

/// What the keys say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// The talk chord is complete: record from now on.
    TalkDown,
    /// It was let go: what was said counts.
    TalkUp,
    /// It was let go within [`TAP_S`]: not speech, the panel opens.
    TalkTap,
    /// Another key joined it, or Esc: drop what was recorded.
    TalkCancel,
    Open,
    Stop,
}

/// A [`KeyAction`] and when it happened, in seconds on the clock of
/// `safety::UserEvent::t`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyEvent {
    pub action: KeyAction,
    pub t: f64,
}

/// What the hook does with one key event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Verdict {
    /// For the engine, in order.
    pub actions: Vec<KeyAction>,
    /// Keep the event from every app.
    pub swallow: bool,
    /// The key belongs to a Freefall chord: not the user taking over.
    pub chord: bool,
    /// Send a key that means nothing before this event goes on, so that
    /// Windows does not take the modifier for a press of its own (Win alone
    /// opens the Start menu, Alt alone a menu bar, Ctrl+Shift alone changes
    /// the keyboard layout).
    pub mask: bool,
}

/// A key that is down, as the hook saw it.
#[derive(Debug, Clone, Copy)]
struct Down {
    vk: u32,
    /// Its press was kept from the apps, so Windows believes it is up.
    taken: bool,
    /// When it was last pressed or repeated.
    last: f64,
}

/// The state of the three chords. Lives on the hook's thread.
#[derive(Debug, Default)]
pub struct Keys {
    chords: Chords,
    /// Modifiers and keys of the chords only.
    down: Vec<Down>,
    /// The talk chord is held, since when.
    talking: Option<f64>,
    /// Open or stop made of modifiers alone: it counts when they are let go,
    /// unless another key came (`ctrl+alt` must not fire on ctrl+alt+t).
    waiting: Option<KeyAction>,
    /// A chord was completed with a modifier down and no other key has
    /// reached Windows since.
    mask: bool,
}

impl Keys {
    /// Use these chords from now on. The same ones again change nothing, so a
    /// talk key that is held stays held. A key that is down already was
    /// pressed for something else: it counts after it was let go.
    pub fn set(&mut self, chords: Chords, t: f64, is_down: &dyn Fn(u32) -> bool) -> Option<KeyAction> {
        if chords == self.chords {
            return None;
        }
        let other_talk = chords.talk != self.chords.talk;
        self.chords = chords;
        self.waiting = None;
        let modifiers = MODIFIERS.iter().flat_map(|(_, codes)| *codes);
        for vk in modifiers.chain(chords.each().filter_map(|(_, c)| c.key)) {
            if is_down(vk) && !self.down.iter().any(|d| d.vk == vk) {
                self.down.push(Down {
                    vk,
                    taken: false,
                    last: t,
                });
            }
        }
        self.talking.take_if(|_| other_talk).map(|_| KeyAction::TalkCancel)
    }

    /// The talk chord is held: call [`Keys::watch`] until it is not.
    pub fn talking(&self) -> bool {
        self.talking.is_some()
    }

    /// One key event. `ours`: the agent posted it. `is_down`: what Windows
    /// believes about a key, from before this event.
    pub fn feed(&mut self, vk: u32, down: bool, t: f64, ours: bool, is_down: &dyn Fn(u32) -> bool) -> Verdict {
        if ours {
            return Verdict::default();
        }
        // An on-screen keyboard can send the modifiers without a side.
        let vk = match vk {
            0x10 => MODIFIERS[SHIFT].1[0],
            0x11 => MODIFIERS[CTRL].1[0],
            0x12 => MODIFIERS[ALT].1[0],
            vk => vk,
        };
        let mut v = Verdict {
            chord: modifier_of(vk).is_some() && self.chords.have(vk),
            ..Verdict::default()
        };
        if down {
            self.press(vk, t, is_down, &mut v);
        } else {
            self.release(vk, t, is_down, &mut v);
        }
        v
    }

    fn press(&mut self, vk: u32, t: f64, is_down: &dyn Fn(u32) -> bool, v: &mut Verdict) {
        // Win+L, then the lock screen: the hook never saw Win go up. Without
        // this, Ctrl alone would be ctrl+win from then on.
        self.forget_released(t, is_down, &mut v.actions);
        let held = self.talking.is_some();
        if let Some(d) = self.down.iter_mut().find(|d| d.vk == vk) {
            if !d.taken || held || t - d.last <= REPEAT_S {
                d.last = t;
                v.swallow = d.taken;
                v.chord |= d.taken;
                return;
            }
            self.down.retain(|d| d.vk != vk);
        }
        if modifier_of(vk).is_some() || self.chords.have(vk) {
            self.down.push(Down {
                vk,
                taken: false,
                last: t,
            });
        }
        match self.completed(vk) {
            Some((action, chord)) => {
                self.complete(action, chord, vk, t, v);
                self.mask = self.any_modifier(is_down);
            }
            None => self.other_key(vk, t, v),
        }
    }

    /// The longest chord this press completes: all of its keys are down and
    /// no modifier besides. A key that already served a chord counts again
    /// after a new press. The stop key also works while the talk key is held.
    fn completed(&self, vk: u32) -> Option<(KeyAction, Chord)> {
        let talk = self.talking.and(self.chords.talk);
        self.chords
            .each()
            .filter(|(action, chord)| {
                let extra = |m: usize| {
                    chord.modifiers[m].is_none()
                        && !(*action == KeyAction::Stop && talk.is_some_and(|t| t.modifiers[m].is_some()))
                        && MODIFIERS[m].1.iter().any(|vk| self.is_held(*vk))
                };
                let served = |d: &Down| d.taken && chord.has(d.vk);
                chord.has(vk) && self.all_held(chord) && !self.down.iter().any(served) && !(0..4).any(extra)
            })
            .filter(|(action, _)| talk.is_none() || *action != KeyAction::TalkDown)
            .max_by_key(|(_, chord)| chord.parts().count())
    }

    fn complete(&mut self, action: KeyAction, chord: Chord, vk: u32, t: f64, v: &mut Verdict) {
        if let Some(talk) = self.talking.and(self.chords.talk)
            && (action == KeyAction::Stop || chord.contains(&talk))
        {
            self.talking = None;
            v.actions.push(KeyAction::TalkCancel);
        }
        self.waiting = None;
        if chord.key == Some(vk)
            && let Some(d) = self.down.iter_mut().find(|d| d.vk == vk)
        {
            d.taken = true;
            v.swallow = true;
            v.chord = true;
        }
        if action == KeyAction::TalkDown {
            self.talking = Some(t);
        }
        if action == KeyAction::TalkDown || chord.key.is_some() {
            v.actions.push(action);
        } else {
            self.waiting = Some(action);
        }
    }

    /// A key that completes no chord.
    fn other_key(&mut self, vk: u32, t: f64, v: &mut Verdict) {
        if let (Some(since), Some(talk)) = (self.talking, self.chords.talk)
            && !talk.has(vk)
            && (vk == VK_ESCAPE || (talk.key.is_none() && t - since <= JOIN_S))
        {
            self.talking = None;
            v.actions.push(KeyAction::TalkCancel);
        }
        if !self.waiting_chord().is_some_and(|c| c.has(vk)) {
            self.waiting = None;
        }
        if modifier_of(vk).is_none() {
            self.mask = false;
        }
    }

    fn release(&mut self, vk: u32, t: f64, is_down: &dyn Fn(u32) -> bool, v: &mut Verdict) {
        // Once is enough: the key then lies between the press and the release
        // of every modifier that is down.
        v.mask = modifier_of(vk).is_some() && std::mem::take(&mut self.mask);
        // Not known: it went down before Freefall looked, or where it cannot.
        let Some(i) = self.down.iter().position(|d| d.vk == vk) else {
            return;
        };
        // Taken, yet down for Windows: it was let go and pressed again where
        // the hook cannot see. Windows needs this release.
        let taken = self.down.swap_remove(i).taken && !is_down(vk);
        v.swallow = taken;
        v.chord |= taken;
        self.end_talk(t, &mut v.actions);
        if let Some(chord) = self.waiting_chord()
            && !self.all_held(&chord)
        {
            v.actions.extend(self.waiting.take());
        }
    }

    /// A mouse button or the wheel. With one modifier alone as the talk key,
    /// Ctrl+click and Ctrl+wheel are shortcuts of their own. With more keys
    /// held, people point at what they talk about.
    pub fn pointer(&mut self, t: f64) -> Option<KeyAction> {
        self.waiting = None;
        let (since, talk) = (self.talking?, self.chords.talk?);
        if talk.key.is_some() || talk.parts().count() > 1 || t - since > JOIN_S {
            return None;
        }
        self.talking = None;
        Some(KeyAction::TalkCancel)
    }

    /// Call this about every 100 ms while the talk chord is held. A release
    /// the hook never saw (the lock screen, a window running as
    /// administrator) must not leave the microphone open. Windows knows
    /// nothing about a key that was kept from it, so `blind` says that there
    /// was input the hook did not see: then that key cannot be trusted either.
    pub fn watch(&mut self, t: f64, blind: bool, is_down: &dyn Fn(u32) -> bool) -> Vec<KeyAction> {
        let mut actions = Vec::new();
        self.forget_released(t, is_down, &mut actions);
        if blind
            && let Some(talk) = self.talking.and(self.chords.talk)
            && self.down.iter().any(|d| d.taken && talk.has(d.vk))
        {
            self.talking = None;
            actions.push(KeyAction::TalkUp);
        }
        actions
    }

    /// Drop the keys Windows believes are up.
    fn forget_released(&mut self, t: f64, is_down: &dyn Fn(u32) -> bool, actions: &mut Vec<KeyAction>) {
        self.down.retain(|d| d.taken || is_down(d.vk));
        self.end_talk(t, actions);
        if self.waiting_chord().is_some_and(|c| !self.all_held(&c)) {
            self.waiting = None;
        }
        self.mask &= self.any_modifier(is_down);
    }

    /// The first key of the chord that is let go ends it.
    fn end_talk(&mut self, t: f64, actions: &mut Vec<KeyAction>) {
        if let (Some(since), Some(talk)) = (self.talking, self.chords.talk)
            && !self.all_held(&talk)
        {
            self.talking = None;
            actions.push(if t - since <= TAP_S {
                KeyAction::TalkTap
            } else {
                KeyAction::TalkUp
            });
        }
    }

    fn waiting_chord(&self) -> Option<Chord> {
        let waiting = self.waiting?;
        self.chords.each().find(|(a, _)| *a == waiting).map(|(_, c)| c)
    }

    fn is_held(&self, vk: u32) -> bool {
        self.down.iter().any(|d| d.vk == vk)
    }

    /// Also one that went down where the hook cannot see.
    fn any_modifier(&self, is_down: &dyn Fn(u32) -> bool) -> bool {
        let mut codes = MODIFIERS.iter().flat_map(|(_, codes)| codes);
        codes.any(|vk| self.is_held(*vk) || is_down(*vk))
    }

    fn all_held(&self, chord: &Chord) -> bool {
        chord.parts().all(|codes| codes.iter().any(|vk| self.is_held(*vk)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyAction::*;

    const LCTRL: u32 = 0xA2;
    const RCTRL: u32 = 0xA3;
    const LALT: u32 = 0xA4;
    const RALT: u32 = 0xA5;
    const LSHIFT: u32 = 0xA0;
    const LWIN: u32 = 0x5B;
    const RWIN: u32 = 0x5C;
    const SPACE: u32 = 0x20;
    const RIGHT: u32 = 0x27;
    const F8: u32 = 0x77;
    const F9: u32 = 0x78;
    const CAPS: u32 = 0x14;

    fn chords(talk: &str, open: &str, stop: &str) -> Chords {
        let (chords, problems) = Chords::read(talk, open, stop);
        assert_eq!(problems, Vec::<String>::new());
        chords
    }

    /// A keyboard, Windows and the apps: what the hook lets through is what
    /// Windows believes, and Windows acts on modifiers pressed alone.
    struct Pc {
        keys: Keys,
        t: f64,
        /// Down for Windows.
        down: Vec<u32>,
        /// What reached the apps.
        apps: Vec<(u32, bool)>,
        actions: Vec<KeyAction>,
        taken_over: usize,
        start_menu: usize,
        /// Win went down and no other key came since.
        win_alone: bool,
        /// A Freefall chord was pressed since Win went down.
        chord_with_win: bool,
    }

    impl Pc {
        fn new(chords: Chords) -> Pc {
            Pc::with_down(chords, &[])
        }

        fn with_down(chords: Chords, down: &[u32]) -> Pc {
            let mut keys = Keys::default();
            assert_eq!(keys.set(chords, 0.0, &|vk| down.contains(&vk)), None);
            Pc {
                keys,
                t: 0.0,
                down: down.to_vec(),
                apps: vec![],
                actions: vec![],
                taken_over: 0,
                start_menu: 0,
                win_alone: false,
                chord_with_win: false,
            }
        }

        /// An event reaches Windows. True: it opens the Start menu although a
        /// Freefall chord was pressed with this Win key.
        fn windows(&mut self, vk: u32, down: bool) -> bool {
            self.apps.push((vk, down));
            let win = vk == LWIN || vk == RWIN;
            let again = self.down.contains(&vk);
            self.down.retain(|k| *k != vk);
            if down {
                self.down.push(vk);
                self.win_alone &= modifier_of(vk).is_some();
                if win && !again {
                    (self.win_alone, self.chord_with_win) = (true, false);
                }
                return false;
            }
            let opens = win && std::mem::take(&mut self.win_alone);
            self.start_menu += opens as usize;
            opens && self.chord_with_win
        }

        fn event(&mut self, vk: u32, down: bool) {
            let before = self.down.clone();
            let v = self.keys.feed(vk, down, self.t, false, &|k| before.contains(&k));
            self.actions.extend(&v.actions);
            assert!(
                !v.swallow || modifier_of(vk).is_none(),
                "a modifier was taken from the apps"
            );
            if v.mask {
                self.windows(0xE8, true);
                self.windows(0xE8, false);
            }
            if !v.swallow {
                assert!(!self.windows(vk, down), "a Freefall chord opened the Start menu");
            }
            self.chord_with_win |= v.actions.iter().any(|a| matches!(a, TalkDown | Open | Stop));
            self.taken_over += (down && !v.chord) as usize;
        }

        fn after(&mut self, ms: u64) -> &mut Pc {
            self.t += ms as f64 / 1000.0;
            self
        }
        fn press(&mut self, vk: u32) -> &mut Pc {
            self.event(vk, true);
            self
        }
        fn release(&mut self, vk: u32) -> &mut Pc {
            self.event(vk, false);
            self
        }
        fn tell(&mut self) -> Vec<KeyAction> {
            std::mem::take(&mut self.actions)
        }
        fn watch(&mut self, blind: bool) -> Vec<KeyAction> {
            let down = self.down.clone();
            self.keys.watch(self.t, blind, &|k| down.contains(&k))
        }
    }

    #[test]
    fn settings_become_chords_people_recognize() {
        for (text, label) in [
            ("ctrl+win", "Ctrl+Win"),
            ("win + ctrl", "Ctrl+Win"),
            ("Control+Super", "Ctrl+Win"),
            ("rctrl", "Right Ctrl"),
            ("rightctrl", "Right Ctrl"),
            ("leftalt+lshift", "Left Alt+Left Shift"),
            ("ralt", "Right Alt"),
            ("altgr", "Right Alt"),
            ("ctrl", "Ctrl"),
            ("f8", "F8"),
            ("shift+f13", "Shift+F13"),
            ("f24", "F24"),
            ("capslock", "Caps Lock"),
            ("ctrl+alt+space", "Ctrl+Alt+Space"),
            ("ctrl+shift+d", "Ctrl+Shift+D"),
            ("ctrl+delete", "Ctrl+Delete"),
            ("ctrl+backspace", "Ctrl+Backspace"),
            ("ctrl++", "Ctrl+="),
            ("ctrl+`", "Ctrl+`"),
            ("win+right", "Win+Right arrow"),
            ("alt+num5", "Alt+Number pad 5"),
            ("scrolllock", "Scroll Lock"),
        ] {
            assert_eq!(Chord::parse(text).map(|c| c.label()).as_deref(), Ok(label), "{text}");
        }
    }

    #[test]
    fn what_cannot_work_is_refused_in_plain_words() {
        for (text, says) in [
            ("hyper+x", "does not know the key \"hyper\""),
            ("f25", "does not know the key \"f25\""),
            ("a", "A alone cannot be a shortcut"),
            ("7", "7 alone cannot be a shortcut"),
            ("shift+a", "Shift+A alone cannot be a shortcut"),
            ("space", "Space alone cannot be a shortcut"),
            ("return", "Enter alone cannot be a shortcut"),
            ("tab", "Tab alone cannot be a shortcut"),
            ("+", "= alone cannot be a shortcut"),
            ("down", "Down arrow alone cannot be a shortcut"),
            ("esc", "Esc twice always stops everything"),
            ("ctrl+shift+esc", "Esc twice always stops everything"),
            ("ctrl+alt+del", "Ctrl+Alt+Delete is kept by Windows"),
            ("win+l", "Win+L locks the computer"),
            ("rwin+l", "Right Win+L locks the computer"),
            ("ctrl+c", "Ctrl+C copies"),
            ("alt+tab", "Alt+Tab switches windows"),
            ("win", "Win alone opens the Start menu"),
            ("rshift", "Shift alone cannot be a shortcut"),
            ("fn", "never sees the Fn key"),
            ("ctrl+a+b", "only one key besides"),
            ("ctrl+rctrl", "Ctrl is in this shortcut twice"),
            ("ctrl+", "a key is missing"),
            ("ctrl++a", "a key is missing"),
            ("", "has no key"),
        ] {
            let why = Chord::parse(text).expect_err(text);
            assert!(why.contains(says), "{text}: {why}");
            assert!(why.ends_with('.') && !why.contains('!'), "{text}: {why}");
        }
        // A longer name is not echoed whole into the panel.
        assert!(Chord::parse(&"x".repeat(500)).unwrap_err().len() < 150);
    }

    #[test]
    fn a_bad_setting_never_takes_the_others_away() {
        let (c, problems) = Chords::read("ctrl+win", "space", "");
        assert!(c.talk.is_some() && c.open.is_none() && c.stop.is_none());
        assert_eq!(problems.len(), 1);
        assert!(
            problems[0].starts_with("The open key does not work. Space alone"),
            "{problems:?}"
        );
        // The same keys twice, also when one setting names a side.
        for (talk, open) in [("ctrl+win", "win+ctrl"), ("ctrl+win", "rctrl+win"), ("f8", "F8")] {
            let (c, problems) = Chords::read(talk, open, "f9");
            assert!(c.talk.is_some() && c.open.is_none() && c.stop.is_some());
            assert!(
                problems[0].starts_with("The open key is the same as the talk key"),
                "{problems:?}"
            );
        }
        assert_eq!(Chords::read("lctrl+win", "rctrl+win", "").1, Vec::<String>::new());
        assert_eq!(Chords::read("", "", ""), (Chords::default(), vec![]));
    }

    #[test]
    fn holding_the_talk_keys_talks_whatever_the_order() {
        for (first, second) in [(LCTRL, LWIN), (LWIN, LCTRL), (RCTRL, LWIN), (RWIN, LCTRL)] {
            for (up, then) in [(first, second), (second, first)] {
                let mut pc = Pc::new(chords("ctrl+win", "ctrl+alt+space", ""));
                pc.press(first).after(80);
                assert_eq!(pc.tell(), [], "half a chord is nothing");
                pc.press(second);
                assert_eq!(pc.tell(), [TalkDown], "at once");
                for _ in 0..40 {
                    pc.after(33).press(second); // the keyboard repeats the last key
                }
                assert_eq!(pc.tell(), []);
                assert_eq!(pc.watch(false), []);
                pc.after(10).release(up);
                assert_eq!(pc.tell(), [TalkUp], "the first key let go ends it");
                pc.after(500).release(then);
                assert_eq!(pc.tell(), []);
                assert_eq!((pc.start_menu, pc.taken_over), (0, 0));
                assert!(pc.down.is_empty());
            }
        }
    }

    #[test]
    fn a_tap_opens_the_panel_and_a_second_press_talks_again() {
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.press(LCTRL).after(20).press(LWIN).after(150).release(LWIN);
        assert_eq!(pc.tell(), [TalkDown, TalkTap]);
        // Ctrl is still down: Win again completes the chord again.
        pc.after(100).press(LWIN).after(181).release(LCTRL);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        pc.after(5).release(LWIN);
        assert_eq!((pc.tell(), pc.start_menu), (vec![], 0));
    }

    #[test]
    fn another_key_makes_it_another_shortcut() {
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.press(LCTRL).press(LWIN).after(300).press(RIGHT);
        assert_eq!(pc.tell(), [TalkDown, TalkCancel]);
        // The arrow reaches Windows, again and again, and talks no more.
        pc.after(100).release(RIGHT).after(100).press(RIGHT).release(RIGHT);
        pc.release(LWIN).release(LCTRL);
        assert_eq!(pc.tell(), []);
        assert_eq!(pc.apps.iter().filter(|e| **e == (RIGHT, true)).count(), 2);
        assert!(
            !pc.apps.iter().any(|e| e.0 == 0xE8),
            "the arrow already kept the Start menu shut"
        );
        assert_eq!((pc.start_menu, pc.taken_over), (0, 2));
        // A third modifier is another shortcut too.
        pc.after(1000)
            .press(LCTRL)
            .press(LWIN)
            .after(50)
            .press(LSHIFT)
            .after(50);
        pc.release(LSHIFT).release(LWIN).release(LCTRL);
        assert_eq!(pc.tell(), [TalkDown, TalkCancel]);
        assert_eq!(pc.start_menu, 0);
    }

    #[test]
    fn a_slip_in_the_middle_of_a_sentence_keeps_what_was_said() {
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.press(LCTRL)
            .press(LWIN)
            .after(4000)
            .press(LALT)
            .after(60)
            .release(LALT);
        assert_eq!(pc.tell(), [TalkDown]);
        // Esc is never a slip.
        pc.after(1000).press(VK_ESCAPE).release(VK_ESCAPE);
        assert_eq!(pc.tell(), [TalkCancel]);
        assert!(pc.apps.contains(&(VK_ESCAPE, true)), "and it still reaches the apps");
        assert_eq!(pc.taken_over, 2, "Alt is in no chord here, Esc never is");
    }

    #[test]
    fn extra_modifiers_do_not_press_a_chord() {
        let mut pc = Pc::new(chords("ctrl+win", "ctrl+alt+space", "f9"));
        pc.press(LSHIFT)
            .press(LCTRL)
            .press(LWIN)
            .release(LWIN)
            .release(LCTRL)
            .release(LSHIFT);
        pc.press(LCTRL).press(LALT).press(LSHIFT).press(SPACE).release(SPACE);
        pc.release(LSHIFT).release(LALT).release(LCTRL);
        pc.press(LCTRL).press(F9).release(F9).release(LCTRL);
        assert_eq!(pc.tell(), []);
        assert!(pc.apps.contains(&(SPACE, true)) && pc.apps.contains(&(F9, true)));
    }

    #[test]
    fn the_key_of_a_chord_never_reaches_the_apps() {
        let mut pc = Pc::new(chords("f8", "ctrl+alt+space", "capslock"));
        pc.press(LCTRL).press(LALT).press(SPACE);
        for _ in 0..10 {
            pc.after(33).press(SPACE);
        }
        assert_eq!(pc.tell(), [Open], "once, however long it is held");
        // Space is let go last: its repeats must not be typed either.
        pc.release(LALT).release(LCTRL);
        for _ in 0..10 {
            pc.after(33).press(SPACE);
        }
        pc.release(SPACE);
        assert!(!pc.apps.iter().any(|e| e.0 == SPACE));
        assert!(
            pc.apps.contains(&(0xE8, true)),
            "Alt let go alone would open a menu bar"
        );
        pc.press(CAPS).release(CAPS);
        assert_eq!(pc.tell(), [Stop]);
        assert!(!pc.apps.iter().any(|e| e.0 == CAPS), "Caps Lock does not toggle");
        pc.press(F8).after(400).release(F8);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        assert!(!pc.apps.iter().any(|e| e.0 == F8));
        assert_eq!(pc.taken_over, 0);
        // Alt is pressed again with Space still down: Space has opened the
        // panel already.
        pc.press(LCTRL).press(LALT).press(SPACE).release(LALT).press(LALT);
        assert_eq!(pc.tell(), [Open]);
        pc.release(LALT).release(LCTRL).release(SPACE);
        // Alone, or with another modifier, they are the apps' keys.
        pc.press(SPACE)
            .release(SPACE)
            .press(LSHIFT)
            .press(CAPS)
            .release(CAPS)
            .release(LSHIFT);
        assert_eq!(pc.tell(), []);
        assert!(pc.apps.contains(&(SPACE, true)) && pc.apps.contains(&(CAPS, true)));
        assert!(pc.down.is_empty());
    }

    #[test]
    fn typing_and_clicking_go_on_while_a_function_key_talks() {
        let mut pc = Pc::new(chords("f8", "", "f9"));
        pc.press(F8).after(200).press(0x41).release(0x41);
        assert_eq!(pc.keys.pointer(pc.t), None);
        assert_eq!((pc.tell(), pc.taken_over), (vec![TalkDown], 1));
        // The stop key ends it too.
        pc.after(200).press(F9).release(F9).release(F8);
        assert_eq!(pc.tell(), [TalkCancel, Stop]);
    }

    #[test]
    fn the_stop_key_works_while_the_talk_keys_are_held() {
        let mut pc = Pc::new(chords("ctrl+win", "f7", "f9"));
        pc.press(LCTRL).press(LWIN).after(3000).press(F9);
        assert_eq!(pc.tell(), [TalkDown, TalkCancel, Stop]);
        pc.release(F9).release(LWIN).release(LCTRL);
        assert_eq!((pc.tell(), pc.start_menu), (vec![], 0));
        // Any other chord needs exactly its own keys.
        pc.after(1000).press(LCTRL).press(LWIN).after(3000).press(0x76);
        assert_eq!(pc.tell(), [TalkDown]);
    }

    #[test]
    fn chords_may_contain_each_other() {
        let mut pc = Pc::new(chords("ctrl+win", "ctrl+win+space", "rctrl"));
        pc.press(LCTRL).press(LWIN).after(90).press(SPACE);
        assert_eq!(pc.tell(), [TalkDown, TalkCancel, Open]);
        pc.after(50).release(SPACE).release(LWIN).release(LCTRL);
        assert_eq!((pc.tell(), pc.start_menu), (vec![], 0));
        // The shorter one made of modifiers alone waits for the release.
        pc.after(900).press(RCTRL).after(60).release(RCTRL);
        assert_eq!(pc.tell(), [Stop]);
        pc.press(RCTRL)
            .after(60)
            .press(LWIN)
            .after(700)
            .release(RCTRL)
            .release(LWIN);
        assert_eq!(pc.tell(), [TalkDown, TalkUp], "it grew into the talk chord");
        pc.press(RCTRL).press(0x43).release(0x43).release(RCTRL);
        assert_eq!(pc.tell(), [], "Ctrl+C is Ctrl+C");
        pc.press(RCTRL);
        assert_eq!(pc.keys.pointer(pc.t), None);
        pc.release(RCTRL);
        assert_eq!(pc.tell(), [], "Ctrl+click is Ctrl+click");
    }

    #[test]
    fn one_modifier_alone_can_talk_and_stays_a_modifier() {
        let mut pc = Pc::new(chords("ralt", "", ""));
        pc.press(RALT).after(900).release(RALT);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        assert!(pc.apps.contains(&(0xE8, true)), "no menu bar");
        // Alt+Tab, and the left Alt is no talk key.
        pc.after(500)
            .press(RALT)
            .after(60)
            .press(0x09)
            .release(0x09)
            .release(RALT);
        assert_eq!(pc.tell(), [TalkDown, TalkCancel]);
        pc.press(LALT).after(900).release(LALT);
        assert_eq!(pc.tell(), []);
        assert_eq!(pc.taken_over, 2, "Tab and the left Alt");
        // Alt+click soon, and a click late in a sentence.
        pc.press(RALT).after(200);
        assert_eq!(pc.keys.pointer(pc.t), Some(TalkCancel));
        pc.release(RALT).after(500).press(RALT).after(2000);
        assert_eq!(pc.keys.pointer(pc.t), None);
        pc.release(RALT);
        assert_eq!(pc.tell(), [TalkDown, TalkDown, TalkUp]);
    }

    #[test]
    fn pointing_while_ctrl_and_win_are_held_is_part_of_talking() {
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.press(LCTRL).press(LWIN).after(300);
        assert_eq!(pc.keys.pointer(pc.t), None);
        pc.after(300).release(LCTRL).release(LWIN);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
    }

    #[test]
    fn a_key_that_was_down_before_counts_after_it_was_let_go() {
        let mut pc = Pc::with_down(chords("f8", "", ""), &[F8]);
        for _ in 0..60 {
            pc.after(33).press(F8);
        }
        pc.release(F8);
        assert_eq!(pc.tell(), []);
        assert!(pc.down.is_empty(), "its release reaches Windows, as its press did");
        pc.press(F8).after(300).release(F8);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        // A modifier that was down is down: the rest of the chord completes it.
        let mut pc = Pc::with_down(chords("ctrl+win", "", ""), &[LCTRL]);
        pc.press(LCTRL).press(LWIN).after(300).release(LCTRL).release(LWIN);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        // A release nobody saw the press of says nothing.
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.release(LWIN).release(LCTRL).release(F8);
        assert_eq!(pc.tell(), []);
    }

    #[test]
    fn a_release_the_hook_missed_ends_the_talk() {
        // The focus went to a window running as administrator, where both went up.
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.press(LCTRL).press(LWIN).after(700);
        assert_eq!(pc.watch(false), []);
        pc.down.clear();
        assert_eq!(pc.watch(false), [TalkUp]);
        assert!(!pc.keys.talking());
        // Only one went up: the chord is not held either.
        pc.press(LCTRL).press(LWIN).after(700);
        pc.down.retain(|k| *k != LWIN);
        assert_eq!(pc.watch(false), [TalkUp]);
        pc.release(LCTRL);
        // Win went up on the lock screen: Ctrl alone is not ctrl+win for ever.
        pc.tell();
        pc.press(LWIN).press(0x4C);
        pc.down.clear();
        pc.after(60_000).press(LCTRL).after(50).press(0x43);
        assert_eq!(pc.tell(), []);
    }

    #[test]
    fn a_taken_key_is_trusted_only_while_the_hook_sees_everything() {
        // Windows believes F8 is up the whole time: that says nothing.
        let mut pc = Pc::new(chords("f8", "", ""));
        pc.press(F8).after(700);
        assert!(pc.down.is_empty());
        assert_eq!(pc.watch(false), []);
        assert_eq!(pc.watch(true), [TalkUp]);
        // Still held: its repeats are no new press and still reach no app.
        pc.tell();
        pc.after(100).press(F8).after(500).press(F8);
        assert_eq!(pc.tell(), []);
        // Let go and pressed again where the hook is blind: that press went to
        // Windows, so this release does too.
        pc.windows(F8, true);
        pc.release(F8);
        assert!(pc.down.is_empty());
        pc.apps.clear();
        pc.after(100).press(F8).after(400).watch(true);
        pc.tell();
        // It went up unseen; much later it is pressed again.
        pc.after(5000).press(F8).after(300).release(F8);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        assert!(pc.apps.is_empty());
        // Blind, with a chord Windows knows about: Windows is right.
        let mut pc = Pc::new(chords("ctrl+win", "", ""));
        pc.press(LCTRL).press(LWIN).after(700);
        assert_eq!(pc.watch(true), []);
    }

    #[test]
    fn new_settings_take_over_at_any_time() {
        let mut pc = Pc::new(chords("f8", "", ""));
        pc.press(F8);
        assert_eq!(
            pc.keys.set(chords("f8", "", ""), 0.1, &|_| false),
            None,
            "the same ones change nothing"
        );
        assert_eq!(
            pc.keys.set(chords("f8", "f7", ""), 0.1, &|_| false),
            None,
            "nor does another open key"
        );
        assert!(pc.keys.talking());
        assert_eq!(
            pc.keys.set(chords("ctrl+win", "", ""), 0.2, &|_| false),
            Some(TalkCancel)
        );
        // F8 was kept from the apps: so is its release.
        pc.after(500).press(F8).release(F8);
        assert!(pc.apps.is_empty());
        pc.tell();
        pc.press(F8)
            .release(F8)
            .press(LCTRL)
            .press(LWIN)
            .after(300)
            .release(LWIN)
            .release(LCTRL);
        assert_eq!(pc.tell(), [TalkDown, TalkUp]);
        assert_eq!(pc.apps[0], (F8, true), "F8 is the apps' key again");
        // No keys at all: everything goes through and everything counts.
        pc.keys.set(Chords::default(), pc.t, &|_| false);
        pc.taken_over = 0;
        pc.press(LCTRL).press(LWIN).release(LWIN).release(LCTRL);
        assert_eq!((pc.tell(), pc.taken_over), (vec![], 2));
    }

    #[test]
    fn the_agents_own_keys_mean_nothing() {
        let mut keys = Keys::default();
        keys.set(chords("f8", "", ""), 0.0, &|_| false);
        assert_eq!(keys.feed(F8, true, 0.0, true, &|_| false), Verdict::default());
        assert_eq!(keys.feed(F8, false, 0.1, true, &|_| true), Verdict::default());
        assert!(!keys.talking());
        // A modifier sent without a side is the left one.
        keys.set(chords("lctrl+win", "", ""), 0.2, &|_| false);
        keys.feed(0x11, true, 0.3, false, &|_| true);
        assert_eq!(keys.feed(LWIN, true, 0.4, false, &|_| true).actions, [TalkDown]);
    }

    const SETTINGS: [(&str, &str, &str); 5] = [
        ("ctrl+win", "ctrl+alt+space", ""),
        ("ctrl+win", "ctrl+win+space", "f9"),
        ("rctrl", "ctrl+alt", "ctrl+alt+space"),
        ("f8", "ctrl+f8", "capslock"),
        ("ctrl+alt+space", "alt+win", "ralt"),
    ];
    const KEYBOARD: [u32; 12] = [LCTRL, RCTRL, LALT, RALT, LSHIFT, LWIN, RWIN, SPACE, F8, F9, CAPS, RIGHT];

    /// The same numbers below `n` for the same seed, every time.
    fn random(seed: u64) -> impl FnMut(usize) -> usize {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        move |n| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        }
    }

    /// Any mash of the keyboard: no key stays down, the Start menu stays shut
    /// after a chord, and every talk ends exactly once.
    #[test]
    fn mashing_the_keyboard_never_breaks_it() {
        for (talk, open, stop) in SETTINGS {
            for seed in 1..400u64 {
                let mut pc = Pc::new(chords(talk, open, stop));
                let mut held: Vec<u32> = vec![];
                let mut next = random(seed);
                for step in 0..60 {
                    pc.after([5, 40, 120, 400, 2000][next(5)]);
                    let vk = KEYBOARD[next(KEYBOARD.len())];
                    // Everything is let go at the end.
                    if step > 45 || held.len() > 4 || held.contains(&vk) {
                        if let Some(vk) = held.pop() {
                            pc.release(vk);
                        }
                    } else {
                        held.push(vk);
                        pc.press(vk);
                    }
                    if next(4) == 0
                        && let Some(vk) = held.last()
                    {
                        pc.after(30).press(*vk);
                    }
                    let watched = pc.watch(false);
                    assert_eq!(watched, [], "{talk} seed {seed}: the hook saw everything");
                }
                for vk in std::mem::take(&mut held) {
                    pc.release(vk);
                }
                assert!(pc.down.is_empty(), "{talk} seed {seed}: {:?} stay down", pc.down);
                assert!(pc.keys.down.is_empty() && !pc.keys.talking() && pc.keys.waiting.is_none());
                let mut talking = false;
                for a in &pc.actions {
                    match a {
                        TalkDown => assert!(!std::mem::replace(&mut talking, true)),
                        TalkUp | TalkTap | TalkCancel => assert!(std::mem::replace(&mut talking, false)),
                        Open | Stop => {}
                    }
                }
                assert!(!talking, "{talk} seed {seed}: a talk never ended");
            }
        }
    }

    /// The same with stretches the hook never sees (another program runs as
    /// administrator, the screen is locked): the watch ends every talk whose
    /// keys are up, and the next press of the chord works at once.
    #[test]
    fn missed_releases_never_keep_the_microphone_open() {
        for (talk, open, stop) in SETTINGS {
            for seed in 1..400u64 {
                let mut pc = Pc::new(chords(talk, open, stop));
                let mut held: Vec<u32> = vec![];
                let mut next = random(seed);
                for _ in 0..40 {
                    let deaf = next(3) == 0;
                    for _ in 0..next(6) {
                        pc.after([5, 40, 400][next(3)]);
                        let vk = KEYBOARD[next(KEYBOARD.len())];
                        let up = held.iter().position(|k| *k == vk).map(|i| held.remove(i)).is_some();
                        if !up {
                            held.push(vk);
                        }
                        if deaf {
                            pc.windows(vk, !up);
                        } else {
                            pc.event(vk, !up);
                        }
                    }
                    pc.watch(deaf);
                    let chord = pc.keys.chords.talk.unwrap();
                    let really = chord.parts().all(|codes| codes.iter().any(|vk| held.contains(vk)));
                    assert!(
                        really || !pc.keys.talking(),
                        "{talk} seed {seed}: it talks with the keys up"
                    );
                }
                for vk in std::mem::take(&mut held) {
                    pc.down.retain(|k| *k != vk);
                }
                pc.watch(true);
                assert!(!pc.keys.talking());
                pc.after(3000).tell();
                let codes: Vec<u32> = pc.keys.chords.talk.unwrap().parts().map(|c| c[0]).collect();
                for vk in &codes {
                    pc.press(*vk);
                }
                assert_eq!(pc.tell().last(), Some(&TalkDown), "{talk} seed {seed}");
                pc.after(900);
                for vk in &codes {
                    pc.release(*vk);
                }
                assert_eq!(pc.tell(), [TalkUp], "{talk} seed {seed}");
                assert!(pc.down.is_empty());
            }
        }
    }
}
