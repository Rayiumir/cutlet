//! Watermark: image logo or text, using the same ffmpeg filter for preview and output.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::jobs::{last_line, spawn_error, tool, write_atomic};

pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

pub fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|i| i.eq_ignore_ascii_case(e)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    None,
    Image,
    Text,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
    Center,
    /// Custom position (dragged with the mouse): in thousandths of the free horizontal and vertical space, so independent
    /// of the video resolution and the watermark size, and it always stays inside the frame.
    Custom {
        x: u16,
        y: u16,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::None, Kind::Image, Kind::Text];

    fn id(self) -> &'static str {
        match self {
            Kind::None => "none",
            Kind::Image => "image",
            Kind::Text => "text",
        }
    }
}

impl Position {
    /// Preset positions; the menu shows "Custom" after these.
    pub const PRESETS: [Position; 5] = [
        Position::TopLeft,
        Position::TopRight,
        Position::BottomLeft,
        Position::BottomRight,
        Position::Center,
    ];

    fn id(self) -> &'static str {
        match self {
            Position::TopLeft => "top-left",
            Position::TopRight => "top-right",
            Position::BottomLeft => "bottom-left",
            Position::BottomRight => "bottom-right",
            Position::Center => "center",
            Position::Custom { .. } => "custom",
        }
    }

    /// The watermark's top-left corner, in video pixels.
    pub fn place(self, video: (u32, u32), item: (u32, u32)) -> (i32, i32) {
        let margin = (video.0.min(video.1) as f32 * 0.03).round() as i32;
        let free = (
            video.0 as i32 - item.0 as i32,
            video.1 as i32 - item.1 as i32,
        );
        let middle = (free.0 / 2, free.1 / 2);
        match self {
            Position::TopLeft => (margin, margin),
            Position::TopRight => (free.0 - margin, margin),
            Position::BottomLeft => (margin, free.1 - margin),
            Position::BottomRight => (free.0 - margin, free.1 - margin),
            Position::Center => middle,
            Position::Custom { x, y } => {
                let part = |free: i32, at: u16| free.max(0) as f32 * f32::from(at) / 1000.0;
                (
                    part(free.0, x).round() as i32,
                    part(free.1, y).round() as i32,
                )
            }
        }
    }

    /// Custom position measured from the top-left corner; outside the frame it snaps to the edge.
    pub fn at(corner: (f32, f32), video: (u32, u32), item: (u32, u32)) -> Position {
        let part = |at: f32, video: u32, item: u32| {
            let free = video.saturating_sub(item).max(1) as f32;
            (at / free * 1000.0).round().clamp(0.0, 1000.0) as u16
        };
        Position::Custom {
            x: part(corner.0, video.0, item.0),
            y: part(corner.1, video.1, item.1),
        }
    }
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Small, Size::Medium, Size::Large];

    fn id(self) -> &'static str {
        match self {
            Size::Small => "small",
            Size::Medium => "medium",
            Size::Large => "large",
        }
    }

    /// (logo width, font size) relative to the shorter side of the video
    fn scale(self) -> (f32, f32) {
        match self {
            Size::Small => (0.12, 0.035),
            Size::Medium => (0.20, 0.055),
            Size::Large => (0.32, 0.085),
        }
    }
}

pub const OPACITIES: [u8; 4] = [100, 75, 50, 25];

#[derive(Clone, Debug, PartialEq)]
pub struct Watermark {
    pub kind: Kind,
    pub image: String,
    pub text: String,
    pub position: Position,
    pub size: Size,
    /// Percent
    pub opacity: u8,
    /// Seconds between position changes; 0 means the watermark stays in one place.
    pub interval: f64,
}

impl Default for Watermark {
    fn default() -> Self {
        Watermark {
            kind: Kind::None,
            image: String::new(),
            text: String::new(),
            position: Position::default(),
            size: Size::default(),
            opacity: 75,
            interval: 0.0,
        }
    }
}

/// Ready-made watermark image: RGBA with straight alpha. The preview and the output both use
/// it.
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The watermark ready for ffmpeg output: the second input and its position.
///
/// `x`/`y` are ffmpeg overlay expressions: plain numbers for a fixed position, or a
/// time-varying expression when the position changes every `interval` seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overlay {
    file: PathBuf,
    size: (u32, u32),
    /// The overlay's horizontal position expression.
    pub x: String,
    /// The overlay's vertical position expression.
    pub y: String,
}

