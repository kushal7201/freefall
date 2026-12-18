//! Every drawing on the screen, as the engine counts them. The app draws and
//! fades; the engine gives each one a key, keeps the limits of docs/draw.md,
//! finds what `erase` means and moves drawings with the window under them.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::overlay::{Drawing, MAX_KEPT, MAX_ON_SCREEN, Shape, overlap};
use crate::privacy::TargetBinding;

/// How long a drawing stays unless it is kept, with the fade after it.
pub const LIFE: Duration = Duration::from_millis(6_800);
/// Motion below this (points) is not worth moving a drawing for.
const STILL: f64 = 1.0;

struct Item {
    key: u64,
    shape: Shape,
    until: Option<Instant>,
    /// The window it belongs to, and where that was.
    on: Option<(TargetBinding, [f64; 4])>,
}

#[derive(Default)]
pub struct Board {
    items: Vec<Item>,
    serial: u64,
}

impl Board {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The `@id`s on screen, for `draw.event`.
    pub fn ids(&self) -> Vec<String> {
        self.items.iter().filter_map(|i| i.shape.id.clone()).collect()
    }

    /// Put a drawing up or take some away. Returns what the app does.
    pub fn draw(&mut self, d: Drawing, on: Option<(TargetBinding, [f64; 4])>, now: Instant) -> Vec<Value> {
        self.expire(now);
        match d {
            Drawing::Clear => self.clear(),
            Drawing::EraseId(id) => self.erase(|i| i.shape.id.as_ref() == Some(&id)),
            Drawing::EraseArea(area) => self.erase(|i| overlap(i.shape.bounds(), area)),
            Drawing::Add(shape) => {
                // The same @id again, or another answer card, takes its place.
                let same = |i: &Item| match &shape.id {
                    Some(id) => i.shape.id.as_ref() == Some(id),
                    None => shape.kind == "answer" && i.shape.kind == "answer" && i.shape.id.is_none(),
                };
                let mut out = self.erase(same);
                let kept = self.items.iter().filter(|i| i.until.is_none()).count();
                if shape.keep && kept >= MAX_KEPT {
                    out.extend(self.drop_oldest(|i| i.until.is_none()));
                }
                if self.items.len() >= MAX_ON_SCREEN {
                    let fading = self.items.iter().any(|i| i.until.is_some());
                    out.extend(self.drop_oldest(|i| !fading || i.until.is_some()));
                }
                self.serial += 1;
                out.push(json!({ "op": "add", "shape": wire(self.serial, &shape) }));
                self.items.push(Item {
                    key: self.serial,
                    until: (!shape.keep).then(|| now + LIFE),
                    shape,
                    on,
                });
                out
            }
        }
    }

    pub fn clear(&mut self) -> Vec<Value> {
        if self.items.is_empty() {
            return Vec::new();
        }
        self.items.clear();
        vec![json!({ "op": "clear" })]
    }

    /// The user closed these in the app.
    pub fn dismissed(&mut self, keys: &[u64]) -> Vec<String> {
        let (gone, left) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(|i| keys.contains(&i.key));
        self.items = left;
        let gone: Vec<Item> = gone;
        gone.into_iter().filter_map(|i| i.shape.id).collect()
    }

    /// Move drawings whose window moved. Returns what the app does and the
    /// ids that moved; a window that is gone takes its drawings with it.
    pub fn follow(
        &mut self,
        now: Instant,
        mut place: impl FnMut(TargetBinding) -> Option<[f64; 4]>,
    ) -> (Vec<Value>, Vec<String>) {
        self.expire(now);
        let (mut out, mut ids) = (Vec::new(), Vec::new());
        let mut places: Vec<(TargetBinding, Option<[f64; 4]>)> = Vec::new();
        for item in &mut self.items {
            let Some((target, was)) = &mut item.on else { continue };
            let is = match places.iter().find(|(t, _)| t == target) {
                Some((_, p)) => *p,
                None => {
                    let p = place(*target);
                    places.push((*target, p));
                    p
                }
            };
            // Hidden or minimized: it comes back, so the drawing waits.
            let Some(is) = is else { continue };
            let (dx, dy) = (is[0] - was[0], is[1] - was[1]);
            if dx.abs() < STILL && dy.abs() < STILL {
                continue;
            }
            *was = is;
            item.shape.shift(dx, dy);
            out.push(json!({ "op": "move", "key": item.key, "dx": dx, "dy": dy }));
            ids.extend(item.shape.id.clone());
        }
        (out, ids)
    }

    fn expire(&mut self, now: Instant) {
        self.items.retain(|i| i.until.is_none_or(|t| t > now));
    }

    fn erase(&mut self, gone: impl Fn(&Item) -> bool) -> Vec<Value> {
        let mut out = Vec::new();
        self.items.retain(|i| {
            let go = gone(i);
            if go {
                out.push(json!({ "op": "erase", "key": i.key }));
            }
            !go
        });
        out
    }

