//! Pages of Windows Settings by name: "Bluetooth settings", "Settings >
//! Colors", "wallpaper settings". The table is the brain's
//! (`src/freefall/settings_pages.json`): Microsoft's public `ms-settings:`
//! addresses with the names people use for them.
//!
//! Only an address of the table is ever opened. One that comes from outside is
//! refused like every other scheme ([`crate::links`]). Pure.

use std::sync::OnceLock;

use serde_json::Value;

use crate::apps::{misspelt, one_of, words};

/// One page of the Settings app.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    /// Its title, as Settings shows it.
    pub name: String,
    pub uri: String,
    /// Other names people use, written together: "screenresolution".
    also: Vec<String>,
    /// Switches and controls on it, written together.
    has: Vec<String>,
    /// The first Windows build that has the page, 0 when all have it.
    min: u32,
}

/// How a name asks for a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// It says settings ("Bluetooth settings", "Settings > Bluetooth").
    Settings(&'static Page),
    /// It is the page's title and nothing else ("Bluetooth"): an app that has
    /// this name comes first.
    Title(&'static Page),
}

/// Titles that mean something else when they stand alone: the Start menu, and
/// the app that connects to another computer.
const NOT_ALONE: &str = "start remotedesktop";

/// Every page, in the order of the table.
pub fn pages() -> &'static [Page] {
    static PAGES: OnceLock<Vec<Page>> = OnceLock::new();
    PAGES.get_or_init(|| read(include_str!("../../../src/freefall/settings_pages.json")))
}

fn read(table: &str) -> Vec<Page> {
    let table: Value = serde_json::from_str(table).unwrap_or_default(); // a test reads the real one
    let page = |p: &Value| {
        let text = |key: &str| p[key].as_str().map(str::to_string);
        let list = |key: &str| {
            let names = p[key].as_array().into_iter().flatten().filter_map(Value::as_str);
            names.map(together).collect()
        };
        Some(Page {
            name: text("name")?,
            uri: text("uri")?,
            also: list("also"),
            has: list("has"),
            min: p["min"].as_u64().unwrap_or(0) as u32,
        })
    };
    table.as_array().into_iter().flatten().filter_map(page).collect()
}

/// A name as it is compared: "Wi-Fi", "wifi" and "wi fi" are the same.
fn together(name: &str) -> String {
    words(name).concat()
}

/// The page `name` asks for, on this build of Windows. None for anything else,
/// the Settings app itself among it.
pub fn find(name: &str, build: u32) -> Option<Asked> {
    let here = |p: &&'static Page| p.min <= build;
    let parts: Vec<&str> = name
        .split(['>', '›', '»', '→', '/', '\\', '|'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if let [first, path @ ..] = &parts[..]
        && !path.is_empty()
        && one_of(
            "settings windowssettings systemsettings pcsettings settingsapp",
            &together(first),
        )
    {
        // "Settings > Ease of Access > Display" is not the first Display.
        let deepest = (0..path.len()).rev().find_map(|i| {
            let both = (i > 0).then(|| format!("{} {}", path[i - 1], path[i]));
            let page = both.and_then(|b| named(&together(&b))).or_else(|| said(path[i]));
            page.or_else(|| switch(&together(path[i])))
        });
        return deepest.filter(here).map(Asked::Settings);
    }
    if let [_] = parts[..] {
        let key = together(name);
        let title = pages().iter().find(|p| together(&p.name) == key);
        if let Some(page) = title.filter(here).filter(|_| !one_of(NOT_ALONE, &key)) {
            return Some(Asked::Title(page));
        }
        let asked = words(name);
        if matches!(asked.last().map(String::as_str), Some("settings" | "setting" | "page")) {
            return said(name).filter(here).map(Asked::Settings);
        }
    }
    None
}

/// The page of "the wallpaper settings page": the words that are not its name
/// taken off, a small spelling mistake allowed.
fn said(name: &str) -> Option<&'static Page> {
    let mut rest = words(name);
    let mut tried = Vec::new();
    while !rest.is_empty() {
        let key = rest.concat();
        if let Some(page) = named(&key) {
            return Some(page);
        }
        tried.push(key);
        let last = rest[rest.len() - 1].as_str();
        if matches!(last, "settings" | "setting" | "page") {
            rest.pop();
        } else if matches!(rest[0].as_str(), "the" | "my" | "windows" | "pc") {
            rest.remove(0);
        } else {
            break;
        }
    }
    let plain = tried.last()?;
    let close = |p: &&Page| misspelt(plain, &together(&p.name)) || p.also.iter().any(|a| misspelt(plain, a));
    switch(plain).or_else(|| pages().iter().find(close))
}

/// The page with this title, else the one with this other name.
fn named(key: &str) -> Option<&'static Page> {
    let title = pages().iter().find(|p| together(&p.name) == key);
    title.or_else(|| pages().iter().find(|p| p.also.iter().any(|a| a == key)))
}

