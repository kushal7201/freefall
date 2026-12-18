//! Reading a window's elements in a bounded time, pure over [`Source`]: the
//! real one asks UI Automation (`win::ax`), tests script one.
//!
//! Every element an app is asked for costs its user interface time, whatever
//! is asked about it: on a slow laptop about 0.3 ms in a browser and 3 ms in
//! File Explorer. One call for a whole window is the cheapest per element but
//! cannot be stopped, and a long web page has thousands of them. So:
//!
//! - level by level, and never into what is off screen;
//! - a container too small to hold much comes whole, in one call;
//! - a list much longer than the screen (a page of an article, a chat) is not
//!   asked for its children, which alone can take a second: it is followed
//!   from neighbour to neighbour, from where the last read found it;
//! - what only repeats its parent (the text in a button) is not asked for;
//! - when the time is over, what was read counts. The nearest levels come
//!   first, so a cut read misses details, not whole parts of the window.
//!
//! Nothing here asks for the value of a password field, nor for anything
//! under one.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::uia::{self, UiaElement, control};

/// The elements of all windows are read within this, the values of the text
/// fields shortly after.
pub const READ_MS: u64 = 550;
pub const VALUES_MS: u64 = 650;
/// Bounds that a normal app never reaches.
pub const MAX_NODES: usize = 3000;
const MAX_DEPTH: usize = 40;
/// A container that covers less than this part of what is visible is read
/// whole: in a page a row or a card, as a larger part can hold a whole chat;
/// in other apps, which have few elements but are slow to call, up to a tool
/// bar or a side pane.
const SMALL_PART_WEB: i64 = 32;
const SMALL_PART: i64 = 4;
/// A container this many times longer than what is visible is a long list.
const LONG: i64 = 4;
/// Neighbours out of sight in a row that end a list: hidden ones and ones
/// placed elsewhere sit between the others.
const MISSES: usize = 3;

/// `[x, y, width, height]` in screen pixels.
pub type Rect = [i64; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Under {
    Children,
    /// All levels, in one call.
    Everything,
    /// Only the children in sight, one at a time.
    Along,
}

/// One step along a list, from an element by its handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    First(usize),
    Last(usize),
    Next(usize),
    Previous(usize),
}

/// Why nothing came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// The element is gone; its neighbours are not.
    Element,
    /// The app did not answer in time: asking on would only add to it.
    App,
}

/// The calls a read makes. Elements come back with their screen rect and a
/// handle for the next call.
pub trait Source {
    /// `Children` or `Everything` under an element.
    fn under(&mut self, handle: usize, how: Under) -> Result<Vec<UiaElement>, Lost>;
    /// None at the end of the list.
    fn step(&mut self, step: Step) -> Result<Option<UiaElement>, Lost>;
    /// A child of `list` that an earlier read found in sight, as it is now.
    fn remembered(&mut self, list: usize) -> Option<UiaElement>;
    fn remember(&mut self, list: usize, child: usize);
    /// A text field's value. Never called for a password field.
    fn value(&mut self, handle: usize) -> Result<Option<String>, Lost>;
    /// Milliseconds since the whole read began.
    fn clock(&self) -> u64;
}

fn empty(r: Rect) -> bool {
    r[2] <= 0 || r[3] <= 0
}

