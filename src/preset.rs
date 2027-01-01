//! Saved export presets: container format, encoding quality, output size, rotation, and watermark.

use serde_json::{Value, json};

use crate::convert::{
    AudioCodec, Channels, Custom, RateMode, SampleRate, SpeedPreset, VideoCodec, VideoProfile,
};
use crate::logic::Rotation;

/// Output container. The last five hold sound only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Mp4,
    Mov,
    Mkv,
    Webm,
    Avi,
    Mp3,
    M4a,
    Ogg,
    Opus,
    Mka,
}

impl OutputFormat {
    pub const ALL: [OutputFormat; 10] = [
        OutputFormat::Mp4,
        OutputFormat::Mov,
        OutputFormat::Mkv,
        OutputFormat::Webm,
        OutputFormat::Avi,
        OutputFormat::Mp3,
        OutputFormat::M4a,
        OutputFormat::Ogg,
        OutputFormat::Opus,
        OutputFormat::Mka,
    ];

    pub fn id(self) -> &'static str {
        match self {
            OutputFormat::Mp4 => "mp4",
            OutputFormat::Mov => "mov",
            OutputFormat::Mkv => "mkv",
            OutputFormat::Webm => "webm",
            OutputFormat::Avi => "avi",
            OutputFormat::Mp3 => "mp3",
            OutputFormat::M4a => "m4a",
            OutputFormat::Ogg => "ogg",
            OutputFormat::Opus => "opus",
            OutputFormat::Mka => "mka",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            OutputFormat::Mp4 => "MP4",
            OutputFormat::Mov => "MOV",
            OutputFormat::Mkv => "MKV",
            OutputFormat::Webm => "WEBM",
            OutputFormat::Avi => "AVI",
            OutputFormat::Mp3 => "MP3 (audio)",
            OutputFormat::M4a => "M4A (audio)",
            OutputFormat::Ogg => "OGG (audio)",
            OutputFormat::Opus => "OPUS (audio)",
            OutputFormat::Mka => "MKA (audio)",
        }
    }

    pub fn muxer(self) -> &'static str {
        match self {
            OutputFormat::Mp4 => "mp4",
            OutputFormat::Mov => "mov",
            OutputFormat::Mkv => "matroska",
            OutputFormat::Webm => "webm",
            OutputFormat::Avi => "avi",
            OutputFormat::Mp3 => "mp3",
            OutputFormat::M4a => "ipod",
            OutputFormat::Ogg => "ogg",
            OutputFormat::Opus => "opus",
            OutputFormat::Mka => "matroska",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }

    pub fn extension(self) -> &'static str {
        self.id()
    }

    pub fn is_audio(self) -> bool {
        matches!(
            self,
            OutputFormat::Mp3
                | OutputFormat::M4a
                | OutputFormat::Ogg
                | OutputFormat::Opus
                | OutputFormat::Mka
        )
    }
}

/// Output quality / encoding mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    FastCopy,
    High,
    Balanced,
    Compact,
}

impl Quality {
    pub const ALL: [Quality; 4] = [
        Quality::FastCopy,
        Quality::High,
        Quality::Balanced,
        Quality::Compact,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Quality::FastCopy => "copy",
            Quality::High => "high",
            Quality::Balanced => "balanced",
            Quality::Compact => "compact",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.id() == id)
    }

    pub fn is_copy(self) -> bool {
        matches!(self, Quality::FastCopy)
    }

    /// Approximate multiplier relative to the source bitrate when estimating output size.
    pub fn size_factor(self) -> f64 {
        match self {
            Quality::FastCopy => 1.0,
            Quality::High => 1.05,
            Quality::Balanced => 0.72,
            Quality::Compact => 0.42,
        }
    }

    /// Fallback bits-per-second heuristic when source file size is unavailable.
    pub fn fallback_bps(self) -> f64 {
        match self {
            Quality::FastCopy => 5_000_000.0,
            Quality::High => 6_500_000.0,
            Quality::Balanced => 3_500_000.0,
            Quality::Compact => 1_800_000.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::FastCopy => tr!("preset.quality_copy"),
            Quality::High => tr!("preset.quality_high"),
            Quality::Balanced => tr!("preset.quality_balanced"),
            Quality::Compact => tr!("preset.quality_compact"),
        }
    }
}

/// Maximum output height while preserving aspect ratio (no upscaling).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleSize {
    #[default]
    Original,
    P1080,
    P720,
    P480,
}