impl Overlay {
    /// The overlay's image size, in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The raw RGBA image ffmpeg reads.
    pub fn file(&self) -> &Path {
        &self.file
    }
}

/// Escaping an option value inside the filter graph (two levels, per the ffmpeg docs).
fn escape(value: &str) -> String {
    let level = |text: &str, special: &[char]| {
        let mut out = String::new();
        for c in text.chars() {
            if special.contains(&c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let option = level(value, &['\\', '\'', ':']);
    level(&option, &['\\', '\'', '[', ']', ',', ';'])
}

impl Watermark {
    /// Checks the input. `Ok(false)` means the watermark is off.
    pub fn validate(&self) -> Result<bool, String> {
        match self.kind {
            Kind::None => return Ok(false),
            Kind::Image => {
                let path = Path::new(self.image.trim());
                if self.image.trim().is_empty() {
                    return Err(tr!("watermark.no_image").into());
                }
                if !(path.is_absolute() && path.is_file() && is_image_file(path)) {
                    return Err(tr!("watermark.bad_image").into());
                }
            }
            Kind::Text if self.text.trim().is_empty() => {
                return Err(tr!("watermark.no_text").into());
            }
            Kind::Text => {}
        }
        Ok(true)
    }

    /// The watermark image sized proportionally to the video. `None` means off.
    pub fn render(&self, video: (u32, u32), cache: &Path) -> Result<Option<Sprite>, String> {
        if !self.validate()? {
            return Ok(None);
        }
        let failed = |e: String| trf!("watermark.prepare_failed", e = e);
        let short = video.0.min(video.1) as f32;
        let (logo, letters) = self.size.scale();
        let alpha = f32::from(self.opacity.min(100)) / 100.0;
        let sprite = if self.kind == Kind::Image {
            let width = (short * logo).round().max(2.0) as u32;
            let filter = format!("scale={width}:-1,format=rgba,colorchannelmixer=aa={alpha:.2}");
            let rgba =
                render_frame(&["-i", self.image.trim(), "-vf", &filter], "rgba").map_err(failed)?;
            let height = (rgba.len() / (width as usize * 4)) as u32;
            Sprite {
                width,
                height,
                rgba,
            }
        } else {
            let size = (short * letters).round().max(8.0) as u32;
            let (font, text) =
                write_text_files(cache, self.text.trim()).map_err(|e| failed(e.to_string()))?;
            let border = (size / 16).max(1);
            let (width, height) = (video.0, size * 3);
            // drawtext produces no alpha; the text is drawn on black and on white, and the alpha is derived
            // from the difference between them.
            let layer = |background: &str| {
                format!(
                    "color=c={background}:s={width}x{height},format=rgb24,\
                     drawtext=fontfile={}:textfile={}:expansion=none:fontsize={size}:\
                     fontcolor=white@{alpha:.2}:borderw={border}:bordercolor=black@{:.2}:\
                     x={size}/2:y={size}",
                    escape(&font.to_string_lossy()),
                    escape(&text.to_string_lossy()),
                    alpha * 0.6,
                )
            };
            let graph = format!("{}[b];{}[w];[b][w]vstack", layer("black"), layer("white"));
            let both = render_frame(&["-filter_complex", &graph], "rgb24").map_err(failed)?;
            matte(&both, width, height).ok_or_else(|| failed("empty text".into()))?
        };
        if sprite.height == 0 || sprite.rgba.len() != (sprite.width * sprite.height * 4) as usize {
            return Err(failed("unexpected image size".into()));
        }
        Ok(Some(sprite))
    }

    /// Puts the image on disk for ffmpeg and calculates its position.
    pub fn overlay(&self, video: (u32, u32), cache: &Path) -> Result<Option<Overlay>, String> {
        let Some(sprite) = self.render(video, cache)? else {
            return Ok(None);
        };
        let file = cache.join("watermark.rgba");
        std::fs::create_dir_all(cache)
            .and_then(|()| write_atomic(&file, &sprite.rgba))
            .map_err(|e| trf!("watermark.prepare_failed", e = e))?;
        let size = (sprite.width, sprite.height);
        let (x, y) = if self.interval > 0.0 {
            self.interval_coordinates(video, size)
        } else {
            let at = self.position.place(video, size);
            (at.0.to_string(), at.1.to_string())
        };
        Ok(Some(Overlay { file, size, x, y }))
    }

    /// The preset a moving watermark starts from: the chosen one, or the nearest one to a
    /// custom position.
    fn first_preset(&self, video: (u32, u32), item: (u32, u32)) -> usize {
        if let Position::Custom { x, y } = self.position {
            let (cx, cy) = Position::Custom { x, y }.place(video, item);
            let mut best = (0usize, i64::MAX);
            for (index, preset) in Position::PRESETS.iter().enumerate() {
                let (px, py) = preset.place(video, item);
                let distance = i64::from(px - cx).pow(2) + i64::from(py - cy).pow(2);
                if distance < best.1 {
                    best = (index, distance);
                }
            }
            return best.0;
        }
        Position::PRESETS
            .iter()
            .position(|p| *p == self.position)
            .unwrap_or(0)
    }

    /// Where the watermark is `seconds` after the start of the clip.
    pub fn position_at(&self, seconds: f64, video: (u32, u32), item: (u32, u32)) -> Position {
        if self.interval <= 0.0 {
            return self.position;
        }
        let step = (seconds.max(0.0) / self.interval) as usize;
        Position::PRESETS[(self.first_preset(video, item) + step) % Position::PRESETS.len()]
    }

    /// ffmpeg overlay x/y expressions that follow [`Watermark::position_at`].
    fn interval_coordinates(&self, video: (u32, u32), item: (u32, u32)) -> (String, String) {
        let count = Position::PRESETS.len();
        let index = format!(
            "mod(floor(t/{})+{},{count})",
            self.interval,
            self.first_preset(video, item)
        );
        let mut x = Vec::with_capacity(count);
        let mut y = Vec::with_capacity(count);
        for (i, preset) in Position::PRESETS.iter().enumerate() {
            let (px, py) = preset.place(video, item);
            x.push(format!("eq({index},{i})*({px})"));
            y.push(format!("eq({index},{i})*({py})"));
        }
        (x.join("+"), y.join("+"))
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.id(),
            "image": self.image,
            "text": self.text,
            "position": self.position.id(),
            "x": match self.position { Position::Custom { x, .. } => x, _ => 0 },
            "y": match self.position { Position::Custom { y, .. } => y, _ => 0 },
            "size": self.size.id(),
            "opacity": self.opacity,
            "interval": self.interval,
        })
    }

    /// Missing or unknown values stay at the default.
    pub fn from_json(value: &Value) -> Self {
        let mut mark = Watermark::default();
        let string = |key: &str| value.get(key).and_then(Value::as_str);
        if let Some(kind) = Kind::ALL
            .into_iter()
            .find(|k| Some(k.id()) == string("kind"))
        {
            mark.kind = kind;
        }
        let per_mille = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .map_or(0, |v| v.min(1000) as u16)
        };
        if let Some(position) = Position::PRESETS
            .into_iter()
            .find(|p| Some(p.id()) == string("position"))
        {
            mark.position = position;
        } else if string("position") == Some("custom") {
            mark.position = Position::Custom {
                x: per_mille("x"),
                y: per_mille("y"),
            };
        }
        if let Some(size) = Size::ALL
            .into_iter()
            .find(|s| Some(s.id()) == string("size"))
        {
            mark.size = size;
        }
        mark.image = string("image").unwrap_or_default().to_owned();
        mark.text = string("text").unwrap_or_default().to_owned();
        if let Some(opacity) = value.get("opacity").and_then(Value::as_u64) {
            mark.opacity = opacity.clamp(1, 100) as u8;
        }
        if let Some(interval) = value.get("interval").and_then(Value::as_f64) {
            mark.interval = interval.max(0.0);
        }
        mark
    }
}