/// The page with a switch of this name.
fn switch(key: &str) -> Option<&'static Page> {
    pages().iter().find(|p| p.has.iter().any(|h| h == key))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEN: u32 = 19045;
    const NEWEST: u32 = u32::MAX;

    fn page(name: &str) -> String {
        page_on(name, TEN)
    }

    fn page_on(name: &str, build: u32) -> String {
        match find(name, build) {
            Some(Asked::Settings(p)) => p.name.clone(),
            Some(Asked::Title(p)) => format!("title {}", p.name),
            None => "none".into(),
        }
    }

    #[test]
    fn the_table_is_whole_and_no_name_is_claimed_twice() {
        let raw = include_str!("../../../src/freefall/settings_pages.json");
        let raw: Value = serde_json::from_str(raw).expect("valid JSON");
        assert_eq!(
            pages().len(),
            raw.as_array().unwrap().len(),
            "every entry has a name and an address"
        );
        assert!(pages().len() >= 70);
        let (mut names, mut addresses, mut switches) = (Vec::new(), Vec::new(), Vec::new());
        for p in pages() {
            let path = p
                .uri
                .strip_prefix("ms-settings:")
                .unwrap_or_else(|| panic!("{}", p.uri));
            assert!(
                path.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') && !path.is_empty(),
                "{}",
                p.uri
            );
            assert!(
                (2..=8).contains(&p.also.len()),
                "{}: {} other names",
                p.name,
                p.also.len()
            );
            names.push(together(&p.name));
            names.extend(p.also.iter().cloned());
            addresses.push(p.uri.clone());
            switches.extend(p.has.iter().cloned());
        }
        for (what, list) in [("name", names), ("address", addresses), ("switch", switches)] {
            let mut sorted = list.clone();
            sorted.sort();
            sorted.dedup();
            for one in &sorted {
                assert!(
                    !one.is_empty() && list.iter().filter(|l| *l == one).count() == 1,
                    "{what} {one} twice"
                );
            }
        }
        // Their words are found again: none ends in a word that is taken off.
        for p in raw.as_array().unwrap() {
            for also in p["also"].as_array().unwrap() {
                let also = also.as_str().unwrap();
                assert_eq!(also, also.to_lowercase());
                for said in [format!("{also} settings"), format!("the {also} page")] {
                    assert_eq!(page_on(&said, NEWEST), p["name"].as_str().unwrap(), "{said}");
                }
            }
        }
    }

    #[test]
    fn every_title_is_found_in_each_form() {
        for p in pages().iter().filter(|p| p.min <= TEN) {
            assert_eq!(page(&format!("{} settings", p.name)), p.name);
            assert_eq!(page(&format!("Settings > {}", p.name)), p.name);
            assert_eq!(
                page(&format!("Settings > Some Group > {}", p.name.to_uppercase())),
                p.name
            );
            let alone = page(&p.name);
            match one_of(NOT_ALONE, &together(&p.name)) {
                true => assert_eq!(alone, "none"),
                false => assert_eq!(alone, format!("title {}", p.name)),
            }
        }
    }

    #[test]
    fn people_find_the_page_however_they_say_it() {
        for (name, want) in [
            ("Bluetooth settings", "Bluetooth"),
            ("the bluetooth settings page", "Bluetooth"),
            ("Windows Bluetooth settings", "Bluetooth"),
            ("blutooth settings", "Bluetooth"),
            ("Settings > Bluetooth", "Bluetooth"),
            ("Settings > Devices > Bluetooth & other devices", "Bluetooth"),
            ("Windows Settings › Wi-Fi", "Wi-Fi"),
            ("wifi settings", "Wi-Fi"),
            ("wallpaper settings", "Background"),
            ("mouse speed settings", "Mouse"),
            ("display settings", "Display"),
            ("Settings > System > Display", "Display"),
            ("Settings > Ease of Access > Display", "Text size"),
            ("Settings > Personalization > Colors > Transparency effects", "Colors"),
            ("Settings/Sound", "Sound"),
            ("dark mode settings", "Colors"),
            ("transparency effects settings", "Colors"),
            ("night light settings", "Night light"),
            ("windows update settings", "Windows Update"),
            ("sync your settings", "title Sync your settings"),
            ("start menu settings", "Start"),
            ("date and time settings", "Date & time"),
        ] {
            assert_eq!(page(name), want, "{name}");
        }
    }

    #[test]
    fn other_names_are_not_pages() {
        for name in [
            "Settings",
            "settings page",
            "Settings >",
            "Settings > No such page",
            "wallpaper",
            "start menu",
            "Start",
            "Remote Desktop",
            "Chrome settings",
            "Notepad",
            "page",
            "",
            ">",
            "ms-settings:bluetooth",
            "System > Display",
        ] {
            assert_eq!(page(name), "none", "{name}");
        }
    }

    #[test]
    fn a_page_of_a_newer_windows_is_not_offered() {
        assert_eq!(find("visual effects settings", TEN), None);
        assert!(matches!(find("visual effects settings", 22000), Some(Asked::Settings(p)) if p.min == 22000));
    }
}