    fn drop_oldest(&mut self, of: impl Fn(&Item) -> bool) -> Vec<Value> {
        match self.items.iter().position(of) {
            Some(i) => vec![json!({ "op": "erase", "key": self.items.remove(i).key })],
            None => Vec::new(),
        }
    }
}

/// A shape as the app reads it (clients/windows/APP.md, Drawings).
fn wire(key: u64, s: &Shape) -> Value {
    let [x, y, w, h] = s.rect;
    let mut v = json!({
        "key": key, "kind": s.kind, "keep": s.keep, "straight": s.straight,
    });
    let o = v.as_object_mut().expect("an object");
    if s.points.is_empty() && s.placed {
        o.extend([("x", x), ("y", y), ("w", w), ("h", h)].map(|(k, n)| (k.to_string(), json!(n))));
    }
    if !s.points.is_empty() {
        o.insert("points".into(), json!(s.points));
    }
    let more = [
        ("id", s.id.as_ref().map(|t| json!(t))),
        ("text", s.text.as_ref().map(|t| json!(t))),
        ("label", s.label.as_ref().map(|t| json!(t))),
        ("color", s.color.as_ref().map(|t| json!(t))),
        ("n", s.n.map(|n| json!(n))),
        ("width", s.width.map(|n| json!(n))),
        ("speed", s.speed.map(|n| json!(n))),
    ];
    for (k, value) in more {
        if let Some(value) = value {
            o.insert(k.into(), value);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: TargetBinding = TargetBinding { pid: 1, start_time: 1 };

    fn shape(id: Option<&str>, keep: bool) -> Drawing {
        Drawing::Add(Shape {
            id: id.map(str::to_string),
            kind: "box",
            rect: [10.0, 10.0, 20.0, 20.0],
            keep,
            placed: true,
            ..Default::default()
        })
    }
    fn ops(v: &[Value]) -> Vec<&str> {
        v.iter().map(|o| o["op"].as_str().unwrap()).collect()
    }

    #[test]
    fn an_id_is_replaced_and_erased_by_name_or_area() {
        let (mut b, now) = (Board::default(), Instant::now());
        assert_eq!(ops(&b.draw(shape(Some("a"), false), None, now)), ["add"]);
        assert_eq!(ops(&b.draw(shape(Some("a"), false), None, now)), ["erase", "add"]);
        assert_eq!(b.ids(), ["a"]);
        assert!(b.draw(Drawing::EraseArea([100.0, 0.0, 5.0, 5.0]), None, now).is_empty());
        let gone = b.draw(Drawing::EraseId("a".into()), None, now);
        assert_eq!(gone, [json!({"op": "erase", "key": 2})]);
        assert!(b.clear().is_empty(), "nothing left to clear");
    }

    #[test]
    fn limits_push_out_the_oldest_that_fades_first() {
        let (mut b, now) = (Board::default(), Instant::now());
        for _ in 0..MAX_KEPT {
            b.draw(shape(None, true), None, now);
        }
        assert_eq!(ops(&b.draw(shape(None, true), None, now)), ["erase", "add"]);
        for _ in MAX_KEPT..MAX_ON_SCREEN {
            b.draw(shape(None, false), None, now);
        }
        let out = b.draw(shape(None, false), None, now);
        assert_eq!(out[0], json!({"op": "erase", "key": MAX_KEPT + 2}), "not a kept one");
        // All that fade are gone after their time; the kept ones stay.
        b.draw(shape(None, false), None, now + LIFE);
        assert_eq!(b.items.len(), MAX_KEPT + 1);
    }

    #[test]
    fn drawings_go_with_their_window() {
        let (mut b, now) = (Board::default(), Instant::now());
        b.draw(shape(Some("a"), true), Some((APP, [0.0, 0.0, 500.0, 500.0])), now);
        b.draw(shape(None, true), None, now);
        let (out, ids) = b.follow(now, |_| Some([30.0, 5.0, 500.0, 500.0]));
        assert_eq!(out, [json!({"op": "move", "key": 1, "dx": 30.0, "dy": 5.0})]);
        assert_eq!(ids, ["a"]);
        assert!(b.follow(now, |_| Some([30.4, 5.0, 500.0, 500.0])).0.is_empty());
        assert!(b.follow(now, |_| None).0.is_empty(), "minimized: it waits");
        assert_eq!(b.dismissed(&[1]), ["a"]);
        assert_eq!(b.items.len(), 1);
    }

    #[test]
    fn one_answer_card_at_a_time_without_a_place() {
        let (mut b, now) = (Board::default(), Instant::now());
        let answer = || {
            Drawing::Add(Shape {
                kind: "answer",
                text: Some("Hi".into()),
                keep: true,
                ..Default::default()
            })
        };
        let first = b.draw(answer(), None, now);
        assert_eq!(first[0]["shape"].get("x"), None);
        assert_eq!(first[0]["shape"]["text"], json!("Hi"));
        assert_eq!(ops(&b.draw(answer(), None, now)), ["erase", "add"]);
    }
}
