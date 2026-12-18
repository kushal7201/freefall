//! What a `system ...` line comes down to, pure: the level to set, the window
//! it is for, the rectangle that window gets, the words shown to the user.
//! `win::system` reads the raw values, makes the one call and checks it.

use freefall_client_core::lines::{Level, WindowMove};

use crate::winlist::{self, RawWindow};

/// Sound of the output device: percent points and the mute switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loudness {
    pub percent: u8,
    pub muted: bool,
}

/// IAudioEndpointVolume's 0.0 to 1.0 as percent points.
pub fn percent(scalar: f32) -> u8 {
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u8
}

fn step(now: u8, level: Level) -> u8 {
    match level {
        Level::Up(n) => now.saturating_add(n).min(100),
        Level::Down(n) => now.saturating_sub(n),
        Level::Set(n) => n.min(100),
    }
}

/// The sound after a volume line. Asking for more, or for a level, means
/// wanting to hear it: both unmute. Turning down leaves mute as it is.
pub fn volume(now: Loudness, level: Level) -> Loudness {
    let heard = match level {
        Level::Up(_) => true,
        Level::Set(n) => n > 0,
        Level::Down(_) => false,
    };
    Loudness {
        percent: step(now.percent, level),
        muted: now.muted && !heard,
    }
}

pub fn volume_text(l: Loudness) -> String {
    match l.muted {
        true => format!("Volume {} %, still muted", l.percent),
        false => format!("Volume {} %", l.percent),
    }
}

/// The brightness to set. A screen has only some steps (`steps`, from
/// WmiMonitorBrightness.Level; empty: any): the nearest one is taken, and up
/// or down moves at least one step, so a small change is never lost.
pub fn brightness(now: u8, steps: &[u8], level: Level) -> u8 {
    let want = step(now, level);
    let nearest = |of: &mut dyn Iterator<Item = u8>| of.min_by_key(|s| s.abs_diff(want));
    let beyond = match level {
        Level::Up(n) if n > 0 => nearest(&mut steps.iter().copied().filter(|s| *s > now)),
        Level::Down(n) if n > 0 => nearest(&mut steps.iter().copied().filter(|s| *s < now)),
        _ => nearest(&mut steps.iter().copied()),
    };
    match beyond {
        Some(s) => s,
        None if steps.is_empty() => want,
        None => now, // already at the end of the scale
    }
}

/// GetSystemPowerStatus, with its "unknown" values taken out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Battery {
    /// None: no battery, or one that does not say.
    pub percent: Option<u8>,
    pub present: bool,
    pub charging: bool,
    pub plugged: bool,
    /// Time left on battery, when Windows has an estimate.
    pub seconds: Option<u32>,
}

impl Battery {
    /// The raw bytes of SYSTEM_POWER_STATUS.
    pub fn read(ac: u8, flag: u8, percent: u8, seconds: u32) -> Battery {
        const NO_BATTERY: u8 = 128;
        const CHARGING: u8 = 8;
        const UNKNOWN: u8 = 255;
        Battery {
            percent: (percent <= 100).then_some(percent),
            present: flag != UNKNOWN && flag & NO_BATTERY == 0,
            charging: flag != UNKNOWN && flag & CHARGING != 0,
            plugged: ac == 1,
            seconds: (seconds != u32::MAX).then_some(seconds),
        }
    }
}

/// "82 %, charging", "82 %, about 2 h 10 min left".
pub fn battery_text(b: Battery) -> String {
    if !b.present {
        return "This computer has no battery".into();
    }
    let Some(percent) = b.percent else {
        return "The battery does not say how full it is".into();
    };
    let how = match (b.charging, b.plugged, b.seconds) {
        (true, ..) => "charging".to_string(),
        (false, true, _) if percent >= 95 => "plugged in".into(),
        (false, true, _) => "plugged in, not charging".into(),
        (false, false, Some(s)) => time_left(s),
        (false, false, None) => "on battery".into(),
    };
    format!("{percent} %, {how}")
}

/// Rounded to five minutes: Windows' estimate is no better than that.
fn time_left(seconds: u32) -> String {
    let minutes = (seconds as u64 + 150) / 300 * 5;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "a few minutes left".into(),
        (0, m) => format!("about {m} min left"),
        (h, 0) => format!("about {h} h left"),
        (h, m) => format!("about {h} h {m} min left"),
    }
}

/// `[left, top, right, bottom]` in physical pixels.
pub type Edges = [i32; 4];

