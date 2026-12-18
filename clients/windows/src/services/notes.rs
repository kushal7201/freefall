//! The notes for single apps, as the brain's `notes --json` tells them.

use freefall_client_core::app::http::Value;
use freefall_client_core::app::services::Notes;

/// One change, or none: every answer holds all notes there are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    None,
    Add { app: String, text: String },
    Remove { app: String },
}

/// The command's arguments. `--` ends the options: a note may start with a dash.
pub fn args(change: &Change) -> Vec<String> {
    let words: &[&str] = match change {
        Change::None => &["list"],
        Change::Add { app, text } => &["add", "--", app, text],
        Change::Remove { app } => &["remove", "--", app],
    };
    ["notes", "--json"].iter().chain(words).map(|w| w.to_string()).collect()
}

/// All notes in the answer, by app. Also after a change that was refused: then
/// they are the ones before it. None when the answer is not one.
pub fn read(output: &[String]) -> Option<Vec<Notes>> {
    let answer: Value = output.iter().rev().find(|l| l.starts_with('{'))?.parse().ok()?;
    let apps = answer.get("apps")?.as_object()?;
    let lines = |v: &Value| -> Vec<String> {
        let lines = v.as_array().into_iter().flatten();
        lines.filter_map(|l| l.as_str().map(String::from)).collect()
    };
    Some(
        apps.iter()
            .map(|(app, v)| Notes {
                app: app.clone(),
                lines: lines(v),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_one_command_and_every_answer_has_all_notes() {
        let add = Change::Add {
            app: "Mail".into(),
            text: "-- sign with Best, Sam".into(),
        };
        assert_eq!(
            args(&add),
            ["notes", "--json", "add", "--", "Mail", "-- sign with Best, Sam"]
        );
        assert_eq!(
            args(&Change::Remove { app: "Mail".into() }),
            ["notes", "--json", "remove", "--", "Mail"]
        );
        assert_eq!(args(&Change::None), ["notes", "--json", "list"]);
        let out = [
            "warning: something".to_string(),
            r#"{"ok": false, "error": "no", "app": null, "apps": {"Mail": ["a", "\u00fc"], "Chat": ["b"]}, "enabled": true}"#.into(),
        ];
        let notes = read(&out).unwrap();
        assert_eq!(
            notes.iter().map(|n| n.app.as_str()).collect::<Vec<_>>(),
            ["Chat", "Mail"]
        );
        assert_eq!(notes[1].lines, ["a", "ü"]);
        assert_eq!(read(&["error: no".to_string()]), None);
    }
}
