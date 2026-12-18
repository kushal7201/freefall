//! Background mode for raw lines (click X Y, type, press): window messages
//! posted to the bound target only, pure. The user's pointer never moves and
//! nothing goes to another app: each message is posted to a window the real
//! backend has checked belongs to the target instance (the window under the
//! point for mouse messages, the target's focused window for keys).
//!
//! Element lines (press #N, type #N, focus #N) do not come here: they go
//! through UI Automation patterns ([`crate::uia`]), which is the preferred
//! path.
//!
//! Keys have a better way while the target is in front: real ones, which every
//! app takes (`win::input`). [`for_the_app`] lets only those through that the
//! app gets, not Windows or the window behind. Posted to an app in the back,
//! a shortcut needs the modifiers to look held: [`Msg::Held`] says which, and
//! the backend makes it so for that app alone.

use freefall_client_core::lines::Button;
use freefall_client_core::plan::PlannedEvent;

use crate::keys::{self, Vk};

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const MK_LBUTTON: usize = 0x0001;
pub const MK_RBUTTON: usize = 0x0002;
pub const MK_MBUTTON: usize = 0x0010;

/// One message to post. Mouse messages carry the global point; the backend
/// finds the window under it, checks its owner and converts to client
/// coordinates (wheel messages keep screen coordinates, as Windows does).
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Mouse {
        msg: u32,
        x: f64,
        y: f64,
        wparam: usize,
    },
    Wheel {
        msg: u32,
        x: f64,
        y: f64,
        delta: i16,
    },
    Key {
        msg: u32,
        vk: u16,
        alt: bool,
    },
    /// A punctuation key of a shortcut (ctrl+plus): the key depends on the
    /// target's keyboard layout.
    LayoutKey {
        msg: u32,
        c: char,
        alt: bool,
    },
    Char {
        unit: u16,
    },
    /// The modifiers held from here on, as virtual keys.
    Held {
        vks: Vec<u16>,
    },
    Sleep {
        ms: u64,
    },
}

fn button_msgs(b: Button) -> (u32, u32, usize) {
    match b {
        Button::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, MK_LBUTTON),
        Button::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, MK_RBUTTON),
        Button::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, MK_MBUTTON),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Shift,
    Control,
    Alt,
    /// The Windows key and fn: never an app's.
    System,
}

fn modifier(key: &str) -> Option<Modifier> {
    Some(match key.to_ascii_lowercase().as_str() {
        "shift" | "rightshift" => Modifier::Shift,
        "control" | "ctrl" | "rightcontrol" => Modifier::Control,
        "option" | "alt" | "rightoption" => Modifier::Alt,
        "cmd" | "win" | "rightcmd" | "fn" => Modifier::System,
        _ => return None,
    })
}

const TO_WINDOWS: &str = "bad_command: that shortcut goes to Windows, not to the app. Only Drive mode can press it";
const HELD: &str = "bad_command: only Drive mode can hold a key down";

/// Only keys and text: what real keys can do without moving the pointer.
pub fn only_keys(events: &[PlannedEvent]) -> bool {
    events.iter().all(|e| {
        matches!(
            e,
            PlannedEvent::KeyDown { .. }
                | PlannedEvent::KeyUp { .. }
                | PlannedEvent::Unicode { .. }
                | PlannedEvent::Sleep { .. }
        )
    })
}

/// Background keys are for one app. Refused: shortcuts that Windows takes for
/// itself (the Windows key, Alt+Tab, Ctrl+Esc, Ctrl+Alt+Del), because they act
/// on other windows, and a key left down, because the user would type with it.
pub fn for_the_app(events: &[PlannedEvent]) -> Result<(), String> {
    let mut down: Vec<String> = Vec::new();
    for e in events {
        match e {
            PlannedEvent::KeyDown { key } => {
                let key = key.to_ascii_lowercase();
                let held = |m| down.iter().any(|k| modifier(k) == Some(m));
                let (alt, control) = (held(Modifier::Alt), held(Modifier::Control));
                let taken = match key.as_str() {
                    _ if modifier(&key) == Some(Modifier::System) => true,
                    "tab" => alt,
                    "escape" | "esc" => alt || control,
                    "delete" | "backspace" | "forwarddelete" => alt && control,
                    _ => false,
                };
                if taken {
                    return Err(TO_WINDOWS.into());
                }
                down.push(key);
            }
            PlannedEvent::KeyUp { key } => {
                if let Some(i) = down.iter().position(|k| k.eq_ignore_ascii_case(key)) {
                    down.remove(i);
                }
            }
            _ => {}
        }
    }
    match down.is_empty() {
        true => Ok(()),
        false => Err(HELD.into()),
    }
}

