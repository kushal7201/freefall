//! Drawing lines (docs/draw.md) to shapes in global points, for a client that
//! draws an overlay. Read with the brain's own parser, so a line means here
//! what the brain checked. Nothing is posted: a drawing never acts.

use freefall_lines::commands::{Elements, Parsed, parse_line};
use serde_json::{Map, Value, json};

use crate::lines::unquote;
use crate::plan::Mapping;
use crate::protocol::AxElement;

/// Drawings on screen at once (the oldest one not kept goes first), and kept ones.
pub const MAX_ON_SCREEN: usize = 24;
pub const MAX_KEPT: usize = 8;

/// One drawing. Which fields count depends on `kind` (clients/windows/APP.md).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shape {
    /// The model's `@id`.
    pub id: Option<String>,
    /// `box`, `ellipse`, `circle`, `line`, `arrow`, `stroke`, `pen`, `marker`,
    /// `step`, `label`, `card`, `text` or `answer`.
    pub kind: &'static str,
    /// Corner and size; for `circle` the centre and, in `w`, the radius.
    pub rect: [f64; 4],
    pub points: Vec<[f64; 2]>,
    pub text: Option<String>,
    pub label: Option<String>,
    pub n: Option<u32>,
    /// `#RRGGBB` or `#RRGGBBAA`.
    pub color: Option<String>,
    pub width: Option<f64>,
    pub speed: Option<f64>,
    pub keep: bool,
    pub straight: bool,
    /// An `answer` without a place: the client picks one.
    pub placed: bool,
}

impl Shape {
    /// The area it covers, for erasing by area and for secure fields.
    pub fn bounds(&self) -> [f64; 4] {
        if self.points.is_empty() {
            let [x, y, w, h] = self.rect;
            return match self.kind {
                "circle" => [x - w, y - w, 2.0 * w, 2.0 * w],
                _ => [x, y, w, h],
            };
        }
        let (mut x1, mut y1, mut x2, mut y2) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for [x, y] in &self.points {
            x1 = x1.min(*x);
            y1 = y1.min(*y);
            x2 = x2.max(*x);
            y2 = y2.max(*y);
        }
        [x1, y1, x2 - x1, y2 - y1]
    }

