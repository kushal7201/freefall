//! The speech models that run on this computer, as the brain's `speech-model`
//! command tells about them: which there are, which are here, and how a
//! download goes.

use freefall_client_core::app::http::Value;
use freefall_client_core::app::services::{SpeechModel, SpeechState};

/// Names, sizes and words for an older brain that cannot say them itself
/// (`speech-model status --json`). The only place in this crate that knows them.
const KNOWN: &[(&str, &str, u32, &str)] = &[
    (
        "parakeet:v3",
        "Parakeet v3",
        670,
        "Accurate and quick. English and 24 other European languages.",
    ),
    (
        "canary:180m-flash",
        "Canary 180M Flash",
        583,
        "Fastest, misses more words. English, German, Spanish or French.",
    ),
    (
        "whisper:small",
        "Whisper Small",
        251,
        "Smallest. 99 languages, weak on single words.",
    ),
    (
        "whisper:turbo",
        "Whisper Turbo",
        1087,
        "Accurate, 99 languages. Slow, and needs up to 4 GB of memory.",
    ),
];

/// What `speech-model status --json` printed: one line with a list of
/// `{"id", "name", "size_mb", "note", "state"}`, the best for this computer
/// first, `state` being `ready` or `missing`. None when there is no such line
/// (an older brain).
pub fn from_json(output: &[String]) -> Option<Vec<SpeechModel>> {
    let answer: Value = output.iter().rev().find(|l| l.starts_with('['))?.parse().ok()?;
    let models = answer.as_array()?;
    let text = |m: &Value, key: &str| m.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let read = |m: &Value| SpeechModel {
        id: text(m, "id"),
        name: text(m, "name"),
        size_mb: m
            .get("size_mb")
            .and_then(Value::as_f64)
            .map_or(0, |mb| mb.ceil() as u32),
        note: text(m, "note"),
        state: if m["state"] == "ready" {
            SpeechState::Ready
        } else {
            SpeechState::Missing
        },
    };
    Some(models.iter().map(read).filter(|m| !m.id.is_empty()).collect())
}

/// What `speech-model status` printed: `SPEC ready` or `SPEC missing` for each
/// model. Empty when none can run here (`unavailable`: this Python cannot;
/// `needs-runtime`: a part of the brain is not there): a download would not
/// help.
pub fn from_status(output: &[String]) -> Vec<SpeechModel> {
    if output.iter().any(|l| l == "unavailable" || l == "needs-runtime") {
        return Vec::new();
    }
    let read = |line: &String| {
        let (id, state) = line.split_once(' ')?;
        let state = match state {
            "ready" => SpeechState::Ready,
            "missing" if id.contains(':') => SpeechState::Missing,
            _ => return None,
        };
        let known = KNOWN.iter().find(|(known, ..)| *known == id);
        let (_, name, size_mb, note) = known.copied().unwrap_or((id, id, 0, ""));
        Some(SpeechModel {
            id: id.into(),
            name: name.into(),
            size_mb,
            note: note.into(),
            state,
        })
    };
    output.iter().filter_map(read).collect()
}

/// One line of `speech-model install` or `remove`.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Progress(f64),
    Ready,
    Missing,
    Error(String),
    Other,
}

pub fn line(line: &str) -> Line {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    match word {
        "progress" => rest
            .parse::<f64>()
            .ok()
            .filter(|p| p.is_finite())
            .map_or(Line::Other, |p| Line::Progress(p.clamp(0.0, 1.0))),
        "ready" if rest.is_empty() => Line::Ready,
        "missing" if rest.is_empty() => Line::Missing,
        "error" => Line::Error(match rest.trim() {
            "" => "The speech model could not be installed. Try again.".into(),
            why => why.into(),
        }),
        _ => Line::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    #[test]
    fn status_lines_get_names_and_sizes() {
        let found = from_status(&lines(
            "parakeet:v3 missing\nwhisper:small ready\nnew:model ready\nnote: something ready\n",
        ));
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!((found[0].name.as_str(), found[0].size_mb), ("Parakeet v3", 670));
        assert_eq!(
            (found[0].state, found[1].state),
            (SpeechState::Missing, SpeechState::Ready)
        );
        assert_eq!(
            (found[2].name.as_str(), found[2].size_mb),
            ("new:model", 0),
            "one nobody told us about"
        );
        for none in ["unavailable", "needs-runtime\nparakeet:v3 missing", ""] {
            assert!(from_status(&lines(none)).is_empty(), "{none}");
        }
    }

    #[test]
    fn a_brain_that_lists_its_models_itself_is_believed() {
        let out = lines(
            "warning: something\n[{\"id\": \"a:b\", \"name\": \"A\", \"size_mb\": 57.3, \"note\": \"English\", \
             \"state\": \"ready\"}, {\"id\": \"c\"}, {\"name\": \"no id\"}]\n",
        );
        let found = from_json(&out).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].size_mb, found[0].state), (58, SpeechState::Ready));
        assert_eq!((found[1].id.as_str(), found[1].state), ("c", SpeechState::Missing));
        assert_eq!(
            from_json(&lines(
                "usage: freefall speech-model\nerror: unrecognized arguments: --json"
            )),
            None
        );
        assert_eq!(from_json(&lines("[1, 2")), None);
    }

    #[test]
    fn the_lines_of_a_download() {
        assert_eq!(line("progress 0.42"), Line::Progress(0.42));
        assert_eq!(line("progress 7"), Line::Progress(1.0));
        assert_eq!(line("progress nan"), Line::Other);
        assert_eq!(line("ready"), Line::Ready);
        assert_eq!(line("missing"), Line::Missing);
        assert_eq!(line("ready to go"), Line::Other);
        assert_eq!(
            line("error Download failed (ConnectError). Try again."),
            Line::Error("Download failed (ConnectError). Try again.".into())
        );
        assert!(matches!(line("error"), Line::Error(why) if why.contains("Try again")));
        assert_eq!(line("Traceback (most recent call last):"), Line::Other);
    }
}