/// The messages for planned events. Mouse events need a point first (every
/// planned click starts with a move).
pub fn messages(events: &[PlannedEvent]) -> Result<Vec<Msg>, String> {
    let mut out = Vec::new();
    let mut at: Option<(f64, f64)> = None;
    let mut buttons = 0usize;
    let mut held: Vec<(Modifier, u16)> = Vec::new();
    for e in events {
        match e {
            PlannedEvent::MouseMove { x, y } => at = Some((*x, *y)),
            PlannedEvent::MouseDown { button } | PlannedEvent::MouseUp { button } => {
                let (x, y) = at.ok_or("bad_command: no point for the click")?;
                let (down, up, mk) = button_msgs(*button);
                let msg = if matches!(e, PlannedEvent::MouseDown { .. }) {
                    buttons |= mk;
                    down
                } else {
                    buttons &= !mk;
                    up
                };
                out.push(Msg::Mouse {
                    msg,
                    x,
                    y,
                    wparam: buttons,
                });
            }
            PlannedEvent::Scroll { dx, dy } => {
                let (x, y) = at.ok_or("bad_command: no point for the scroll")?;
                // Same units and signs as drive mode's SendInput records (keys::records).
                let (Some(up), Some(left)) = (keys::wheel_units(*dy), keys::wheel_units(*dx)) else {
                    return Err("scroll distance exceeds the Windows wheel range".into());
                };
                // i16::MIN has no positive twin: refused like any distance out of range.
                let right = left
                    .checked_neg()
                    .ok_or("scroll distance exceeds the Windows wheel range")?;
                for (msg, delta) in [(WM_MOUSEWHEEL, up), (WM_MOUSEHWHEEL, right)] {
                    if delta != 0 {
                        out.push(Msg::Wheel { msg, x, y, delta });
                    }
                }
            }
            PlannedEvent::KeyDown { key } | PlannedEvent::KeyUp { key } => {
                let goes_down = matches!(e, PlannedEvent::KeyDown { .. });
                if let Some(m) = modifier(key) {
                    let vk = match keys::virtual_key(key)? {
                        Vk::Code(vk) if m != Modifier::System => vk,
                        _ => return Err(TO_WINDOWS.into()),
                    };
                    held.retain(|(_, k)| *k != vk);
                    if goes_down {
                        held.push((m, vk));
                    }
                    out.push(Msg::Held {
                        vks: held.iter().map(|(_, vk)| *vk).collect(),
                    });
                    continue;
                }
                let is_held = |m| held.iter().any(|(h, _)| *h == m);
                // With Alt alone Windows sends the "system" messages that
                // open menus; with Ctrl too, the usual ones.
                let alt = is_held(Modifier::Alt);
                let system = alt && !is_held(Modifier::Control);
                let msg = match (goes_down, system) {
                    (true, false) => WM_KEYDOWN,
                    (false, false) => WM_KEYUP,
                    (true, true) => WM_SYSKEYDOWN,
                    (false, true) => WM_SYSKEYUP,
                };
                let vk = match keys::virtual_key(key)? {
                    Vk::Code(vk) => vk,
                    Vk::NeedsLayout(c) if !held.is_empty() => {
                        out.push(Msg::LayoutKey { msg, c, alt });
                        continue;
                    }
                    Vk::NeedsLayout(c) => {
                        // A punctuation key in background: its character, typed.
                        if goes_down {
                            out.extend(
                                keys::utf16_units(&c.to_string())
                                    .into_iter()
                                    .map(|unit| Msg::Char { unit }),
                            );
                        }
                        continue;
                    }
                };
                out.push(Msg::Key { msg, vk, alt });
            }
            PlannedEvent::Unicode { text } => {
                for piece in keys::typed(text) {
                    match piece {
                        keys::Typed::Key(vk) => {
                            for msg in [WM_KEYDOWN, WM_KEYUP] {
                                out.push(Msg::Key { msg, vk, alt: false });
                            }
                        }
                        keys::Typed::Unit(unit) => out.push(Msg::Char { unit }),
                    }
                }
            }
            PlannedEvent::Sleep { ms } => out.push(Msg::Sleep { ms: *ms }),
        }
    }
    Ok(out)
}

/// lParam of a key message: repeat count 1, the scan code, whether Alt is
/// down, and for key up the previous-state and transition bits.
pub fn key_lparam(msg: u32, scan: u32, extended: bool, alt: bool) -> isize {
    let mut l = 1u32 | ((scan & 0xFF) << 16);
    if extended {
        l |= 1 << 24;
    }
    if alt {
        l |= 1 << 29;
    }
    if msg == WM_KEYUP || msg == WM_SYSKEYUP {
        l |= (1 << 30) | (1 << 31);
    }
    l as i32 as isize
}

