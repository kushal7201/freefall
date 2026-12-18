//! Low-level keyboard and mouse hook data to the core's user events, pure.
//! The real monitor (`win::monitor`) installs WH_KEYBOARD_LL and WH_MOUSE_LL
//! on a thread of its own and feeds these to the session: Esc twice stops
//! everything, other user input while the agent works takes over. Every event
//! goes on to the apps (CallNextHookEx), with one exception: the key of a
//! Freefall chord that is not a modifier (`hotkey::Keys` decides).
//!
//! The agent's own SendInput records carry `EVENT_TAG` in dwExtraInfo, so the
//! arbiter ignores them. Input injected by any other program has another tag
//! and counts as the user's, which is the safe side. Background mode posts
//! window messages that never pass through these hooks.

use freefall_client_core::safety::{UserEvent, UserEventKind};

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_XBUTTONDOWN: u32 = 0x020B;
pub const WM_XBUTTONUP: u32 = 0x020C;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const VK_ESCAPE: u32 = 0x1B;

/// On a keyboard layout with AltGr, Windows adds a left Ctrl to every right
/// Alt. Nobody pressed it, and this scan code gives it away: without this,
/// AltGr+Space would be Ctrl+Alt+Space.
const SCAN_ALTGR_CTRL: u32 = 0x21D;

/// The left Ctrl that comes with AltGr. The right Alt after it counts.
pub fn altgr_shadow(scan: u32) -> bool {
    scan == SCAN_ALTGR_CTRL
}

/// When a key event happened, on a clock that reads `now` at tick `tick_now`.
/// On a busy computer the hook is called late, and a tap must not turn into a
/// held key by that. A tick that makes no sense was made up by a program.
pub fn happened(now: f64, tick_now: u32, tick: u32) -> f64 {
    match tick_now.wrapping_sub(tick) {
        late @ 0..=2_000 => now - late as f64 / 1_000.0,
        _ => now,
    }
}

/// How much newer the last input of the session is than the last event the
/// hooks saw, in ms. Ticks start again at 0 after 49 days.
pub fn unseen_ms(last_input: u32, last_seen: u32) -> u32 {
    (last_input.wrapping_sub(last_seen) as i32).max(0) as u32
}

/// Windows takes a low-level hook away when it was slow, and tells nobody.
/// The sign is input the hooks did not see. A window running as administrator
/// looks the same (its input is never shown to them), so the hooks are put in
/// again at most every 10 s, and less often while that does not help.
#[derive(Debug, Default)]
pub struct Health {
    tries: u32,
    next: f64,
}

impl Health {
    /// Input this much newer than the last event seen was not shown to them.
    const UNSEEN_MS: u32 = 500;

    /// Ask every few seconds: put the hooks in again now?
    pub fn reinstall(&mut self, unseen_ms: u32, now: f64) -> bool {
        if unseen_ms < Self::UNSEEN_MS {
            self.tries = 0;
            return false;
        }
        if now < self.next {
            return false;
        }
        self.next = now + 10.0 * (1 << self.tries.min(5)) as f64;
        self.tries += 1;
        true
    }
}

/// What a GetMessageW return value means for a message loop: a message to
/// dispatch (non-zero), WM_QUIT (0), or an error (-1). Treating -1 as a
/// message, as `BOOL::as_bool` does, spins the loop forever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pumped {
    Message,
    Quit,
    Failed,
}

pub fn pumped(get_message: i32) -> Pumped {
    match get_message {
        0 => Pumped::Quit,
        -1 => Pumped::Failed,
        _ => Pumped::Message,
    }
}

/// When the hook thread dies, Esc twice can no longer be seen: the session
/// stops as if the user pressed it (fail-safe), and the run ends.
pub fn hooks_lost(t: f64) -> [UserEvent; 2] {
    let esc = |t| UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag: 0,
        t,
    };
    [esc(t), esc(t + 0.01)]
}