/// The left or right half of a monitor's work area.
pub fn half(work: Edges, right: bool) -> Edges {
    let [l, t, r, b] = work;
    let middle = l + (r - l) / 2;
    if right { [middle, t, r, b] } else { [l, t, middle, b] }
}

/// The rectangle SetWindowPos needs so that what one sees of the window fills
/// `want`. Windows 10 and 11 draw a resizable window smaller than its
/// rectangle: `outer` is GetWindowRect, `seen` is DWMWA_EXTENDED_FRAME_BOUNDS,
/// and the difference is an invisible border to grab it by.
pub fn around(want: Edges, outer: Edges, seen: Edges) -> Edges {
    std::array::from_fn(|i| want[i] + outer[i] - seen[i])
}

/// How far to move a window that stayed wider than its half (it has a
/// smallest size), so that it ends at the edge it was sent to and not beyond.
pub fn overhang(want: Edges, seen: Edges, right: bool) -> i32 {
    if right { want[2] - seen[2] } else { want[0] - seen[0] }
}

/// A window people switch to: shown, on this desktop, not a palette, and not
/// the desktop or taskbar. A minimized one counts.
fn usable(w: &RawWindow) -> bool {
    w.visible && !w.cloaked && !w.tool && !winlist::is_shell_window(&w.class) && has_size(w)
}

fn has_size(w: &RawWindow) -> bool {
    w.iconic || (w.bounds[2] > w.bounds[0] && w.bounds[3] > w.bounds[1])
}

/// What only a live window tells, by its handle.
pub struct Look<'a> {
    /// It is maximized.
    pub zoomed: &'a dyn Fn(isize) -> bool,
    /// It has a title bar or a border to size it by: a window people arrange.
    /// Apps also float badges and tips above those, without one.
    pub framed: &'a dyn Fn(isize) -> bool,
    /// The main window of a dialog, else the window itself.
    pub belongs: &'a dyn Fn(isize) -> isize,
}

/// The window an action is for, from the windows topmost first. `target` is
/// the process of the app worked in; without one it is the topmost window
/// that is not Freefall's (`own`): the one in front, except while the user
/// types to Freefall itself. A window without a frame is meant only when
/// there is no other.
///
/// A window on screen comes before a minimized one, but "restore" with
/// nothing to undo on screen brings back the window minimized last, which
/// Windows keeps lowest.
pub fn pick(windows: &[RawWindow], target: Option<u32>, own: &[u32], how: WindowMove, look: &Look) -> Option<isize> {
    let choose = |framed: bool| {
        let mine = |w: &&RawWindow| {
            let pid = winlist::owner(w).0;
            usable(w) && !own.contains(&pid) && target.is_none_or(|t| t == pid) && (look.framed)(w.hwnd) == framed
        };
        let shown = windows.iter().filter(mine).find(|w| !w.iconic);
        let hidden = windows.iter().rfind(|w| w.iconic && mine(w));
        match how {
            WindowMove::Restore if shown.is_none_or(|w| !(look.zoomed)(w.hwnd)) => hidden.or(shown),
            WindowMove::Maximize | WindowMove::Left | WindowMove::Right | WindowMove::Screenshot => shown.or(hidden),
            // A window nobody sees is closed only when its app was named.
            WindowMove::Close => shown.or(hidden.filter(|_| target.is_some())),
            WindowMove::Restore | WindowMove::Minimize | WindowMove::Next => shown,
        }
    };
    choose(true).or_else(|| choose(false)).map(|w| w.hwnd)
}

/// The window behind `front`, as Alt+Tab orders them: the next one down that
/// is not minimized. A dialog and its window count as one.
pub fn behind(windows: &[RawWindow], front: isize, own: &[u32], look: &Look) -> Option<isize> {
    let same = (look.belongs)(front);
    windows
        .iter()
        .skip_while(|w| w.hwnd != front)
        .skip(1)
        .filter(|w| usable(w) && !w.iconic && (look.framed)(w.hwnd) && !own.contains(&winlist::owner(w).0))
        .find(|w| (look.belongs)(w.hwnd) != same)
        .map(|w| w.hwnd)
}

/// A moment on the user's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

