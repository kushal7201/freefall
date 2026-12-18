//! The environment of a program the app starts. It may hold API keys and the
//! brain's token, so every copy made here is overwritten when it is dropped.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

/// Names are kept as they were written and compared without case, as Windows
/// does.
#[derive(Default)]
pub struct Environment {
    vars: BTreeMap<String, (OsString, OsString)>,
}

impl Environment {
    /// What this program was started with: the user's own.
    pub fn inherited() -> Environment {
        Environment::of(std::env::vars_os())
    }

    pub fn of<N: Into<OsString>, V: Into<OsString>>(vars: impl IntoIterator<Item = (N, V)>) -> Environment {
        let mut env = Environment::default();
        for (name, value) in vars {
            env.put(name.into(), value.into());
        }
        env
    }

    fn put(&mut self, name: OsString, value: OsString) {
        let key = name.to_string_lossy().to_uppercase();
        if let Some((_, old)) = self.vars.insert(key, (name, value)) {
            wipe(old.into_encoded_bytes());
        }
    }

    pub fn set(&mut self, name: &str, value: impl Into<OsString>) {
        self.put(name.into(), value.into());
    }

    /// A variable with nothing in it counts as not set.
    pub fn get(&self, name: &str) -> Option<&OsStr> {
        let (_, value) = self.vars.get(&name.to_uppercase())?;
        (!value.is_empty()).then_some(value)
    }

    /// Drops every variable whose name (in capitals) `gone` picks.
    pub fn remove(&mut self, gone: impl Fn(&str) -> bool) {
        let names: Vec<String> = self.vars.keys().filter(|k| gone(k)).cloned().collect();
        for name in names {
            if let Some((_, value)) = self.vars.remove(&name) {
                wipe(value.into_encoded_bytes());
            }
        }
    }

    /// Sorted by name, as Windows wants it.
    pub fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.vars
            .values()
            .map(|(name, value)| (name.as_os_str(), value.as_os_str()))
    }
}

impl Drop for Environment {
    fn drop(&mut self) {
        self.remove(|_| true);
    }
}

/// Overwrites a secret before its memory is given back.
pub fn wipe<T: Copy + Default>(mut secret: Vec<T>) {
    let all = secret.capacity();
    secret.clear();
    secret.resize(all, T::default());
    // The compiler may not skip a write that somebody looks at.
    std::hint::black_box(&mut secret);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_no_case_and_nothing_is_not_set() {
        let mut env = Environment::of([("Path", "a"), ("OLLAMA_HOST", ""), ("ünï", "é")]);
        env.set("PATH", "b");
        assert_eq!(env.get("path"), Some(OsStr::new("b")));
        assert_eq!(env.get("OLLAMA_HOST"), None);
        assert_eq!(env.get("ÜNÏ"), Some(OsStr::new("é")));
        assert_eq!(env.iter().count(), 3, "one Path, not two");
        env.remove(|name| name.starts_with("OLLAMA") || name == "PATH");
        assert_eq!(env.iter().map(|(n, _)| n.to_owned()).collect::<Vec<_>>(), ["ünï"]);
    }
}
