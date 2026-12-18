//! Text read from an app, made fit to hand on, pure: what part of a long
//! document, and without the characters apps put in for themselves. The text
//! is the user's: it is never logged and never in an error.

/// How much to ask an app for to end up with `max` characters: tidying takes
/// some away (a web page is full of blank lines).
pub fn ask_for(max: usize) -> i32 {
    (max + max / 2 + 200).min(200_000) as i32
}

/// A character that only means something to the app it came from: objects in
/// the text, marks for line breaking, control characters. The joiners Indic
/// scripts and emoji are written with stay.
fn is_noise(c: char) -> bool {
    matches!(c, '\u{FFFC}' | '\u{FEFF}' | '\u{200B}' | '\u{2060}' | '\u{00AD}')
        || (c.is_control() && c != '\n' && c != '\t')
}

/// One line: no space at its end, one space where there were many. The
/// indent stays, it is part of code and lists.
fn tidy_line(line: &str) -> String {
    let body = line.trim_start();
    let mut out: String = line[..line.len() - body.len()]
        .chars()
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect();
    for (i, word) in body.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `raw` as plain text of at most `max` characters: every kind of line break
/// is one, blank lines come one at a time, nothing around it. None when
/// nothing readable is left.
pub fn tidy(raw: &str, max: usize) -> Option<String> {
    let mut text = String::with_capacity(raw.len().min(max.saturating_mul(4)));
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                text.push('\n');
            }
            // Word's line break and page break, and the Unicode ones.
            '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => text.push('\n'),
            '\u{07}' => text.push('\t'), // the end of a table cell in Word
            c if is_noise(c) => {}
            c => text.push(c),
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut blank = false;
    for line in text.lines().map(tidy_line) {
        if line.trim().is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        blank = false;
        out.push_str(&line);
    }
    let cut: String = out.chars().take(max).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// A long document from what is on screen on (`seen`); where that is less
/// than `max` because its end is near, filled up with what comes `before` it.
pub fn excerpt(before: &str, seen: &str, max: usize) -> Option<String> {
    let seen = tidy(seen, max).unwrap_or_default();
    let room = max.saturating_sub(seen.chars().count() + 1);
    let before = tidy(before, usize::MAX).unwrap_or_default();
    let skip = before.chars().count().saturating_sub(room);
    let mut tail: &str = &before;
    if skip > 0 {
        let from = before.char_indices().nth(skip).map_or(before.len(), |(i, _)| i);
        // Begin with a whole line, else a whole word.
        let rest = &before[from..];
        let start = rest.find('\n').or_else(|| rest.find(' ')).map_or(rest.len(), |i| i + 1);
        tail = &rest[start..];
    }
    let tail = tail.trim();
    match (tail.is_empty(), seen.is_empty()) {
        (true, true) => None,
        (true, false) => Some(seen),
        (false, true) => Some(tail.into()),
        (false, false) => Some(format!("{tail}\n{seen}")),
    }
}

/// A classic text box of Windows, by its window class: the plain one, the one
/// with formatting, and what other toolkits made of them (TMemo is Delphi's).
pub fn is_classic_edit(class: &str) -> bool {
    let class = class.to_lowercase();
    class == "edit"
        || class.starts_with("richedit")
        || class.starts_with("windowsforms10.edit")
        || class.starts_with("windowsforms10.richedit")
        || matches!(class.as_str(), "tedit" | "tmemo" | "trichedit")
}

/// What to type into a classic text box so that it holds `want`: the text,
/// and whether it goes at the end of what is there (else in place of it).
/// Its lines end as that box ends them.
pub fn typed(current: &str, want: &str) -> (String, bool) {
    let (added, at_end) = match want.strip_prefix(current) {
        Some(rest) if !current.is_empty() => (rest, true),
        _ => (want, false),
    };
    (added.replace("\r\n", "\n").replace('\n', "\r\n"), at_end)
}

/// What became of a text field that was told to hold `want`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Took {
    /// It shows the text, perhaps in its own way (a number with commas, a
    /// completed search).
    Yes,
    /// It still shows what it did before: the app ignored it.
    Nothing,
    /// Something else: typing the text again could write it twice.
    Other,
}

