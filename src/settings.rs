//! App settings, stored in `<config>/cutlet/settings.json`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::i18n::Lang;
use crate::logic;
use crate::watermark::Watermark;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub proxy: String,
    pub download_dir: PathBuf,
    pub clip_dir: PathBuf,
    /// Exact cut (re-encoding) instead of a fast cut
    pub exact: bool,
    /// Interface language; defaults to English
    pub language: Lang,
    pub watermark: Watermark,
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn config_root() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

/// The user's Downloads folder.
fn downloads() -> PathBuf {
    let home = home();
    std::fs::read_to_string(config_root().join("user-dirs.dirs"))
        .ok()
        .and_then(|content| logic::parse_user_dirs(&content, &home))
        .unwrap_or_else(|| home.join("Downloads"))
}

impl Default for Settings {
    fn default() -> Self {
        let download_dir = downloads().join("Cutlet");
        Settings {
            proxy: String::new(),
            clip_dir: download_dir.join("Clips"),
            download_dir,
            exact: false,
            language: Lang::default(),
            watermark: Watermark::default(),
        }
    }
}

/// Helper files (font and watermark text), in the user's private folder.
pub fn cache_dir() -> PathBuf {
    config_root().join("cutlet").join("cache")
}

fn file() -> PathBuf {
    config_root().join("cutlet").join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        match std::fs::read_to_string(file()) {
            Ok(text) => Self::from_json(&text, Self::default()),
            Err(_) => {
                let mut settings = Self::default();
                // Saved proxy from the previous version
                if let Ok(old) = std::fs::read_to_string(file().with_file_name("proxy")) {
                    settings.proxy = old.trim().to_owned();
                }
                settings
            }
        }
    }

    /// Missing or corrupt values stay at the default.
    fn from_json(text: &str, mut settings: Self) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return settings;
        };
        let string = |key: &str| value.get(key).and_then(Value::as_str);
        let dir = |key: &str| string(key).map(Path::new).filter(|p| p.is_absolute());
        if let Some(proxy) = string("proxy") {
            settings.proxy = proxy.to_owned();
        }
        if let Some(path) = dir("download_dir") {
            settings.download_dir = path.to_owned();
        }
        if let Some(path) = dir("clip_dir") {
            settings.clip_dir = path.to_owned();
        }
        if let Some(exact) = value.get("exact").and_then(Value::as_bool) {
            settings.exact = exact;
        }
        if let Some(language) = string("language").and_then(Lang::from_tag) {
            settings.language = language;
        }
        if let Some(mark) = value.get("watermark") {
            settings.watermark = Watermark::from_json(mark);
        }
        settings
    }

    fn to_json(&self) -> String {
        json!({
            "proxy": self.proxy,
            "download_dir": self.download_dir.to_string_lossy(),
            "clip_dir": self.clip_dir.to_string_lossy(),
            "exact": self.exact,
            "language": self.language.tag(),
            "watermark": self.watermark.to_json(),
        })
        .to_string()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = file();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_ignores_bad_values() {
        let download_dir = if cfg!(windows) {
            "D:/دانلود".into()
        } else {
            "/d/دانلود".into()
        };
        let clip_dir = if cfg!(windows) {
            "D:/c".into()
        } else {
            "/d/c".into()
        };
        let saved = Settings {
            proxy: "http://127.0.0.1:2080".into(),
            download_dir,
            clip_dir,
            exact: true,
            language: Lang::from_tag("fa").unwrap(),
            watermark: Watermark {
                text: "x".into(),
                ..Default::default()
            },
        };
        assert_eq!(
            Settings::from_json(&saved.to_json(), Settings::default()),
            saved
        );
        let kept = Settings::from_json(r#"{"download_dir":"relative","exact":"x"}"#, saved.clone());
        assert_eq!(kept, saved);
        assert_eq!(Settings::from_json("not json", saved.clone()), saved);
    }
}