    pub fn shift(&mut self, dx: f64, dy: f64) {
        self.rect[0] += dx;
        self.rect[1] += dy;
        for p in &mut self.points {
            p[0] += dx;
            p[1] += dy;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Drawing {
    Add(Shape),
    EraseId(String),
    EraseArea([f64; 4]),
    Clear,
}

/// Two areas share a part (not only an edge).
pub fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The colour names of docs/draw.md, as the Mac app shows them.
fn hex(color: &str) -> Option<String> {
    let named = match color {
        "red" => "#FF3B30",
        "orange" => "#FF9500",
        "yellow" => "#FFCC00",
        "green" => "#34C759",
        "mint" => "#00C7BE",
        "teal" => "#30B0C7",
        "cyan" => "#32ADE6",
        "blue" => "#007AFF",
        "indigo" => "#5856D6",
        "purple" => "#AF52DE",
        "pink" => "#FF2D55",
        "brown" => "#A2845E",
        "gray" => "#8E8E93",
        "white" => "#FFFFFF",
        "black" => "#000000",
        c if c.starts_with('#') && matches!(c.len(), 7 | 9) => return Some(c.to_ascii_uppercase()),
        _ => return None,
    };
    Some(named.into())
}

/// An element's rectangle in the frame its table was made for.
fn on_screen(e: &AxElement, map: &Mapping) -> [f64; 4] {
    area([e.x, e.y, e.w, e.h], map)
}

fn scale(map: &Mapping) -> (f64, f64) {
    (
        map.region[2] / map.frame[0].max(1) as f64,
        map.region[3] / map.frame[1].max(1) as f64,
    )
}

/// Frame pixels `[x, y, w, h]` to global points, from the corner of the first pixel.
fn area(r: [i64; 4], map: &Mapping) -> [f64; 4] {
    let (sx, sy) = scale(map);
    [
        map.region[0] + r[0] as f64 * sx,
        map.region[1] + r[1] as f64 * sy,
        r[2] as f64 * sx,
        r[3] as f64 * sy,
    ]
}

/// An arrow that comes in from outside the element (up and left first, then
/// the other corners) and stops just short of its edge.
fn arrow_to(el: [f64; 4], screen: [f64; 4]) -> [[f64; 2]; 2] {
    const REACH: f64 = 90.0;
    let [x, y, w, h] = el;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let corner = |dx: f64, dy: f64| {
        [
            if dx < 0.0 { x } else { x + w } + dx * REACH,
            if dy < 0.0 { y } else { y + h } + dy * REACH * 0.6,
        ]
    };
    let inside = |p: &[f64; 2]| {
        p[0] >= screen[0] + 12.0
            && p[1] >= screen[1] + 12.0
            && p[0] <= screen[0] + screen[2] - 12.0
            && p[1] <= screen[1] + screen[3] - 12.0
    };
    let start = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        .iter()
        .map(|(dx, dy)| corner(*dx, *dy))
        .find(inside)
        .unwrap_or_else(|| corner(-1.0, -1.0));
    let (dx, dy) = (start[0] - cx, start[1] - cy);
    let t = [(w / 2.0 + 6.0) / dx.abs(), (h / 2.0 + 6.0) / dy.abs(), 1.0]
        .into_iter()
        .filter(|t| t.is_finite())
        .fold(1.0, f64::min);
    [start, [cx + dx * t, cy + dy * t]]
}

/// Read one drawing line. `map`: the frame it was written for. `element`: the
/// element `#N` names, with the frame its table was made for.
pub fn read(line: &str, map: Option<&Mapping>, element: Option<(&AxElement, &Mapping)>) -> Result<Drawing, String> {
    let bad = |why: &str| format!("bad_command: {why}");
    let size = map.map(|m| (m.frame[0] as i64, m.frame[1] as i64));
    // The parser wants the table the line names; it only checks that #N is in it.
    let table = element.map(|(e, _)| Elements {
        table: Value::Null,
        items: [(e.n.unwrap_or(0) as i64, json!({"role": e.role}))].into(),
    });
    let parsed = parse_line(line, size.map(|s| s.0), size.map(|s| s.1), 0, table.as_ref(), true);
    let cmd = match parsed {
        Some(Parsed::Command(c)) => c,
        Some(Parsed::Rejected(r)) => return Err(bad(&r.reason)),
        None => return Err(bad("not a drawing")),
    };
    let a = &cmd.args;
    let (verb, on_element) = match cmd.verb.strip_prefix("el_") {
        Some(v) => (v, true),
        None => (cmd.verb.as_str(), false),
    };
    if verb == "clear" {
        return Ok(Drawing::Clear);
    }
    if verb == "erase" && !a.contains_key("x") {
        return a
            .get("id")
            .and_then(Value::as_str)
            .map(|id| Drawing::EraseId(id.into()))
            .ok_or_else(|| bad("erase needs @id or X Y W H"));
    }
    let mut s = Shape {
        id: text(a, "id"),
        kind: kind(verb).ok_or_else(|| bad("not a drawing"))?,
        text: text(a, "text"),
        label: text(a, "label"),
        n: a.get("n").and_then(Value::as_u64).map(|n| n as u32),
        color: a.get("color").and_then(Value::as_str).and_then(hex),
        width: a.get("width").and_then(Value::as_f64),
        speed: a.get("speed").and_then(Value::as_f64),
        keep: a.get("keep") == Some(&Value::Bool(true)) || verb == "answer",
        straight: a.get("straight") == Some(&Value::Bool(true)),
        placed: true,
        ..Default::default()
    };
    if on_element {
        let (e, m) = element.ok_or("stale_target")?;
        place_on(&mut s, on_screen(e, m), m.region);
        return Ok(Drawing::Add(s));
    }
    if verb == "answer" && !a.contains_key("x") {
        s.placed = false;
        return Ok(Drawing::Add(s));
    }
    let m = map.ok_or("no_frame_mapping")?;
    let int = |k: &str| a.get(k).and_then(Value::as_i64).unwrap_or(0);
    let at = |x: i64, y: i64| m.to_global(x, y).map(|(x, y)| [x, y]);
    match verb {
        "box" | "highlight" | "ellipse" | "erase" => s.rect = area([int("x"), int("y"), int("w"), int("h")], m),
        "circle" => {
            let [x, y] = at(int("x"), int("y"))?;
            s.rect = [x, y, int("r") as f64 * scale(m).0, 0.0];
        }
        "line" | "arrow" => s.points = vec![at(int("x1"), int("y1"))?, at(int("x2"), int("y2"))?],
        "stroke" => {
            for p in pairs(a, "pts") {
                s.points.push(at(p[0], p[1])?);
            }
        }
        "pen" | "marker" => {
            let (mut x, mut y) = (int("x"), int("y"));
            s.points.push(at(x, y)?);
            for d in pairs(a, "moves") {
                x += d[0];
                y += d[1];
                s.points.push(at(x, y)?);
            }
        }
        _ => {
            let [x, y] = at(int("x"), int("y"))?;
            s.rect = [x, y, 0.0, 0.0];
        }
    }
    if verb == "erase" {
        return Ok(Drawing::EraseArea(s.rect));
    }
    Ok(Drawing::Add(s))
}

fn text(a: &Map<String, Value>, key: &str) -> Option<String> {
    a.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn pairs(a: &Map<String, Value>, key: &str) -> Vec<[i64; 2]> {
    a.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| Some([p.get(0)?.as_i64()?, p.get(1)?.as_i64()?]))
        .collect()
}

fn kind(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "box" | "highlight" | "erase" => "box",
        "ellipse" => "ellipse",
        "circle" => "circle",
        "line" => "line",
        "arrow" => "arrow",
        "stroke" => "stroke",
        "pen" => "pen",
        "marker" => "marker",
        "step" => "step",
        "label" => "label",
        "card" => "card",
        "text" => "text",
        "answer" => "answer",
        _ => return None,
    })
}

/// Where a shape goes on an element, as on the Mac.
fn place_on(s: &mut Shape, el: [f64; 4], screen: [f64; 4]) {
    let [x, y, w, h] = el;
    match s.kind {
        "ellipse" => s.rect = [x - 10.0, y - 8.0, w + 20.0, h + 16.0],
        "circle" => s.rect = [x + w / 2.0, y + h / 2.0, w.hypot(h) / 2.0 + 4.0, 0.0],
        "arrow" => s.points = arrow_to(el, screen).to_vec(),
        // Pinned to the left edge, like a number in the margin.
        "step" => s.rect = [x - 4.0, y + h / 2.0, 0.0, 0.0],
        "label" => s.rect = [x + w / 2.0, y + h + 6.0, 0.0, 0.0],
        "card" | "answer" => s.rect = [x + w + 12.0, y, 0.0, 0.0],
        _ => s.rect = [x - 4.0, y - 4.0, w + 8.0, h + 8.0],
    }
}

/// `point X Y "label"` or `point #N "label"`: where the companion flies, with
/// what it says there. None for the pointer lane's `point "..."`.
pub fn point(line: &str, map: Option<&Mapping>, element: Option<(&AxElement, &Mapping)>) -> Option<([f64; 2], String)> {
    let rest = line.trim().get(..5).filter(|v| v.eq_ignore_ascii_case("point"))?;
    let rest = line.trim()[rest.len()..].trim();
    let (place, label) = match rest.find(['"', '\'']) {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    let label = unquote(label).ok()?;
    let mut numbers = place
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty());
    let first = numbers.next()?;
    if first.starts_with('#') {
        let (e, m) = element?;
        let [x, y, w, h] = on_screen(e, m);
        return Some(([x + w / 2.0, y + h / 2.0], label));
    }
    let x = first.parse::<f64>().ok()?;
    let y = numbers.next()?.parse::<f64>().ok()?;
    let (x, y) = map?.to_global(x.round() as i64, y.round() as i64).ok()?;
    Some(([x, y], label))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame at half size of a screen that starts at 100, 50.
    fn map() -> Mapping {
        Mapping {
            region: [100.0, 50.0, 2000.0, 1000.0],
            frame: [1000, 500],
        }
    }
    fn shape(line: &str) -> Shape {
        match read(line, Some(&map()), None) {
            Ok(Drawing::Add(s)) => s,
            other => panic!("{line}: {other:?}"),
        }
    }
    fn element() -> AxElement {
        AxElement {
            n: Some(3),
            role: "button".into(),
            x: 400,
            y: 200,
            w: 50,
            h: 20,
            ..Default::default()
        }
    }

    #[test]
    fn shapes_land_in_global_points() {
        let s = shape(r#"box 10 20 30 40 "Save" color=red @a keep"#);
        assert_eq!((s.kind, s.rect), ("box", [120.0, 90.0, 60.0, 80.0]));
        assert_eq!((s.label.as_deref(), s.id.as_deref()), (Some("Save"), Some("a")));
        assert_eq!((s.color.as_deref(), s.keep), (Some("#FF3B30"), true));
        let s = shape("circle 100 100 10");
        assert_eq!(s.rect, [301.0, 251.0, 20.0, 0.0], "centre of the pixel, radius in w");
        assert_eq!(s.bounds(), [281.0, 231.0, 40.0, 40.0]);
        let s = shape(r##"arrow 0 0 10 10 "here" straight color=#11223344"##);
        assert_eq!(s.points, [[101.0, 51.0], [121.0, 71.0]]);
        assert!(s.straight && s.color.as_deref() == Some("#11223344"));
        let s = shape("pen 10 10 5 0 0 5 speed=fast");
        assert_eq!(s.points, [[121.0, 71.0], [131.0, 71.0], [131.0, 81.0]]);
        assert_eq!(s.speed, Some(1600.0));
        assert_eq!(shape("highlight 1 1 2 2").kind, "box");
        let s = shape(r#"step 2 50 50 "Click""#);
        assert_eq!((s.kind, s.n, s.rect[0]), ("step", Some(2), 201.0));
    }

    #[test]
    fn an_answer_stays_and_may_have_no_place() {
        let s = shape(r###"answer "## Title\nText""###);
        assert_eq!(s.text.as_deref(), Some("## Title\nText"));
        assert!(s.keep && !s.placed);
        assert!(shape(r#"answer 10 10 "Hi""#).placed);
    }

    #[test]
    fn erasing_and_clearing() {
        assert_eq!(read("clear", None, None), Ok(Drawing::Clear));
        assert_eq!(read("erase @a", Some(&map()), None), Ok(Drawing::EraseId("a".into())));
        assert_eq!(
            read("erase 0 0 10 10", Some(&map()), None),
            Ok(Drawing::EraseArea([100.0, 50.0, 20.0, 20.0]))
        );
    }

    #[test]
    fn what_the_brain_would_refuse_is_refused_here() {
        for line in [
            "box 10 20 30",
            "box 990 20 30 40",
            r#"label 1 1 "type your password""#,
            "box 1 1 2 2 color=nope",
            "click 1 1",
            "hello",
        ] {
            assert!(read(line, Some(&map()), None).is_err(), "{line}");
        }
        assert!(read("box #3", Some(&map()), None).is_err(), "no such element");
        assert_eq!(read("box 1 1 2 2", None, None), Err("no_frame_mapping".into()));
    }

    #[test]
    fn shapes_sit_on_their_element() {
        let (e, m) = (element(), map());
        let on = |line: &str| match read(line, None, Some((&e, &m))) {
            Ok(Drawing::Add(s)) => s,
            other => panic!("{line}: {other:?}"),
        };
        // The element is at 900, 450, 100 x 40 on screen.
        assert_eq!(on("box #3").rect, [896.0, 446.0, 108.0, 48.0]);
        assert_eq!(on("step 1 #3").rect, [896.0, 470.0, 0.0, 0.0]);
        assert_eq!(on(r#"label #3 "Here""#).rect, [950.0, 496.0, 0.0, 0.0]);
        let a = on("arrow #3").points;
        assert_eq!(a[0], [810.0, 396.0], "from up and left");
        assert!(a[1][0] < 900.0 + 100.0 && a[1][1] < 450.0, "stops short of it: {a:?}");
        // In the top left corner there is no room up there: from below right.
        let corner = AxElement {
            x: 2,
            y: 2,
            ..element()
        };
        let Ok(Drawing::Add(s)) = read("arrow #3", None, Some((&corner, &m))) else {
            panic!()
        };
        assert!(s.points[0][0] > 200.0 && s.points[0][1] > 90.0, "{:?}", s.points);
    }

    #[test]
    fn points_say_where_and_what() {
        let (e, m) = (element(), map());
        assert_eq!(
            point(r#"point 10 20 "Click \"OK\"""#, Some(&m), None),
            Some(([121.0, 91.0], "Click \"OK\"".into()))
        );
        assert_eq!(
            point(r#"point #3 "This""#, None, Some((&e, &m))),
            Some(([950.0, 470.0], "This".into()))
        );
        assert_eq!(point(r#"point "Click the button""#, Some(&m), None), None);
        assert_eq!(point("say hi", Some(&m), None), None);
    }

    #[test]
    fn areas_overlap_only_when_they_share_a_part() {
        assert!(overlap([0.0, 0.0, 10.0, 10.0], [9.0, 9.0, 5.0, 5.0]));
        assert!(!overlap([0.0, 0.0, 10.0, 10.0], [10.0, 0.0, 5.0, 5.0]));
    }
}
