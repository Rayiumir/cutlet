//! App settings, stored in `<config>/cutlet/settings.json`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::i18n::Lang;
use crate::logic;
use crate::watermark::Watermark;

/// How the light/dark appearance is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    fn id(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub download_dir: PathBuf,
    pub clip_dir: PathBuf,
    /// Exact cut (re-encoding) instead of a fast cut
    pub exact: bool,
    /// The requested appearance: light, dark, or follow the system.
    pub appearance: Appearance,
    /// Whether the interface uses the dark appearance (resolved from `appearance` and the system).
    pub dark_mode: bool,
    /// Interface language; defaults to English
    pub language: Lang,
    pub watermark: Watermark,
    /// No update pop-up before this time (seconds since 1970).
    pub remind_after: u64,
    /// Whether the "FFmpeg is installed" notice has already been shown.
    pub ffmpeg_notice_shown: bool,
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether ffmpeg and ffprobe are available on `PATH`.
pub fn ffmpeg_installed() -> bool {
    let ok = |bin: &str| {
        std::process::Command::new(bin)
            .arg("-version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    ok("ffmpeg") && ok("ffprobe")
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
            clip_dir: download_dir.join("Clips"),
            download_dir,
            exact: false,
            appearance: Appearance::default(),
            dark_mode: false,
            language: Lang::default(),
            watermark: Watermark::default(),
            remind_after: 0,
            ffmpeg_notice_shown: false,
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
            Err(_) => Self::default(),
        }
    }

    /// Missing or corrupt values stay at the default.
    fn from_json(text: &str, mut settings: Self) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return settings;
        };
        let string = |key: &str| value.get(key).and_then(Value::as_str);
        let dir = |key: &str| string(key).map(Path::new).filter(|p| logic::is_absolute(p));
        if let Some(path) = dir("download_dir") {
            settings.download_dir = path.to_owned();
        }
        if let Some(path) = dir("clip_dir") {
            settings.clip_dir = path.to_owned();
        }
        if let Some(exact) = value.get("exact").and_then(Value::as_bool) {
            settings.exact = exact;
        }
        if let Some(dark_mode) = value.get("dark_mode").and_then(Value::as_bool) {
            settings.dark_mode = dark_mode;
        }
        if let Some(appearance) = string("appearance").and_then(Appearance::from_id) {
            settings.appearance = appearance;
        }
        if let Some(language) = string("language").and_then(Lang::from_tag) {
            settings.language = language;
        }
        if let Some(mark) = value.get("watermark") {
            settings.watermark = Watermark::from_json(mark);
        }
        if let Some(time) = value.get("remind_after").and_then(Value::as_u64) {
            settings.remind_after = time;
        }
        if let Some(shown) = value.get("ffmpeg_notice_shown").and_then(Value::as_bool) {
            settings.ffmpeg_notice_shown = shown;
        }
        settings
    }

    fn to_json(&self) -> String {
        json!({
            "download_dir": self.download_dir.to_string_lossy(),
            "clip_dir": self.clip_dir.to_string_lossy(),
            "exact": self.exact,
            "dark_mode": self.dark_mode,
            "appearance": self.appearance.id(),
            "language": self.language.tag(),
            "watermark": self.watermark.to_json(),
            "remind_after": self.remind_after,
            "ffmpeg_notice_shown": self.ffmpeg_notice_shown,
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
        let saved = Settings {
            download_dir: "/d/دانلود".into(),
            clip_dir: "/d/c".into(),
            exact: true,
            appearance: Appearance::default(),
            dark_mode: true,
            language: Lang::from_tag("fa").unwrap(),
            watermark: Watermark {
                text: "x".into(),
                ..Default::default()
            },
            remind_after: 1_800_000_000,
            ffmpeg_notice_shown: false,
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