impl ScaleSize {
    pub const ALL: [ScaleSize; 4] = [
        ScaleSize::Original,
        ScaleSize::P1080,
        ScaleSize::P720,
        ScaleSize::P480,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ScaleSize::Original => "original",
            ScaleSize::P1080 => "1080p",
            ScaleSize::P720 => "720p",
            ScaleSize::P480 => "480p",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn max_height(self) -> Option<u32> {
        match self {
            ScaleSize::Original => None,
            ScaleSize::P1080 => Some(1080),
            ScaleSize::P720 => Some(720),
            ScaleSize::P480 => Some(480),
        }
    }

    /// FFmpeg scale filter keeping aspect ratio and even dimensions for libx264.
    pub fn filter(self) -> Option<String> {
        self.max_height().map(|h| format!("scale=-2:'min({h},ih)'"))
    }

    /// Output dimensions after applying this height cap without upscaling.
    pub fn scaled_size(self, (w, h): (u32, u32)) -> (u32, u32) {
        let even = |value: u32| (value - value % 2).max(2);
        let Some(max_h) = self.max_height() else {
            return (w, h);
        };
        if h == 0 {
            return (w, h);
        }
        if h <= max_h {
            // The export crops a small odd size down before libx264.
            return (even(w), even(h));
        }
        let ratio = max_h as f64 / h as f64;
        let new_w = ((w as f64 * ratio).round() as u32).max(2);
        // libx264 requires even width and height.
        let even_w = new_w - (new_w % 2);
        let even_h = max_h - (max_h % 2);
        (even_w.max(2), even_h.max(2))
    }

    /// Approximate size multiplier when downscaling (does not estimate upscaling).
    pub fn size_factor(self, source_height: Option<u32>) -> f64 {
        let Some(max_h) = self.max_height() else {
            return 1.0;
        };
        match source_height {
            Some(h) if h > max_h && h > 0 => ((max_h as f64 / h as f64).powi(2)).clamp(0.2, 1.0),
            Some(_) => 1.0,
            None => match self {
                ScaleSize::Original => 1.0,
                ScaleSize::P1080 => 0.85,
                ScaleSize::P720 => 0.55,
                ScaleSize::P480 => 0.30,
            },
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScaleSize::Original => tr!("preset.size_original"),
            ScaleSize::P1080 => "1080p",
            ScaleSize::P720 => "720p",
            ScaleSize::P480 => "480p",
        }
    }
}

/// Reusable export preset for batch processing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub format: OutputFormat,
    pub quality: Quality,
    pub size: ScaleSize,
    pub rotation: Rotation,
    pub apply_watermark: bool,
    /// The "Customize" settings, if they are switched on.
    pub custom: Option<Custom>,
    pub builtin: bool,
}

impl Preset {
    pub fn builtin_list() -> Vec<Preset> {
        vec![
            Preset {
                id: "builtin-fast-mp4".into(),
                name: tr!("preset.builtin_fast").into(),
                format: OutputFormat::Mp4,
                quality: Quality::FastCopy,
                size: ScaleSize::Original,
                rotation: Rotation::None,
                apply_watermark: false,
                custom: None,
                builtin: true,
            },
            Preset {
                id: "builtin-1080p".into(),
                name: tr!("preset.builtin_1080p").into(),
                format: OutputFormat::Mp4,
                quality: Quality::High,
                size: ScaleSize::P1080,
                rotation: Rotation::None,
                apply_watermark: false,
                custom: None,
                builtin: true,
            },
            Preset {
                id: "builtin-720p".into(),
                name: tr!("preset.builtin_720p").into(),
                format: OutputFormat::Mp4,
                quality: Quality::Balanced,
                size: ScaleSize::P720,
                rotation: Rotation::None,
                apply_watermark: false,
                custom: None,
                builtin: true,
            },
            Preset {
                id: "builtin-480p".into(),
                name: tr!("preset.builtin_480p").into(),
                format: OutputFormat::Mp4,
                quality: Quality::Compact,
                size: ScaleSize::P480,
                rotation: Rotation::None,
                apply_watermark: false,
                custom: None,
                builtin: true,
            },
            Preset {
                id: "builtin-mp3".into(),
                name: tr!("preset.builtin_mp3").into(),
                format: OutputFormat::Mp3,
                quality: Quality::High,
                size: ScaleSize::Original,
                rotation: Rotation::None,
                apply_watermark: false,
                custom: None,
                builtin: true,
            },
        ]
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "format": self.format.id(),
            "quality": self.quality.id(),
            "size": self.size.id(),
            "rotation": rotation_id(self.rotation),
            "apply_watermark": self.apply_watermark,
            "custom": self.custom.as_ref().map(custom_to_json),
        })
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let name = value.get("name")?.as_str()?.trim();
        if name.is_empty() {
            return None;
        }
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| slug_id(name), ToOwned::to_owned);
        Some(Preset {
            id,
            name: name.to_owned(),
            format: value
                .get("format")
                .and_then(Value::as_str)
                .and_then(OutputFormat::from_id)
                .unwrap_or_default(),
            quality: value
                .get("quality")
                .and_then(Value::as_str)
                .and_then(Quality::from_id)
                .unwrap_or_default(),
            size: value
                .get("size")
                .and_then(Value::as_str)
                .and_then(ScaleSize::from_id)
                .unwrap_or_default(),
            rotation: value
                .get("rotation")
                .and_then(Value::as_str)
                .and_then(rotation_from_id)
                .unwrap_or_default(),
            apply_watermark: value
                .get("apply_watermark")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            custom: value
                .get("custom")
                .filter(|v| v.as_object().is_some())
                .map(custom_from_json),
            builtin: false,
        })
    }
}