/// The keyboard as an app in the back is to see it while `held` are down: 256
/// bytes, the high bit is "down". Nothing else of the keyboard is held for it,
/// and the toggles (Caps Lock) stay as they are.
pub fn key_state(now: &[u8; 256], held: &[u16]) -> [u8; 256] {
    const DOWN: u8 = 0x80;
    let mut state = *now;
    let sides = keys::MODIFIER_VKS.iter().copied();
    for vk in sides.chain([0x10, 0x11, 0x12]) {
        state[vk as usize] &= !DOWN;
    }
    for &vk in held {
        state[vk as usize] |= DOWN;
        // The key without its side, which most programs ask for.
        match vk {
            0xA0 | 0xA1 => state[0x10] |= DOWN,
            0xA2 | 0xA3 => state[0x11] |= DOWN,
            0xA4 | 0xA5 => state[0x12] |= DOWN,
            _ => {}
        }
    }
    state
}

/// lParam with a point: x in the low word, y in the high word, both signed.
pub fn point_lparam(x: i32, y: i32) -> isize {
    (((y as u16 as u32) << 16) | (x as u16 as u32)) as i32 as isize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_down_and_up_at_the_planned_point() {
        let ev = [
            PlannedEvent::MouseMove { x: 120.5, y: 40.5 },
            PlannedEvent::MouseDown { button: Button::Left },
            PlannedEvent::MouseUp { button: Button::Left },
        ];
        assert_eq!(
            messages(&ev).unwrap(),
            vec![
                Msg::Mouse {
                    msg: WM_LBUTTONDOWN,
                    x: 120.5,
                    y: 40.5,
                    wparam: MK_LBUTTON
                },
                Msg::Mouse {
                    msg: WM_LBUTTONUP,
                    x: 120.5,
                    y: 40.5,
                    wparam: 0
                },
            ]
        );
        assert!(
            messages(&[PlannedEvent::MouseDown { button: Button::Left }]).is_err(),
            "no point"
        );
    }

    #[test]
    fn text_is_chars_and_named_keys_are_key_messages() {
        let ev = [
            PlannedEvent::Unicode { text: "é😀".into() },
            PlannedEvent::KeyDown { key: "return".into() },
            PlannedEvent::KeyUp { key: "return".into() },
            PlannedEvent::KeyDown { key: ";".into() },
            PlannedEvent::KeyUp { key: ";".into() },
        ];
        let m = messages(&ev).unwrap();
        assert_eq!(m.len(), 3 + 2 + 1);
        assert_eq!(
            m[3],
            Msg::Key {
                msg: WM_KEYDOWN,
                vk: 0x0D,
                alt: false
            }
        );
        assert_eq!(m[5], Msg::Char { unit: ';' as u16 });
    }

    /// Every key down in order, then up in reverse, as `press` plans it.
    fn chord(keys: &[&str]) -> Vec<PlannedEvent> {
        let down = keys.iter().map(|k| PlannedEvent::KeyDown { key: k.to_string() });
        let up = keys.iter().rev().map(|k| PlannedEvent::KeyUp { key: k.to_string() });
        down.chain(up).collect()
    }

    #[test]
    fn a_shortcut_says_which_modifiers_look_held() {
        let held = |vks: &[u16]| Msg::Held { vks: vks.to_vec() };
        let key = |msg, vk, alt| Msg::Key { msg, vk, alt };
        assert_eq!(
            messages(&chord(&["control", "shift", "s"])).unwrap(),
            [
                held(&[0xA2]),
                held(&[0xA2, 0xA0]),
                key(WM_KEYDOWN, b'S' as u16, false),
                key(WM_KEYUP, b'S' as u16, false),
                held(&[0xA2]),
                held(&[]),
            ]
        );
        // Alt alone opens menus; with Ctrl it is an ordinary key.
        assert_eq!(
            messages(&chord(&["option", "f"])).unwrap()[1..3],
            [
                key(WM_SYSKEYDOWN, b'F' as u16, true),
                key(WM_SYSKEYUP, b'F' as u16, true)
            ]
        );
        assert_eq!(
            messages(&chord(&["control", "option", "f"])).unwrap()[2],
            key(WM_KEYDOWN, b'F' as u16, true)
        );
        // Ctrl and plus: which key that is depends on the layout.
        assert_eq!(
            messages(&chord(&["control", "="])).unwrap()[1],
            Msg::LayoutKey {
                msg: WM_KEYDOWN,
                c: '=',
                alt: false
            }
        );
    }

    #[test]
    fn keys_that_windows_takes_for_itself_are_no_background_keys() {
        for keys in [
            &["cmd"][..],
            &["cmd", "d"],
            &["option", "tab"],
            &["option", "shift", "tab"],
            &["option", "escape"],
            &["control", "escape"],
            &["control", "shift", "escape"],
            &["control", "option", "forwarddelete"],
            &["fn", "f5"],
        ] {
            assert_eq!(for_the_app(&chord(keys)), Err(TO_WINDOWS.into()), "{keys:?}");
        }
        for keys in [
            &["escape"][..],
            &["tab"],
            &["shift", "tab"],
            &["control", "tab"],
            &["control", "delete"],
            &["option", "f4"],
            &["control", "shift", "s"],
        ] {
            assert_eq!(for_the_app(&chord(keys)), Ok(()), "{keys:?}");
        }
        let hold = [PlannedEvent::KeyDown { key: "shift".into() }];
        assert_eq!(for_the_app(&hold), Err(HELD.into()));
        assert!(messages(&chord(&["win", "d"])).is_err(), "nor posted");
    }

    #[test]
    fn only_keys_and_text_can_be_real_input_in_background() {
        assert!(only_keys(&chord(&["control", "s"])));
        assert!(only_keys(&[PlannedEvent::Unicode { text: "a".into() }]));
        assert!(!only_keys(&[PlannedEvent::MouseMove { x: 1.0, y: 1.0 }]));
    }

    #[test]
    fn an_app_in_the_back_sees_only_the_modifiers_of_the_shortcut() {
        let mut now = [0u8; 256];
        now[0x14] = 1; // Caps Lock is on
        now[0xA4] = 0x81; // the user holds Alt
        now[0x12] = 0x80;
        let state = key_state(&now, &[0xA2, 0xA1]);
        assert_eq!(
            (state[0x11], state[0xA2], state[0x10], state[0xA1]),
            (0x80, 0x80, 0x80, 0x80)
        );
        assert_eq!((state[0x12], state[0xA4], state[0xA3], state[0x14]), (0, 1, 0, 1));
        assert_eq!(key_state(&now, &[])[0x11], 0);
    }

    #[test]
    fn wheel_deltas_match_drive_mode() {
        let ev = [
            PlannedEvent::MouseMove { x: 1.0, y: 2.0 },
            PlannedEvent::Scroll { dx: -1, dy: -2 },
        ];
        // Lines, positive up and left: 2 lines down, 1 line right.
        assert_eq!(
            messages(&ev).unwrap(),
            vec![
                Msg::Wheel {
                    msg: WM_MOUSEWHEEL,
                    x: 1.0,
                    y: 2.0,
                    delta: -80
                },
                Msg::Wheel {
                    msg: WM_MOUSEHWHEEL,
                    x: 1.0,
                    y: 2.0,
                    delta: 40
                },
            ]
        );
        // The same numbers drive mode sends through SendInput.
        let drive = keys::records(&ev, [0, 0, 100, 100]).unwrap();
        assert_eq!(
            drive[1],
            keys::Record::Mouse {
                dx: 0,
                dy: 0,
                data: -80,
                flags: keys::MOUSEEVENTF_WHEEL
            }
        );
        assert_eq!(
            drive[2],
            keys::Record::Mouse {
                dx: 0,
                dy: 0,
                data: 40,
                flags: keys::MOUSEEVENTF_HWHEEL
            }
        );
    }

    #[test]
    fn lparams_pack_like_win32() {
        assert_eq!(point_lparam(10, 20), 0x0014_000A);
        assert_eq!(point_lparam(-1, 0), 0x0000_FFFF);
        assert_eq!(key_lparam(WM_KEYDOWN, 0x1C, false, false), 0x001C_0001);
        assert_eq!(key_lparam(WM_KEYUP, 0x1C, false, false) as u32, 0xC01C_0001);
        assert_eq!(key_lparam(WM_SYSKEYDOWN, 0x21, false, true), 0x2021_0001);
        assert_eq!(key_lparam(WM_SYSKEYUP, 0x21, false, true) as u32, 0xE021_0001);
    }

    #[test]
    fn unicode_newlines_and_tabs_emit_key_messages() {
        let got = messages(&[PlannedEvent::Unicode {
            text: "a\r\nb\tc".into(),
        }])
        .unwrap();
        let key = |msg, vk| Msg::Key { msg, vk, alt: false };
        assert_eq!(
            got,
            vec![
                Msg::Char { unit: b'a' as u16 },
                key(WM_KEYDOWN, keys::VK_RETURN),
                key(WM_KEYUP, keys::VK_RETURN),
                Msg::Char { unit: b'b' as u16 },
                key(WM_KEYDOWN, keys::VK_TAB),
                key(WM_KEYUP, keys::VK_TAB),
                Msg::Char { unit: b'c' as u16 },
            ]
        );
    }
}