/// "Freefall 2026-12-19 00.31.07.png"; the second one of the same moment gets
/// " (2)". No colons: a file name cannot have them.
pub fn screenshot_name(at: Moment, nth: u32) -> String {
    let Moment {
        year,
        month,
        day,
        hour,
        minute,
        second,
    } = at;
    let again = if nth > 1 { format!(" ({nth})") } else { String::new() };
    format!("Freefall {year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02}{again}.png")
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn loud(percent: u8, muted: bool) -> Loudness {
        Loudness { percent, muted }
    }

    #[test]
    fn volume_moves_within_the_scale_and_unmutes_when_raised() {
        assert_eq!(volume(loud(40, false), Level::Up(10)), loud(50, false));
        assert_eq!(volume(loud(95, true), Level::Up(10)), loud(100, false));
        assert_eq!(volume(loud(5, false), Level::Down(10)), loud(0, false));
        assert_eq!(
            volume(loud(50, true), Level::Down(10)),
            loud(40, true),
            "turning down is not unmuting"
        );
        assert_eq!(volume(loud(50, true), Level::Set(30)), loud(30, false));
        assert_eq!(volume(loud(50, true), Level::Set(0)), loud(0, true));
        assert_eq!(volume_text(loud(40, false)), "Volume 40 %");
        assert_eq!(volume_text(loud(40, true)), "Volume 40 %, still muted");
        assert_eq!(
            (percent(0.404), percent(0.996), percent(7.0), percent(-1.0)),
            (40, 100, 100, 0)
        );
    }

    #[test]
    fn brightness_takes_a_step_the_screen_has() {
        let tens: Vec<u8> = (0..=10).map(|i| i * 10).collect();
        assert_eq!(brightness(40, &tens, Level::Set(52)), 50);
        assert_eq!(brightness(40, &tens, Level::Up(5)), 50, "less than a step still moves");
        assert_eq!(brightness(40, &tens, Level::Down(5)), 30);
        assert_eq!(brightness(40, &tens, Level::Up(30)), 70);
        assert_eq!(brightness(100, &tens, Level::Up(10)), 100);
        assert_eq!(brightness(0, &tens, Level::Down(10)), 0);
        assert_eq!(brightness(40, &[], Level::Up(5)), 45, "a screen that names no steps");
        assert_eq!(brightness(43, &[0, 25, 50, 75, 100], Level::Set(100)), 100);
        assert_eq!(brightness(40, &tens, Level::Up(0)), 40);
    }

    #[test]
    fn the_battery_says_how_long() {
        let on_battery = |percent, seconds| Battery::read(0, 1, percent, seconds);
        assert_eq!(battery_text(on_battery(82, 7_800)), "82 %, about 2 h 10 min left");
        assert_eq!(battery_text(on_battery(82, 7_200)), "82 %, about 2 h left");
        assert_eq!(battery_text(on_battery(20, 2_090)), "20 %, about 35 min left");
        assert_eq!(battery_text(on_battery(3, 100)), "3 %, a few minutes left");
        assert_eq!(battery_text(on_battery(82, u32::MAX)), "82 %, on battery");
        assert_eq!(battery_text(Battery::read(1, 1 | 8, 82, u32::MAX)), "82 %, charging");
        assert_eq!(battery_text(Battery::read(1, 1, 100, u32::MAX)), "100 %, plugged in");
        assert_eq!(
            battery_text(Battery::read(1, 0, 60, u32::MAX)),
            "60 %, plugged in, not charging"
        );
        assert_eq!(
            battery_text(Battery::read(1, 128, 255, u32::MAX)),
            "This computer has no battery"
        );
        assert_eq!(
            battery_text(Battery::read(255, 255, 255, u32::MAX)),
            "This computer has no battery"
        );
        assert_eq!(
            battery_text(Battery::read(0, 1, 255, u32::MAX)),
            "The battery does not say how full it is"
        );
    }

    #[test]
    fn halves_fill_the_work_area_and_allow_for_the_invisible_border() {
        // 1366x768 with the taskbar at the bottom, and a second monitor to the left.
        assert_eq!(half([0, 0, 1366, 728], false), [0, 0, 683, 728]);
        assert_eq!(half([0, 0, 1366, 728], true), [683, 0, 1366, 728]);
        let (l, r) = (half([-1921, 0, 0, 1040], false), half([-1921, 0, 0, 1040], true));
        assert_eq!((l[2], l[0], r[2]), (r[0], -1921, 0), "an odd width leaves no gap");
        // A Windows 10 window: 7 invisible pixels left, right and below.
        let rect = around([0, 0, 683, 728], [93, 100, 707, 507], [100, 100, 700, 500]);
        assert_eq!(rect, [-7, 0, 690, 735]);
        assert_eq!(
            around([0, 0, 683, 728], [5, 5, 9, 9], [5, 5, 9, 9]),
            [0, 0, 683, 728],
            "no border"
        );
    }

    #[test]
    fn a_window_that_cannot_shrink_ends_at_its_edge() {
        let want = half([0, 0, 1366, 728], true);
        assert_eq!(
            overhang(want, [683, 0, 1483, 728], true),
            -117,
            "800 wide: moved back onto the screen"
        );
        assert_eq!(overhang(want, [683, 0, 1366, 728], true), 0);
        assert_eq!(overhang(half([0, 0, 1366, 728], false), [0, 0, 800, 728], false), 0);
    }

    fn window(hwnd: isize, pid: u32) -> RawWindow {
        RawWindow {
            hwnd,
            pid,
            visible: true,
            bounds: [0, 0, 100, 100],
            ..Default::default()
        }
    }

    /// Ordinary windows: framed, not maximized, each its own.
    const PLAIN: Look = Look {
        zoomed: &|_| false,
        framed: &|_| true,
        belongs: &|h| h,
    };

    #[test]
    fn an_action_is_for_the_top_window_of_the_app() {
        let mut palette = window(1, 10);
        palette.tool = true;
        let mut taskbar = window(2, 20);
        taskbar.class = "Shell_TrayWnd".into();
        let mut minimized = window(6, 10);
        minimized.iconic = true;
        let list = [
            palette,
            taskbar,
            window(3, 99),
            window(4, 30),
            window(5, 10),
            minimized.clone(),
        ];
        use WindowMove::*;
        assert_eq!(
            pick(&list, Some(10), &[99], Maximize, &PLAIN),
            Some(5),
            "not its palette"
        );
        assert_eq!(
            pick(&list, None, &[99], Close, &PLAIN),
            Some(4),
            "behind Freefall's own"
        );
        assert_eq!(pick(&list, Some(20), &[], Close, &PLAIN), None, "never the taskbar");
        assert_eq!(pick(&list, Some(77), &[], Close, &PLAIN), None);
        // A badge without a frame floats above the window: only meant when it is all there is.
        let badge = Look {
            framed: &|h| h != 5,
            ..PLAIN
        };
        let app = [window(5, 10), window(8, 10)];
        assert_eq!(pick(&app, Some(10), &[], Left, &badge), Some(8));
        assert_eq!(pick(&app[..1], Some(10), &[], Left, &badge), Some(5));
        // Restore: undo what is on screen first, else bring back what was minimized last.
        let maximized = Look {
            zoomed: &|h| h == 5,
            ..PLAIN
        };
        assert_eq!(pick(&list, Some(10), &[], Restore, &maximized), Some(5));
        assert_eq!(pick(&list, Some(10), &[], Restore, &PLAIN), Some(6));
        let mut older = window(7, 10);
        older.iconic = true;
        assert_eq!(
            pick(&[older, minimized.clone()], Some(10), &[], Restore, &PLAIN),
            Some(6)
        );
        let only = [minimized];
        assert_eq!(pick(&only, Some(10), &[], Left, &PLAIN), Some(6));
        assert_eq!(pick(&only, Some(10), &[], Minimize, &PLAIN), None, "it already is");
        assert_eq!(pick(&only, Some(10), &[], Close, &PLAIN), Some(6));
        assert_eq!(pick(&only, None, &[], Close, &PLAIN), None, "nothing in front to close");
    }

    #[test]
    fn the_window_behind_is_another_app_window_not_a_dialog_of_this_one() {
        let mut minimized = window(3, 40);
        minimized.iconic = true;
        let list = [window(1, 10), window(2, 99), minimized, window(4, 50)];
        assert_eq!(behind(&list, 1, &[99], &PLAIN), Some(4));
        assert_eq!(behind(&list, 4, &[99], &PLAIN), None);
        assert_eq!(
            behind(&list, 8, &[99], &PLAIN),
            None,
            "the front window closed meanwhile"
        );
        // 1 is a dialog of 4: the next one after both is meant.
        let dialog = Look {
            belongs: &|h| if h == 1 { 4 } else { h },
            ..PLAIN
        };
        let list = [window(1, 10), window(4, 10), window(5, 50)];
        assert_eq!(behind(&list, 1, &[], &dialog), Some(5));
    }

    #[test]
    fn screenshots_are_named_by_the_clock() {
        let at = Moment {
            year: 2026,
            month: 12,
            day: 19,
            hour: 0,
            minute: 31,
            second: 7,
        };
        assert_eq!(screenshot_name(at, 1), "Freefall 2026-12-19 00.31.07.png");
        assert_eq!(screenshot_name(at, 2), "Freefall 2026-12-19 00.31.07 (2).png");
    }
}