fn custom_to_json(c: &Custom) -> Value {
    json!({
        "video_codec": c.video_codec.id(),
        "audio_codec": c.audio_codec.id(),
        "profile": c.profile.id(),
        "speed": c.speed.id(),
        "rate_mode": c.rate_mode.id(),
        "crf": c.crf,
        "video_kbps": c.video_kbps,
        "resolution": c.resolution,
        "fps": c.fps,
        "aspect": c.aspect,
        "audio_kbps": c.audio_kbps,
        "channels": c.channels.id(),
        "sample_rate": c.sample_rate.id(),
        "params": c.params,
    })
}

/// Missing or unknown values stay at their default.
fn custom_from_json(value: &Value) -> Custom {
    let get = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
    Custom {
        video_codec: VideoCodec::from_id(get("video_codec")).unwrap_or_default(),
        audio_codec: AudioCodec::from_id(get("audio_codec")).unwrap_or_default(),
        profile: VideoProfile::from_id(get("profile")).unwrap_or_default(),
        speed: SpeedPreset::from_id(get("speed")).unwrap_or_default(),
        rate_mode: RateMode::from_id(get("rate_mode")).unwrap_or_default(),
        crf: get("crf").into(),
        video_kbps: get("video_kbps").into(),
        resolution: get("resolution").into(),
        fps: get("fps").into(),
        aspect: get("aspect").into(),
        audio_kbps: get("audio_kbps").into(),
        channels: Channels::from_id(get("channels")).unwrap_or_default(),
        sample_rate: SampleRate::from_id(get("sample_rate")).unwrap_or_default(),
        params: get("params").into(),
    }
}

pub fn slug_id(name: &str) -> String {
    let mut out = String::from("custom-");
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            for low in ch.to_lowercase() {
                out.push(low);
            }
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

fn rotation_id(rotation: Rotation) -> &'static str {
    match rotation {
        Rotation::None => "none",
        Rotation::Clockwise90 => "cw90",
        Rotation::CounterClockwise90 => "ccw90",
        Rotation::HalfTurn => "180",
    }
}

fn rotation_from_id(id: &str) -> Option<Rotation> {
    match id {
        "none" => Some(Rotation::None),
        "cw90" => Some(Rotation::Clockwise90),
        "ccw90" => Some(Rotation::CounterClockwise90),
        "180" => Some(Rotation::HalfTurn),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_preset_json() {
        let preset = Preset {
            id: "custom-social".into(),
            name: "Social 720p".into(),
            format: OutputFormat::Mov,
            quality: Quality::Balanced,
            size: ScaleSize::P720,
            rotation: Rotation::Clockwise90,
            apply_watermark: true,
            custom: Some(Custom {
                resolution: "352x288".into(),
                speed: SpeedPreset::Slow,
                ..Default::default()
            }),
            builtin: false,
        };
        let parsed = Preset::from_json(&preset.to_json()).unwrap();
        assert_eq!(parsed, preset);
    }

    #[test]
    fn scales_without_upscaling_and_keeps_even_dimensions() {
        assert_eq!(ScaleSize::P720.scaled_size((1920, 1080)), (1280, 720));
        assert_eq!(ScaleSize::P1080.scaled_size((1280, 720)), (1280, 720));
        assert_eq!(ScaleSize::P480.scaled_size((1001, 900)), (534, 480));
        assert_eq!(ScaleSize::Original.scaled_size((1920, 1080)), (1920, 1080));
        // An odd size below the cap is cropped down, like the export does.
        assert_eq!(ScaleSize::P720.scaled_size((1280, 601)), (1280, 600));
        assert_eq!(ScaleSize::P480.scaled_size((601, 400)), (600, 400));
    }

    #[test]
    fn rejects_empty_preset_name() {
        assert!(Preset::from_json(&json!({"name": "   "})).is_none());
    }
}