/// Compare a field's value after it was set with the one `before`. `added` is
/// the text that was asked for.
pub fn took(before: &str, added: &str, want: &str, now: &str) -> Took {
    // Apps disagree about line ends, hard spaces and a last empty line.
    let plain = |s: &str| {
        s.replace("\r\n", "\n")
            .replace(['\r', '\u{0B}'], "\n")
            .replace('\u{A0}', " ")
            .trim_end()
            .to_string()
    };
    let letters = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (before, want, now) = (plain(before), plain(want), plain(now));
    if now == want {
        return Took::Yes;
    }
    if now == before {
        return Took::Nothing;
    }
    let (added, now_letters) = (letters(added), letters(&now));
    // Text that was added makes the field longer; text that took the place of
    // a long address does not.
    let kept = !before.is_empty() && want.starts_with(&before);
    let enough = !kept || now_letters.len() > letters(&before).len();
    match !added.is_empty() && enough && now_letters.contains(&added) {
        true => Took::Yes,
        false => Took::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_text_boxes_are_known_by_their_class() {
        for class in [
            "Edit",
            "RICHEDIT50W",
            "RichEditD2DPT",
            "WindowsForms10.EDIT.app.0.1",
            "TMemo",
        ] {
            assert!(is_classic_edit(class), "{class}");
        }
        for class in [
            "",
            "Scintilla",
            "ComboBox",
            "Chrome_WidgetWin_1",
            "_WwG",
            "ConsoleWindowClass",
            "EditorHost",
        ] {
            assert!(!is_classic_edit(class), "{class}");
        }
    }

    #[test]
    fn what_to_type_is_what_the_field_lacks() {
        let typed = |a, b| super::typed(a, b);
        assert_eq!(typed("", "one\ntwo"), ("one\r\ntwo".into(), false));
        assert_eq!(typed("Dear Sam\r\n", "Dear Sam\r\nhello"), ("hello".into(), true));
        assert_eq!(
            typed("old name", "new name"),
            ("new name".into(), false),
            "in place of it"
        );
        assert_eq!(typed("same", "same"), (String::new(), true));
    }

    #[test]
    fn text_loses_what_only_the_app_needs() {
        let page =
            "\u{FEFF}Title\r\n\r\n\r\n  \u{A0}\r\nOne\u{A0} two\t\tthree  \rfour\u{0B}five\u{FFFC}\u{200B} six\r\n\r\n";
        assert_eq!(tidy(page, 1000).unwrap(), "Title\n\nOne two three\nfour\nfive six");
        assert_eq!(tidy(" \r\n\u{FFFC}\t\r\n", 100), None);
        assert_eq!(tidy("", 100), None);
        assert_eq!(tidy("a\u{07}b\u{07}\r", 100).unwrap(), "a b", "cells of a Word table");
    }

    #[test]
    fn code_keeps_its_indent_and_scripts_their_joiners() {
        let code = "def f(x):\r\n    if x:\r\n\treturn  1\r\n";
        assert_eq!(tidy(code, 1000).unwrap(), "def f(x):\n    if x:\n\treturn 1");
        let hindi = "\u{915}\u{94D}\u{200D}\u{937}"; // with a joiner
        assert_eq!(tidy(hindi, 100).unwrap(), hindi);
    }

    #[test]
    fn no_more_than_asked_for() {
        assert_eq!(tidy("one two three", 7).unwrap(), "one two");
        assert_eq!(tidy("one two three", 8).unwrap(), "one two", "no space at the end");
        assert_eq!(tidy("ééééé", 3).unwrap(), "ééé", "characters, not bytes");
        assert_eq!(tidy("abc", 0), None);
        assert!(ask_for(100) > 100 && ask_for(usize::MAX / 4) == 200_000);
    }

    #[test]
    fn a_long_document_starts_with_what_is_on_screen() {
        assert_eq!(
            excerpt("", "what one sees and below", 100).unwrap(),
            "what one sees and below"
        );
        assert_eq!(
            excerpt("far above\nabove", "seen", 14).unwrap(),
            "above\nseen",
            "a whole line before it"
        );
        assert_eq!(excerpt("far above", "seen", 100).unwrap(), "far above\nseen");
        assert_eq!(
            excerpt("above", "0123456789", 10).unwrap(),
            "0123456789",
            "no room for more"
        );
        assert_eq!(excerpt("only this", " \n ", 100).unwrap(), "only this");
        assert_eq!(excerpt(" ", "", 100), None);
        for max in 1..60 {
            let t = excerpt("first line\nsecond line", "third line\nfourth", max);
            assert!(t.is_none_or(|t| t.chars().count() <= max), "{max}");
        }
    }

    #[test]
    fn a_field_took_the_text_also_when_it_shows_it_its_own_way() {
        assert_eq!(took("", "hello", "hello", "hello"), Took::Yes);
        assert_eq!(took("a", "b\nc", "ab\nc", "ab\r\nc\r\n"), Took::Yes);
        assert_eq!(took("", "1234567", "1234567", "1,234,567"), Took::Yes);
        assert_eq!(
            took("", "free", "free", "freefall.example"),
            Took::Yes,
            "completed by the app"
        );
        assert_eq!(took("old", "new", "oldnew", "old"), Took::Nothing);
        assert_eq!(took("", "hello", "hello", ""), Took::Nothing);
        assert_eq!(took("", "hello", "hello", "hel"), Took::Other, "cut short");
        assert_eq!(took("hello there", "hello", "hello therehello", "hello"), Took::Other);
        assert_eq!(took("", "!!", "!!", "?"), Took::Other);
        // In the place of a longer text.
        let url = "https://example.com/a/long/one";
        assert_eq!(took(url, "cats", "cats", "cats"), Took::Yes);
        assert_eq!(took(url, "cats", "cats", "cats and dogs"), Took::Yes, "completed");
        assert_eq!(took(url, "cats", "cats", url), Took::Nothing);
        assert_eq!(took(url, "cats", "cats", ""), Took::Other);
        assert_eq!(took("cats", "cats", "cats", "cats"), Took::Yes, "what it held already");
    }
}