/// Input that stops a typed line in drive mode: a key or button press or a
/// scroll by the user, not the agent's own tagged input. Releases and plain
/// pointer moves do not count.
pub fn counts_as_user_input(e: &UserEvent) -> bool {
    e.tag != freefall_client_core::safety::EVENT_TAG
        && matches!(
            e.kind,
            UserEventKind::KeyDown { .. } | UserEventKind::MouseDown | UserEventKind::Scroll
        )
}

/// KBDLLHOOKSTRUCT fields to an event. `extra` is dwExtraInfo.
pub fn keyboard(wparam: u32, vk: u32, extra: usize, t: f64) -> Option<UserEvent> {
    let kind = match wparam {
        WM_KEYDOWN | WM_SYSKEYDOWN => UserEventKind::KeyDown {
            escape: vk == VK_ESCAPE,
        },
        WM_KEYUP | WM_SYSKEYUP => UserEventKind::KeyUp,
        _ => return None,
    };
    Some(UserEvent {
        kind,
        tag: extra as i64,
        t,
    })
}

/// MSLLHOOKSTRUCT fields to an event. `extra` is dwExtraInfo.
pub fn mouse(wparam: u32, extra: usize, t: f64) -> Option<UserEvent> {
    let kind = match wparam {
        WM_MOUSEMOVE => UserEventKind::MouseMove,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => UserEventKind::MouseDown,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => UserEventKind::MouseUp,
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => UserEventKind::Scroll,
        _ => return None,
    };
    Some(UserEvent {
        kind,
        tag: extra as i64,
        t,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::EXTRA_INFO;
    use freefall_client_core::safety::{Decision, InputArbiter};

    #[test]
    fn user_escape_twice_kills_and_agent_input_is_ignored() {
        let mut a = InputArbiter::new();
        let esc = |t| keyboard(WM_KEYDOWN, VK_ESCAPE, 0, t).unwrap();
        assert_eq!(a.observe(esc(0.0), true), Decision::Interrupt);
        assert_eq!(a.observe(esc(0.4), true), Decision::KillAll);
        // The agent's own Esc (tagged) never counts toward Esc twice.
        let mut a = InputArbiter::new();
        let ours = |t| keyboard(WM_KEYDOWN, VK_ESCAPE, EXTRA_INFO, t).unwrap();
        assert_eq!(a.observe(ours(0.0), true), Decision::Ignore);
        assert_eq!(a.observe(ours(0.1), true), Decision::Ignore);
        assert!(!a.kill.stopped());
    }

    #[test]
    fn a_failed_message_loop_stops_instead_of_spinning() {
        assert_eq!(pumped(1), Pumped::Message);
        assert_eq!(pumped(0), Pumped::Quit);
        assert_eq!(pumped(-1), Pumped::Failed, "-1 is an error, not a message");
        let mut a = InputArbiter::new();
        let d: Vec<Decision> = hooks_lost(5.0).into_iter().map(|e| a.observe(e, false)).collect();
        assert_eq!(d.last(), Some(&Decision::KillAll), "losing the hooks stops the session");
    }

    #[test]
    fn a_key_event_is_timed_when_it_happened() {
        assert_eq!(happened(50.0, 10_000, 10_000), 50.0);
        assert_eq!(happened(50.0, 10_000, 9_750), 49.75, "the hook was called late");
        assert_eq!(happened(50.0, 100, u32::MAX - 149), 49.75, "the ticks started again");
        assert_eq!(happened(50.0, 10_000, 0), 50.0);
        assert_eq!(happened(50.0, 10_000, 10_016), 50.0, "never in the future");
    }

    #[test]
    fn hooks_that_see_nothing_are_put_in_again_but_not_all_the_time() {
        assert_eq!(unseen_ms(5_000, 5_000), 0);
        assert_eq!(unseen_ms(5_000, 5_016), 0);
        assert_eq!(unseen_ms(5_700, 5_000), 700);
        assert_eq!(unseen_ms(400, u32::MAX - 99), 500);
        let mut h = Health::default();
        assert!(!h.reinstall(0, 0.0), "nothing was missed");
        assert!(h.reinstall(800, 2.0));
        // A window running as administrator for an hour: 2 s apart, few tries.
        let tries = (2..1800).filter(|i| h.reinstall(800, *i as f64 * 2.0)).count();
        assert!((10..=16).contains(&tries), "{tries}");
        // They see again: the next time it is tried at once, yet 10 s apart.
        assert!(!h.reinstall(0, 4_000.0));
        assert!(h.reinstall(800, 4_002.0));
        assert!(!h.reinstall(0, 4_004.0));
        assert!(!h.reinstall(800, 4_006.0));
        assert!(h.reinstall(800, 4_012.0));
    }

    /// The core names its keys by itself: the codes must be the ones the
    /// agent presses for the same names.
    #[test]
    fn a_shortcut_means_the_key_of_that_name() {
        use crate::keys::{Vk, virtual_key};
        use freefall_client_core::hotkey::{Chords, KeyAction, Keys};
        let names = "backspace tab return capslock space pageup pagedown end home left up right down \
                     forwarddelete help mute volumedown volumeup f1 f5 f12 b 0 9";
        for name in names.split_whitespace() {
            let Ok(Vk::Code(vk)) = virtual_key(name) else {
                panic!("{name}");
            };
            let (chords, problems) = Chords::read(&format!("ctrl+shift+{name}"), "", "");
            assert!(problems.is_empty(), "{problems:?}");
            let mut keys = Keys::default();
            keys.set(chords, 0.0, &|_| false);
            for modifier in ["control", "shift"] {
                let Ok(Vk::Code(m)) = virtual_key(modifier) else {
                    panic!("{modifier}");
                };
                assert!(keys.feed(m as u32, true, 0.0, false, &|_| true).actions.is_empty());
            }
            let v = keys.feed(vk as u32, true, 0.0, false, &|_| true);
            assert_eq!(v.actions, [KeyAction::TalkDown], "{name}");
            assert!(v.swallow, "{name}");
        }
        assert!(altgr_shadow(0x21D) && !altgr_shadow(0x1D));
    }

    #[test]
    fn user_clicks_take_over_and_unknown_messages_are_skipped() {
        let mut a = InputArbiter::new();
        assert_eq!(
            a.observe(mouse(WM_LBUTTONDOWN, 0, 1.0).unwrap(), true),
            Decision::Interrupt
        );
        assert_eq!(
            a.observe(mouse(WM_LBUTTONDOWN, EXTRA_INFO, 1.1).unwrap(), true),
            Decision::Ignore
        );
        assert_eq!(
            keyboard(WM_SYSKEYDOWN, 0x12, 0, 0.0).unwrap().kind,
            UserEventKind::KeyDown { escape: false }
        );
        assert_eq!(mouse(WM_MOUSEHWHEEL, 0, 0.0).unwrap().kind, UserEventKind::Scroll);
        assert!(mouse(0x0999, 0, 0.0).is_none());
        assert!(keyboard(0x0999, VK_ESCAPE, 0, 0.0).is_none());
    }

    #[test]
    fn only_the_users_presses_and_scrolls_stop_a_typed_line() {
        let user = |e: Option<UserEvent>| counts_as_user_input(&e.unwrap());
        assert!(user(keyboard(WM_KEYDOWN, VK_ESCAPE, 0, 0.0)));
        assert!(user(keyboard(WM_SYSKEYDOWN, 0x12, 0, 0.0)));
        assert!(user(mouse(WM_RBUTTONDOWN, 0, 0.0)));
        assert!(user(mouse(WM_MOUSEWHEEL, 0, 0.0)));
        // The agent's own typing is tagged and never stops itself.
        assert!(!user(keyboard(WM_KEYDOWN, 0x41, EXTRA_INFO, 0.0)));
        assert!(!user(mouse(WM_LBUTTONDOWN, EXTRA_INFO, 0.0)));
        // Releases and a bumped mouse do not count.
        assert!(!user(keyboard(WM_KEYUP, 0x10, 0, 0.0)));
        assert!(!user(mouse(WM_LBUTTONUP, 0, 0.0)));
        assert!(!user(mouse(WM_MOUSEMOVE, 0, 0.0)));
    }
}
