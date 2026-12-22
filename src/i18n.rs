//! Interface language. The texts are in `locales/<tag>.json`.
//!
//! To add a language: create `locales/<tag>.json` from `en.json` (along with
//! `_name` and `_direction`) and add a row to [`CATALOGS`]. The tests in this
//! file catch a missing key or placeholder.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A text direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Ltr,
    Rtl,
}

/// (BCP 47 tag, file contents). The first is the default and fallback language.
const CATALOGS: &[(&str, &str)] = &[
    ("en", include_str!("../locales/en.json")),
    ("fa", include_str!("../locales/fa.json")),
];

type Messages = HashMap<String, String>;

fn catalogs() -> &'static [Messages] {
    static PARSED: OnceLock<Vec<Messages>> = OnceLock::new();
    PARSED.get_or_init(|| {
        CATALOGS
            .iter()
            .map(|(_, json)| serde_json::from_str(json).expect("locale file is checked by tests"))
            .collect()
    })
}

/// One of the [`CATALOGS`] languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lang(usize);

impl Lang {
    pub fn all() -> impl Iterator<Item = Lang> {
        (0..CATALOGS.len()).map(Lang)
    }

    pub fn index(self) -> usize {
        self.0
    }

    /// BCP 47 tag
    pub fn tag(self) -> &'static str {
        CATALOGS[self.0].0
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::all().find(|l| l.tag() == tag)
    }

    /// The language's name in its own script
    pub fn name(self) -> &'static str {
        catalogs()[self.0]
            .get("_name")
            .map_or(self.tag(), String::as_str)
    }

    pub fn direction(self) -> Direction {
        match catalogs()[self.0].get("_direction").map(String::as_str) {
            Some("rtl") => Direction::Rtl,
            _ => Direction::Ltr,
        }
    }
}

// Messages are also built from worker threads (download, playback).
static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang.0, Ordering::Relaxed);
}

/// The text for `key` in the current language; English if it is missing.
pub fn text(key: &'static str) -> &'static str {
    let all = catalogs();
    all[CURRENT.load(Ordering::Relaxed)]
        .get(key)
        .or_else(|| all[0].get(key))
        .map_or(key, String::as_str)
}

/// Replaces the `{name}`s with their values (a single pass, so the text inside a value is left untouched).
pub fn fill(template: &str, values: &[(&str, String)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let found = values.iter().find_map(|(name, value)| {
            let after = rest[1..].strip_prefix(name)?.strip_prefix('}')?;
            Some((value, after))
        });
        match found {
            Some((value, after)) => {
                out.push_str(value);
                rest = after;
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Fixed text: `tr!("editor.start")`
#[macro_export]
macro_rules! tr {
    ($key:literal) => {
        $crate::i18n::text($key)
    };
}

/// Text with a value: `trf!("logic.days_ago", days = 3)`
#[macro_export]
macro_rules! trf {
    ($key:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::text($key),
            &[$((stringify!($name), $value.to_string())),*],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<_> = text
            .split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}'))
            .map(|(name, _)| name)
            // There is no `\u{...}` in JSON; every `{}` here is a placeholder.
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn every_language_is_complete() {
        let all = catalogs();
        for (lang, messages) in Lang::all().zip(all) {
            let mut keys: Vec<_> = messages.keys().collect();
            let mut expected: Vec<_> = all[0].keys().collect();
            keys.sort();
            expected.sort();
            assert_eq!(keys, expected, "{}", lang.tag());
            for (key, value) in messages {
                assert_eq!(
                    placeholders(value),
                    placeholders(&all[0][key]),
                    "{} {key}",
                    lang.tag()
                );
            }
        }
    }

    /// Every key used in the code must be in the English file.
    #[test]
    fn every_used_key_exists() {
        fn walk(dir: &std::path::Path) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path);
                    continue;
                }
                if path.ends_with("i18n.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                for call in source
                    .split("tr!(")
                    .skip(1)
                    .chain(source.split("trf!(").skip(1))
                {
                    if let Some(key) = call.trim_start().strip_prefix('"') {
                        let key = key.split('"').next().unwrap();
                        assert!(catalogs()[0].contains_key(key), "{key} in {path:?}");
                    }
                }
            }
        }
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }

    #[test]
    fn fills_once() {
        let values = [("a", "{b}".to_string()), ("b", "x".to_string())];
        assert_eq!(fill("{a} {b} {c}", &values), "{b} x {c}");
    }
}