/// A raw frame from ffmpeg.
fn render_frame(args: &[&str], pixel_format: &str) -> Result<Vec<u8>, String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let out = std::process::Command::new(&bin)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(args)
        .args([
            "-frames:v",
            "1",
            "-pix_fmt",
            pixel_format,
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if out.status.success() && !out.stdout.is_empty() {
        Ok(out.stdout)
    } else {
        Err(last_line(&out.stderr))
    }
}

/// Builds an RGBA image from two RGB renders (top on black, bottom on white) and trims the
/// empty margin.
fn matte(both: &[u8], width: u32, height: u32) -> Option<Sprite> {
    let (w, h) = (width as usize, height as usize);
    if both.len() != w * h * 6 {
        return None;
    }
    let (black, white) = both.split_at(w * h * 3);
    let mut rgba = vec![0u8; w * h * 4];
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for i in 0..w * h {
        let (b, wt) = (&black[i * 3..i * 3 + 3], &white[i * 3..i * 3 + 3]);
        let difference: u32 = (0..3).map(|c| u32::from(wt[c].saturating_sub(b[c]))).sum();
        let alpha = 255 - (difference / 3).min(255);
        if alpha <= 2 {
            continue;
        }
        for c in 0..3 {
            rgba[i * 4 + c] = (u32::from(b[c]) * 255 / alpha).min(255) as u8;
        }
        rgba[i * 4 + 3] = alpha as u8;
        let (x, y) = (i % w, i / w);
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
    }
    if right == 0 {
        return None;
    }
    let mut cropped = Vec::with_capacity((right - left) * (bottom - top) * 4);
    for y in top..bottom {
        cropped.extend_from_slice(&rgba[(y * w + left) * 4..(y * w + right) * 4]);
    }
    Some(Sprite {
        width: (right - left) as u32,
        height: (bottom - top) as u32,
        rgba: cropped,
    })
}

/// Puts the app's bundled font (Vazirmatn, for Persian and Latin) and the watermark text on disk.
fn write_text_files(cache: &Path, text: &str) -> std::io::Result<(PathBuf, PathBuf)> {
    const FONT: &[u8] = include_bytes!("../assets/Vazirmatn-SemiBold.ttf");
    std::fs::create_dir_all(cache)?;
    let font = cache.join("watermark-font.ttf");
    if std::fs::metadata(&font).map_or(true, |m| m.len() != FONT.len() as u64) {
        write_atomic(&font, FONT)?;
    }
    let text_file = cache.join("watermark.txt");
    write_atomic(&text_file, text.as_bytes())?;
    Ok((font, text_file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_stay_inside_and_round_trip() {
        let (video, item) = ((1920, 1080), (200, 100));
        assert_eq!(Position::BottomRight.place(video, item), (1688, 948));
        assert_eq!(Position::Center.place(video, item), (860, 490));
        let dragged = Position::at((430.0, 245.0), video, item);
        assert_eq!(dragged, Position::Custom { x: 250, y: 250 });
        assert_eq!(dragged.place(video, item), (430, 245));
        // Dragging outside snaps to the edge
        let outside = Position::at((-50.0, 5000.0), video, item);
        assert_eq!(outside.place(video, item), (0, 980));
        let mark = Watermark {
            kind: Kind::Image,
            image: "/l/o.png".into(),
            position: dragged,
            opacity: 50,
            ..Default::default()
        };
        assert_eq!(Watermark::from_json(&mark.to_json()), mark);
        assert_eq!(Watermark::from_json(&json!("x")), Watermark::default());
        assert_eq!(escape("C:\\a,b"), "C\\\\:\\\\\\\\a\\,b");
        assert_eq!(Watermark::default().validate(), Ok(false));
    }

    #[test]
    fn matte_recovers_alpha_and_crops() {
        // 2×1: first pixel empty, second semi-transparent white
        let both = [0, 0, 0, 128, 128, 128, 255, 255, 255, 255, 255, 255];
        let sprite = matte(&both, 2, 1).unwrap();
        assert_eq!((sprite.width, sprite.height), (1, 1));
        assert_eq!(sprite.rgba, [255, 255, 255, 128]);
    }

    /// A moving watermark starts from the spot nearest to a custom position.
    #[test]
    fn a_moving_watermark_starts_near_the_custom_spot() {
        let (video, item) = ((1920, 1080), (200, 100));
        let mark = |position: Position| Watermark {
            kind: Kind::Text,
            text: "x".into(),
            position,
            interval: 5.0,
            ..Default::default()
        };
        // TopRight is the second preset.
        assert_eq!(
            mark(Position::TopRight).position_at(0.0, video, item),
            Position::TopRight
        );
        assert_eq!(
            mark(Position::TopRight).position_at(6.0, video, item),
            Position::BottomLeft
        );
        // A custom spot at the top edge, far right, starts like TopRight.
        assert_eq!(
            mark(Position::Custom { x: 1000, y: 0 }).position_at(0.0, video, item),
            Position::TopRight
        );
        // A custom spot at the middle starts like Center.
        assert_eq!(
            mark(Position::Custom { x: 500, y: 500 }).position_at(0.0, video, item),
            Position::Center
        );
    }
}