fn touches(a: Rect, b: Rect) -> bool {
    !empty(a) && !empty(b) && a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// Pages drawn by a browser engine, in browsers and in Electron apps.
pub fn is_web(e: &UiaElement) -> bool {
    matches!(e.framework.as_str(), "Chrome" | "Gecko")
}

/// The element belongs in the read. A password field always does, its place
/// is blacked out. A plain container without a size can still hold visible
/// things; a control or a list row without one is scrolled out.
fn counts(e: &UiaElement, visible: Rect) -> bool {
    use control::*;
    if e.is_password {
        return true;
    }
    match empty(e.rect) {
        true => matches!(e.control_type, PANE | GROUP | CUSTOM | DOCUMENT | WINDOW),
        false => !e.is_offscreen && touches(e.rect, visible),
    }
}

/// Much longer than what can be seen of it.
fn is_long(e: &UiaElement, visible: Rect) -> bool {
    e.rect[3] > LONG * visible[3]
        || e.rect[2] > LONG * visible[2]
        || e.scroll
            .is_some_and(|(_, in_view)| in_view > 0.0 && in_view * (LONG as f64) < 100.0)
}

fn is_small(e: &UiaElement, visible: Rect) -> bool {
    let part = if is_web(e) { SMALL_PART_WEB } else { SMALL_PART };
    !empty(e.rect) && e.rect[2] * e.rect[3] * part <= visible[2] * visible[3]
}

/// What to ask for under an element, or None when nothing there adds to it.
pub fn under(e: &UiaElement, visible: Rect) -> Option<Under> {
    use control::*;
    if e.is_password {
        return None;
    }
    let small = is_small(e, visible);
    let named = !e.name.trim().is_empty();
    let says_it_all = match e.control_type {
        SCROLL_BAR | THUMB | SEPARATOR | PROGRESS_BAR => true,
        // Links sit inside the text in WPF and WinUI apps only.
        TEXT => !matches!(e.framework.as_str(), "WPF" | "XAML"),
        IMAGE => named,
        // A large one is a card with more in it, or an editor with links.
        BUTTON | CHECK_BOX | RADIO_BUTTON | HYPERLINK | SLIDER => named && small,
        EDIT => small,
        // The open list of a classic combo box is a window of its own. Under
        // the box Windows shows that window's neighbours too: every other
        // window of the desktop, this one among them.
        COMBO_BOX if e.is_open => matches!(e.framework.as_str(), "Win32" | "WinForm"),
        // A closed list of 200 countries; its value says which one is chosen.
        COMBO_BOX => small && is_web(e),
        _ => false,
    };
    match (says_it_all, small) {
        (true, _) => None,
        (false, _) if is_long(e, visible) => Some(Under::Along),
        (false, true) => Some(Under::Everything),
        (false, false) => Some(Under::Children),
    }
}

/// Which way from `r` to what is visible: None when it is there, or has no place.
fn way(r: Rect, visible: Rect) -> Option<fn(usize) -> Step> {
    if empty(r) {
        None
    } else if r[1] + r[3] <= visible[1] || r[0] + r[2] <= visible[0] {
        Some(Step::Next)
    } else if r[1] >= visible[1] + visible[3] || r[0] >= visible[0] + visible[2] {
        Some(Step::Previous)
    } else {
        None
    }
}

fn common(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [
        x,
        y,
        (a[0] + a[2]).min(b[0] + b[2]) - x,
        (a[1] + a[3]).min(b[1] + b[3]) - y,
    ]
}

/// The children of a long list that are in sight, in order, and whether the
/// time was enough. What was reached is remembered, so a page scrolled far
/// down is found within a few reads and from then on at once.
fn along(src: &mut dyn Source, list: &UiaElement, visible: Rect) -> Result<(Vec<UiaElement>, bool), Lost> {
    let visible = match common(list.rect, visible) {
        r if empty(r) => visible,
        r => r,
    };
    let far_down = match list.scroll {
        Some((down, _)) if list.rect[3] <= LONG * visible[3] => down > 50.0,
        _ => 2 * (visible[1] - list.rect[1]) > list.rect[3],
    };
    let start = match src.remembered(list.handle) {
        Some(e) => Some(e),
        None if far_down => src.step(Step::Last(list.handle))?,
        None => src.step(Step::First(list.handle))?,
    };
    let Some(mut at) = start else {
        return Ok((Vec::new(), true));
    };
    let mut going: fn(usize) -> Step = if far_down { Step::Previous } else { Step::Next };
    let mut turns = 0;
    while !counts(&at, visible) || empty(at.rect) {
        if let Some(to) = way(at.rect, visible)
            && to(0) != going(0)
        {
            going = to;
            turns += 1;
        }
        if turns > 1 || src.clock() >= READ_MS {
            break; // nothing in sight between two neighbours, or no time left
        }
        match src.step(going(at.handle))? {
            Some(next) => at = next,
            None => break,
        }
    }
    src.remember(list.handle, at.handle);
    let mut found = vec![at];
    let mut complete = src.clock() < READ_MS;
    for (to, forward) in [(Step::Previous as fn(usize) -> Step, false), (Step::Next, true)] {
        let mut from = match forward {
            true => found.last(),
            false => found.first(),
        }
        .map_or(list.handle, |e| e.handle);
        let mut misses = 0;
        while complete && misses <= MISSES {
            match src.step(to(from))? {
                None => break,
                Some(e) => {
                    from = e.handle;
                    let seen = counts(&e, visible);
                    misses = if seen { 0 } else { misses + 1 };
                    if seen {
                        found.insert(if forward { found.len() } else { 0 }, e);
                    }
                }
            }
            complete = src.clock() < READ_MS;
        }
    }
    Ok((found, complete))
}

/// Drops what is off screen from a subtree that came whole, and everything
/// under a password field.
fn prune(found: Vec<UiaElement>, visible: Rect) -> Vec<UiaElement> {
    found
        .into_iter()
        .filter(|e| counts(e, visible))
        .map(|mut e| {
            e.children = match e.is_password {
                true => Vec::new(),
                false => prune(e.children, visible),
            };
            e
        })
        .collect()
}

/// Apps show some elements in several places of their tree: while a list is
/// open, Windows' own apps have what is in it, and all that follows it on the
/// page, in the window, in a pop-up of the window, and in a pop-up window.
/// Keeps each once: in a dialog, whose text tells what an OK means, else where
/// it is met first, beginning with the lowest window.
pub fn once(roots: &mut [UiaElement]) {
    /// Alike in all that can be told apart on screen. None: never listed.
    fn key(e: &UiaElement) -> Option<u64> {
        if e.is_password || empty(e.rect) || matches!(uia::role(e.control_type), "group" | "window") {
            return None;
        }
        let mut h = DefaultHasher::new();
        (e.control_type, &e.name, &e.automation_id, &e.class_name, e.rect).hash(&mut h);
        Some(h.finish())
    }
    /// Counts the elements in order; `best`: for each key, whether it is in a
    /// dialog, and its number.
    fn choose(e: &UiaElement, in_dialog: bool, count: &mut usize, best: &mut HashMap<u64, (bool, usize)>) {
        *count += 1;
        if let Some(k) = key(e) {
            let here = (in_dialog, *count);
            let seen = best.entry(k).or_insert(here);
            if in_dialog && !seen.0 {
                *seen = here;
            }
        }
        let in_dialog = in_dialog || uia::is_dialog(e);
        e.children.iter().for_each(|c| choose(c, in_dialog, count, best));
    }
    /// Counts in the same order. What still holds something stays.
    fn keep(e: &mut UiaElement, count: &mut usize, best: &HashMap<u64, (bool, usize)>) -> bool {
        *count += 1;
        let here = *count;
        e.children.retain_mut(|c| keep(c, count, best));
        !e.children.is_empty() || key(e).is_none_or(|k| best[&k].1 == here)
    }
    let (mut count, mut best) = (0, HashMap::new());
    roots.iter().rev().for_each(|r| choose(r, false, &mut count, &mut best));
    count = 0;
    for r in roots.iter_mut().rev() {
        keep(r, &mut count, &best);
    }
}

fn size(found: &[UiaElement]) -> usize {
    found.iter().map(|e| 1 + size(&e.children)).sum()
}

/// An element met on the way down.
struct Met {
    e: UiaElement,
    parent: usize,
    depth: usize,
}

/// Read what is on screen under `root` (a window, as given), nearest level
/// first. `visible` is the part of the window that can be seen. The second
/// value is false when something was left out: the time was over, or the app
/// stopped answering.
pub fn read_window(src: &mut dyn Source, root: UiaElement, visible: Rect) -> (UiaElement, bool) {
    let mut met = vec![Met {
        e: root,
        parent: 0,
        depth: 0,
    }];
    let mut count = 1;
    let mut complete = true;
    let mut next = 0;
    while next < met.len() {
        let at = next;
        next += 1;
        let how = match at {
            0 => (!met[0].e.is_password).then_some(Under::Children),
            _ => under(&met[at].e, visible),
        };
        let Some(how) = how else { continue };
        if src.clock() >= READ_MS || count >= MAX_NODES {
            complete = false;
            break;
        }
        let depth = met[at].depth + 1;
        if depth > MAX_DEPTH {
            complete = false;
            continue;
        }
        let found = match how {
            Under::Along => along(src, &met[at].e, visible).map(|(found, whole)| {
                complete &= whole;
                found
            }),
            _ => src.under(met[at].e.handle, how),
        };
        match found {
            Ok(found) => {
                let found = prune(found, visible);
                count += size(&found);
                match how {
                    Under::Everything => met[at].e.children = found,
                    _ => met.extend(found.into_iter().map(|e| Met { e, parent: at, depth })),
                }
            }
            Err(Lost::Element) => {}
            Err(Lost::App) => {
                complete = false;
                break;
            }
        }
    }
    // Back into a tree from the last one met: by the time an element is moved
    // to its parent it has all its children. Those arrive last first.
    while met.len() > 1 {
        let m = met.pop().expect("more than one");
        met[m.parent].e.children.insert(0, m.e);
    }
    (met.pop().expect("the root").e, complete)
}

/// Fill in what the text fields hold, in reading order, until the time is
/// over. Fields a password field surrounds are never asked.
pub fn read_values(src: &mut dyn Source, roots: &mut [UiaElement]) {
    fn walk(src: &mut dyn Source, e: &mut UiaElement) -> Result<(), Lost> {
        if e.is_password {
            return Ok(()); // and nothing under it
        }
        if uia::reads_value(e.control_type, e.is_password, false) {
            if src.clock() >= VALUES_MS {
                return Err(Lost::App);
            }
            match src.value(e.handle) {
                Ok(v) => e.value = v.map(|v| uia::clip_value(&v)),
                Err(Lost::Element) => {}
                Err(Lost::App) => return Err(Lost::App),
            }
        }
        e.children.iter_mut().try_for_each(|c| walk(src, c))
    }
    for r in roots {
        if walk(src, r).is_err() {
            return;
        }
    }
}

/// Screen rects of the password fields in a read, each with `margin` pixels
/// around it: a browser rounds, and some fields draw their frame outside.
pub fn secrets(roots: &[UiaElement], margin: i64) -> Vec<Rect> {
    fn walk(e: &UiaElement, margin: i64, out: &mut Vec<Rect>) {
        if e.is_password {
            if !empty(e.rect) {
                out.push(padded(e.rect, margin));
            }
            return;
        }
        e.children.iter().for_each(|c| walk(c, margin, out));
    }
    let mut out = Vec::new();
    roots.iter().for_each(|r| walk(r, margin, &mut out));
    out
}

/// The first text in sight in a page that was read, by its handle.
pub fn first_text(page: &UiaElement) -> Option<usize> {
    page.children.iter().find_map(|e| {
        let text = e.control_type == control::TEXT && !empty(e.rect) && !e.name.trim().is_empty();
        if text { Some(e.handle) } else { first_text(e) }
    })
}

pub fn padded(r: Rect, margin: i64) -> Rect {
    [r[0] - margin, r[1] - margin, r[2] + 2 * margin, r[3] + 2 * margin]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = [0, 0, 1280, 720];

    /// An app as a script: what is under each handle, and what a call costs.
    #[derive(Default)]
    struct App {
        under: HashMap<usize, Vec<UiaElement>>,
        values: HashMap<usize, String>,
        call_ms: u64,
        now: u64,
        /// Handles asked for, and how.
        asked: Vec<(usize, Under)>,
        values_asked: Vec<usize>,
        hangs_at: Option<usize>,
        gone: Vec<usize>,
        steps: usize,
        remembered: HashMap<usize, usize>,
    }

    impl App {
        fn find(&self, handle: usize) -> Option<(&Vec<UiaElement>, usize)> {
            self.under
                .values()
                .find_map(|l| Some((l, l.iter().position(|e| e.handle == handle)?)))
        }
    }

    impl Source for App {
        fn step(&mut self, step: Step) -> Result<Option<UiaElement>, Lost> {
            self.steps += 1;
            self.now += self.call_ms;
            Ok(match step {
                Step::First(l) => self.under.get(&l).and_then(|l| l.first()).cloned(),
                Step::Last(l) => self.under.get(&l).and_then(|l| l.last()).cloned(),
                Step::Next(h) => self.find(h).and_then(|(l, i)| l.get(i + 1)).cloned(),
                Step::Previous(h) => self.find(h).and_then(|(l, i)| l.get(i.checked_sub(1)?)).cloned(),
            })
        }
        fn remembered(&mut self, list: usize) -> Option<UiaElement> {
            let child = *self.remembered.get(&list)?;
            self.find(child).map(|(l, i)| l[i].clone())
        }
        fn remember(&mut self, list: usize, child: usize) {
            self.remembered.insert(list, child);
        }
        fn under(&mut self, handle: usize, how: Under) -> Result<Vec<UiaElement>, Lost> {
            self.asked.push((handle, how));
            self.now += self.call_ms;
            if self.hangs_at == Some(handle) {
                return Err(Lost::App);
            }
            if self.gone.contains(&handle) {
                return Err(Lost::Element);
            }
            let mut found = self.under.get(&handle).cloned().unwrap_or_default();
            if how == Under::Everything {
                for e in &mut found {
                    e.children = self.all(e.handle);
                }
            }
            Ok(found)
        }
        fn value(&mut self, handle: usize) -> Result<Option<String>, Lost> {
            self.values_asked.push(handle);
            self.now += self.call_ms;
            Ok(self.values.get(&handle).cloned())
        }
        fn clock(&self) -> u64 {
            self.now
        }
    }

    impl App {
        fn all(&self, handle: usize) -> Vec<UiaElement> {
            let mut found = self.under.get(&handle).cloned().unwrap_or_default();
            for e in &mut found {
                e.children = self.all(e.handle);
            }
            found
        }
    }

    fn el(handle: usize, control_type: i32, name: &str, rect: Rect) -> UiaElement {
        UiaElement {
            handle,
            control_type,
            name: name.into(),
            is_enabled: true,
            rect,
            ..Default::default()
        }
    }

    use control::PANE;

    fn names(e: &UiaElement) -> Vec<String> {
        let mut out = vec![e.name.clone()];
        out.extend(e.children.iter().flat_map(names));
        out
    }

    #[test]
    fn only_what_is_on_screen_is_entered_and_order_is_kept() {
        let mut page = el(1, control::DOCUMENT, "page", [0, 80, 1280, 9000]);
        page.framework = "Chrome".into();
        let mut app = App {
            under: HashMap::from([
                (0, vec![page]),
                (
                    1,
                    vec![
                        el(2, PANE, "top", [0, 80, 1280, 300]),
                        el(3, PANE, "middle", [0, 380, 1280, 300]),
                        el(4, PANE, "far below", [0, 4000, 1280, 300]),
                        el(5, PANE, "no size", [0, 0, 0, 0]),
                        el(6, control::LIST_ITEM, "no size either", [0, 0, 0, 0]),
                    ],
                ),
                (
                    2,
                    vec![
                        el(7, control::BUTTON, "Buy", [10, 90, 80, 30]),
                        el(8, control::TEXT, "Price", [10, 130, 80, 20]),
                    ],
                ),
                (3, vec![el(9, control::HYPERLINK, "More", [10, 400, 80, 20])]),
                (4, vec![el(10, control::BUTTON, "hidden", [10, 4010, 80, 30])]),
                (5, vec![el(11, control::BUTTON, "Float", [900, 600, 80, 30])]),
                (7, vec![el(12, control::TEXT, "Buy", [12, 92, 60, 20])]),
            ]),
            ..Default::default()
        };
        let (read, complete) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert!(complete);
        assert_eq!(
            names(&read),
            ["w", "page", "top", "Buy", "Price", "middle", "More", "no size", "Float"]
        );
        let asked: Vec<usize> = app.asked.iter().map(|(h, _)| *h).collect();
        assert_eq!(asked, [0, 2, 3, 5], "nothing off screen, no button label, no long page");
    }

    #[test]
    fn an_open_list_is_read_in_its_place() {
        let combo = |framework: &str, is_open| {
            let mut e = el(1, control::COMBO_BOX, "Country", [10, 90, 200, 24]);
            e.framework = framework.into();
            e.is_open = is_open;
            under(&e, SCREEN)
        };
        assert_eq!(combo("Chrome", false), None);
        assert_eq!(combo("Chrome", true), Some(Under::Everything));
        assert_eq!(combo("XAML", true), Some(Under::Everything));
        assert_eq!(
            combo("Win32", false),
            Some(Under::Everything),
            "its field and its arrow"
        );
        assert_eq!(combo("Win32", true), None, "the whole desktop would come with it");
    }

    #[test]
    fn what_an_app_shows_twice_is_kept_once() {
        let tree = |e: UiaElement, children: Vec<UiaElement>| UiaElement { children, ..e };
        let list = || {
            let item = |i: usize, name: &str| {
                let row = el(0, control::LIST_ITEM, name, [69, 393 + 32 * i as i64, 298, 32]);
                let text = el(0, control::TEXT, name, [80, 398 + 32 * i as i64, 60, 19]);
                tree(row, vec![text])
            };
            let power = el(0, control::COMBO_BOX, "Power button", [68, 370, 300, 55]);
            tree(power, vec![item(0, "Do nothing"), item(1, "Sleep")])
        };
        let field = || el(0, control::EDIT, "Device name", [68, 431, 420, 55]);
        let mut secret = el(0, control::EDIT, "Pin", [68, 636, 420, 55]);
        secret.is_password = true;
        let popup = |more| tree(el(0, control::WINDOW, "Popup", [0; 4]), more);
        // The pop-up window is on top, and the window has it once more.
        let mut roots = vec![
            popup(vec![list(), field(), secret.clone()]),
            tree(
                el(0, control::WINDOW, "Settings", SCREEN),
                vec![
                    popup(vec![list(), field()]),
                    tree(
                        el(0, PANE, "", SCREEN),
                        vec![
                            tree(el(0, PANE, "", SCREEN), vec![list(), field(), secret]),
                            el(0, control::BUTTON, "Apply", [68, 697, 56, 32]),
                        ],
                    ),
                ],
            ),
        ];
        once(&mut roots);
        let names: Vec<String> = roots.iter().flat_map(names).collect();
        let times = |name: &str| names.iter().filter(|n| *n == name).count();
        assert_eq!((times("Power button"), times("Device name"), times("Apply")), (1, 1, 1));
        assert_eq!((times("Sleep"), times("Do nothing")), (2, 2), "the item and its text");
        assert_eq!(times("Pin"), 2, "password fields are left alone");
        assert!(
            roots[0].children.iter().all(|e| e.is_password),
            "the window has the rest"
        );
    }

    #[test]
    fn what_is_in_a_dialog_is_kept_there() {
        let ok = || el(0, control::BUTTON, "OK", [500, 400, 80, 30]);
        let mut dialog = el(0, control::WINDOW, "Delete report?", [400, 300, 400, 200]);
        dialog.is_dialog = true;
        dialog.children = vec![ok()];
        let mut window = el(0, control::WINDOW, "w", SCREEN);
        window.children = vec![ok(), dialog];
        let mut roots = vec![window];
        once(&mut roots);
        assert_eq!(names(&roots[0]), ["w", "Delete report?", "OK"]);
    }

    /// A page of 2000 lines, 30 pixels each, scrolled down by `down` lines.
    fn long_page(down: i64) -> App {
        let line = |i: i64| {
            el(
                100 + i as usize,
                control::TEXT,
                &format!("line {i}"),
                [0, (i - down) * 30, 900, 30],
            )
        };
        App {
            under: HashMap::from([
                (0, vec![el(1, PANE, "list", [0, -down * 30, 900, 60_000])]),
                (1, (0..2000).map(line).collect()),
            ]),
            ..Default::default()
        }
    }

    #[test]
    fn a_long_page_is_followed_to_what_is_in_sight_and_found_again_at_once() {
        let read = |app: &mut App| {
            app.now = 0;
            app.steps = 0;
            let (w, complete) = read_window(app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
            (
                w.children[0]
                    .children
                    .iter()
                    .map(|e| e.name.clone())
                    .collect::<Vec<_>>(),
                complete,
            )
        };
        // At its top, and at its end: the nearer end is where it starts.
        for (down, first) in [(0, "line 0"), (1976, "line 1976")] {
            let mut app = long_page(down);
            let (lines, complete) = read(&mut app);
            assert_eq!((lines.len(), lines[0].as_str(), complete), (24, first, true));
            assert!(
                app.steps < 35 && !app.asked.iter().any(|(h, _)| *h == 1),
                "{} steps",
                app.steps
            );
        }
        // In the middle the first reads only get closer, and say they are not complete.
        let mut app = long_page(900);
        app.call_ms = 1;
        let (lines, complete) = read(&mut app);
        assert!(
            lines.is_empty() && !complete && app.now <= READ_MS + 2,
            "{} ms",
            app.now
        );
        let (lines, complete) = read(&mut app);
        assert_eq!((lines.len(), lines[0].as_str(), complete), (24, "line 900", true));
        // From then on it is near, also after some scrolling either way.
        for down in [900, 920, 890] {
            let remembered = std::mem::take(&mut app.remembered);
            app = long_page(down);
            app.remembered = remembered;
            let (lines, _) = read(&mut app);
            assert_eq!(lines[0], format!("line {down}"));
            assert!(app.steps < 60, "{} steps", app.steps);
        }
    }

    #[test]
    fn a_scrolled_pane_is_long_though_its_box_is_not() {
        let mut chat = el(1, PANE, "chat", [0, 100, 600, 300]);
        chat.framework = "Chrome".into();
        chat.scroll = Some((100.0, 2.0));
        assert_eq!(under(&chat, SCREEN), Some(Under::Along));
        chat.scroll = Some((0.0, 80.0));
        assert_eq!(under(&chat, SCREEN), Some(Under::Children));
        // Scrolled to its end: 500 messages, the last six in its box, a hidden one between them.
        let mut messages: Vec<UiaElement> = (0..500)
            .map(|i| {
                el(
                    10 + i,
                    control::TEXT,
                    &format!("m {i}"),
                    [0, 400 - 50 * (500 - i as i64), 600, 50],
                )
            })
            .collect();
        messages[497].rect = [0, 0, 0, 0];
        chat.scroll = Some((100.0, 2.0));
        let mut app = App {
            under: HashMap::from([(0, vec![chat]), (1, messages)]),
            ..Default::default()
        };
        let (read, complete) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert_eq!(names(&read)[2..], ["m 494", "m 495", "m 496", "m 498", "m 499"]);
        assert!(complete && app.steps < 15, "{} steps", app.steps);
    }

    #[test]
    fn scrolled_out_rows_are_left_out_even_inside_the_window() {
        let mut above = el(2, control::LIST_ITEM, "scrolled out", [0, 100, 300, 20]);
        above.is_offscreen = true;
        let mut app = App {
            under: HashMap::from([(0, vec![above, el(3, control::LIST_ITEM, "seen", [0, 200, 300, 20])])]),
            ..Default::default()
        };
        let (read, _) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert_eq!(names(&read), ["w", "seen"]);
    }

    #[test]
    fn a_small_container_comes_in_one_call() {
        let mut gone = el(4, control::TEXT, "behind", [0, 0, 20, 20]);
        gone.is_offscreen = true;
        let mut app = App {
            under: HashMap::from([
                (0, vec![el(1, control::LIST_ITEM, "row", [0, 100, 600, 24])]),
                (1, vec![el(2, PANE, "cells", [0, 100, 600, 24])]),
                (2, vec![el(3, control::TEXT, "cell", [0, 100, 90, 24]), gone]),
            ]),
            ..Default::default()
        };
        let (read, _) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert_eq!(names(&read), ["w", "row", "cells", "cell"]);
        assert_eq!(app.asked, [(0, Under::Children), (1, Under::Everything)]);
    }

    #[test]
    fn what_repeats_its_parent_is_not_asked_for() {
        let at = |control_type, name: &str, rect, framework: &str| {
            let mut e = el(1, control_type, name, rect);
            e.framework = framework.into();
            under(&e, SCREEN)
        };
        let line = [0, 0, 120, 30];
        let card = [0, 0, 600, 300];
        use control::*;
        assert_eq!(at(BUTTON, "OK", line, ""), None);
        assert_eq!(
            at(BUTTON, "", line, ""),
            Some(Under::Everything),
            "its icon may have the name"
        );
        assert_eq!(
            at(HYPERLINK, "Product", card, "Chrome"),
            Some(Under::Children),
            "a card with more in it"
        );
        assert_eq!(at(TEXT, "Terms", card, "Chrome"), None);
        assert_eq!(
            at(TEXT, "Terms", card, "WPF"),
            Some(Under::Everything),
            "links sit in the text"
        );
        assert_eq!(at(EDIT, "Name", line, ""), None);
        assert_eq!(at(EDIT, "Body", card, "Chrome"), Some(Under::Children));
        assert_eq!(at(COMBO_BOX, "Country", line, "Chrome"), None);
        assert_eq!(
            at(COMBO_BOX, "Address", line, "Win32"),
            Some(Under::Everything),
            "with its text field"
        );
        assert_eq!(at(SCROLL_BAR, "", line, ""), None);
        assert_eq!(at(PANE, "", card, "Chrome"), Some(Under::Children));
        assert_eq!(
            at(PANE, "", card, "DirectUI"),
            Some(Under::Everything),
            "a side pane of File Explorer"
        );
        assert_eq!(at(PANE, "", [0, 0, 1000, 600], "DirectUI"), Some(Under::Children));
    }

    #[test]
    fn when_the_time_is_over_the_nearest_levels_are_there() {
        // Ten panes with one button each, 100 ms a call.
        let web = |handle, name: &str, i: usize| {
            let mut e = el(handle, PANE, name, [0, i as i64 * 60, 1280, 59]);
            e.framework = "Chrome".into();
            e
        };
        let pane = |i: usize| web(i, &format!("pane {i}"), i);
        let mut under = HashMap::from([(0, (1..=10).map(pane).collect::<Vec<_>>())]);
        for i in 1..=10 {
            under.insert(i, vec![web(100 + i, "inner", i)]);
            under.insert(
                100 + i,
                vec![el(200 + i, control::BUTTON, "deep", [0, i as i64 * 60, 50, 20])],
            );
        }
        let mut app = App {
            under,
            call_ms: 100,
            ..Default::default()
        };
        let (read, complete) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert!(!complete);
        assert_eq!(read.children.len(), 10, "every pane, though not what is in each");
        assert_eq!(app.asked.len(), 6);
        assert!(app.now < READ_MS + 100, "{} ms", app.now);
        assert!(read.children[4].children[0].children.is_empty() && read.children[5].children.is_empty());
    }

    #[test]
    fn an_app_that_stops_answering_costs_one_call_and_a_closed_part_only_itself() {
        let two = || {
            HashMap::from([
                (0, vec![el(1, PANE, "a", SCREEN), el(2, PANE, "b", SCREEN)]),
                (2, vec![el(3, control::BUTTON, "OK", [5, 5, 50, 20])]),
            ])
        };
        let mut app = App {
            under: two(),
            hangs_at: Some(1),
            ..Default::default()
        };
        let (read, complete) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert_eq!(
            (names(&read), complete),
            (vec!["w".into(), "a".into(), "b".into()], false)
        );
        assert_eq!(app.asked.len(), 2);
        let mut app = App {
            under: two(),
            gone: vec![1],
            ..Default::default()
        };
        let (read, complete) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert_eq!((names(&read).last().unwrap().as_str(), complete), ("OK", true));
    }

    #[test]
    fn an_endless_tree_ends() {
        struct Endless(usize);
        impl Source for Endless {
            fn step(&mut self, _: Step) -> Result<Option<UiaElement>, Lost> {
                Ok(None)
            }
            fn remembered(&mut self, _: usize) -> Option<UiaElement> {
                None
            }
            fn remember(&mut self, _: usize, _: usize) {}
            fn under(&mut self, _: usize, _: Under) -> Result<Vec<UiaElement>, Lost> {
                self.0 += 1;
                Ok(vec![el(self.0, PANE, "again", SCREEN)])
            }
            fn value(&mut self, _: usize) -> Result<Option<String>, Lost> {
                Ok(None)
            }
            fn clock(&self) -> u64 {
                0
            }
        }
        let mut app = Endless(0);
        let (_, complete) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert!(!complete && app.0 <= MAX_DEPTH + 1, "{} calls", app.0);
    }

    fn form() -> App {
        let mut password = el(3, control::EDIT, "Password", [10, 50, 200, 24]);
        password.is_password = true;
        let mut scrolled = password.clone();
        scrolled.handle = 4;
        scrolled.rect = [10, 5000, 200, 24];
        App {
            under: HashMap::from([
                (
                    0,
                    vec![
                        el(1, control::EDIT, "User", [10, 10, 200, 24]),
                        password,
                        scrolled,
                        el(5, control::COMBO_BOX, "Country", [10, 90, 200, 24]),
                    ],
                ),
                (3, vec![el(6, control::EDIT, "inner", [10, 50, 200, 24])]),
            ]),
            values: HashMap::from([
                (1, "x".repeat(900)),
                (3, "hunter2".into()),
                (5, "India".into()),
                (6, "hunter2".into()),
            ]),
            ..Default::default()
        }
    }

    #[test]
    fn values_come_afterwards_and_never_from_a_password_field() {
        let mut app = form();
        let (root, _) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        let mut roots = [root];
        read_values(&mut app, &mut roots);
        assert_eq!(app.values_asked, [1, 5]);
        assert!(
            !app.asked.iter().any(|(h, _)| *h == 3),
            "nothing under it is asked for either"
        );
        let [user, password, scrolled, country] = &roots[0].children[..] else {
            panic!("{:?}", names(&roots[0]))
        };
        assert_eq!(user.value.as_ref().unwrap().len(), uia::MAX_VALUE_CHARS);
        assert_eq!((&password.value, &scrolled.value), (&None, &None));
        assert_eq!(country.value.as_deref(), Some("India"));
    }

    #[test]
    fn values_stop_when_the_time_is_over() {
        let mut app = form();
        let (root, _) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        app.now = VALUES_MS - 1;
        app.call_ms = 10;
        read_values(&mut app, &mut [root]);
        assert_eq!(app.values_asked, [1]);
    }

    #[test]
    fn the_first_text_in_sight_is_the_first_in_reading_order() {
        let mut page = el(0, control::DOCUMENT, "page", SCREEN);
        let mut part = el(1, PANE, "", SCREEN);
        part.children = vec![el(2, control::TEXT, " ", SCREEN), el(3, control::TEXT, "Hello", SCREEN)];
        page.children = vec![
            el(4, control::BUTTON, "Menu", SCREEN),
            part,
            el(5, control::TEXT, "Later", SCREEN),
        ];
        assert_eq!(first_text(&page), Some(3));
        assert_eq!(first_text(&el(0, control::DOCUMENT, "empty", SCREEN)), None);
    }

    #[test]
    fn password_fields_give_their_place_with_a_margin() {
        let mut app = form();
        let (root, _) = read_window(&mut app, el(0, control::WINDOW, "w", SCREEN), SCREEN);
        assert_eq!(secrets(&[root], 4), [[6, 46, 208, 32], [6, 4996, 208, 32]]);
        let mut nowhere = el(1, control::EDIT, "Password", [0, 0, 0, 0]);
        nowhere.is_password = true;
        assert!(secrets(&[nowhere], 4).is_empty());
    }
}
