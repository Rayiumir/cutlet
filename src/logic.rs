//! The app's pure logic (no UI and no process execution) so it can be fully tested.

use std::path::{Path, PathBuf};

use crate::preset::{OutputFormat, Quality, ScaleSize};
use crate::watermark::Overlay;

/// seconds -> `HH:MM:SS`
pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0).floor() as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Converts Persian and Arabic digits to Latin (for the Persian keyboard).
fn latin_digits(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            _ => c,
        })
        .collect()
}

/// `90`, `25:29`, `1:02:03` or `1:02:03.5` -> seconds
pub fn parse_time(input: &str) -> Option<f64> {
    let input = latin_digits(input.trim());
    let parts: Vec<&str> = input.split(':').collect();
    if input.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut total = 0.0;
    for (i, part) in parts.iter().enumerate() {
        let value: f64 = part.parse().ok()?;
        let last = i + 1 == parts.len();
        let bad = !value.is_finite()
            || value < 0.0
            || (!last && value.fract() != 0.0)
            || (i > 0 && value >= 60.0);
        if bad {
            return None;
        }
        total = total * 60.0 + value;
    }
    Some(total)
}

/// Extensions that the editor and library recognize.
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "mov", "ts", "m4v", "flv", "avi"];

pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.iter().any(|v| v.eq_ignore_ascii_case(e)))
}

/// `XDG_DOWNLOAD_DIR` from the `user-dirs.dirs` file (the folder name may be localized).
/// Absolute on every platform: drive-absolute (`C:\...`, `\\server\...`) or
/// root-relative (`/data/dl`), which Rust treats as non-absolute on Windows.
pub fn is_absolute(path: &Path) -> bool {
    path.is_absolute() || path.as_os_str().to_string_lossy().starts_with('/')
}

pub fn parse_user_dirs(content: &str, home: &Path) -> Option<PathBuf> {
    let value = content
        .lines()
        .find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?
        .trim()
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        // HOME itself means the download folder is not defined.
        Some(rest) => Some(rest.trim_start_matches('/'))
            .filter(|rest| !rest.is_empty())
            .map(|rest| home.join(rest)),
        None => Some(PathBuf::from(value)).filter(|p| is_absolute(p)),
    }
}

pub fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // The filename limit is in bytes, and each Persian letter takes two bytes.
    let mut out = String::new();
    for c in joined.trim_matches(['.', ' ']).chars() {
        if out.len() + c.len_utf8() > 180 {
            break;
        }
        out.push(c);
    }
    if out.is_empty() { "clip".into() } else { out }
}

/// Never overwrites an existing file.
#[cfg(test)]
#[allow(dead_code)]
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    unique_path_with_ext(dir, name, "mp4")
}

/// Never overwrites an existing file, using the given container extension.
pub fn unique_path_with_ext(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let base = sanitize_name(name);
    let mut path = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    path
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub title: String,
    pub duration: f64,
    /// Best quality, for the output
    pub best: Stream,
    /// Lightweight quality, for the preview
    pub preview: Stream,
    /// Image dimensions; only read for local files.
    pub size: Option<(u32, u32)>,
}

/// Rotation applied to the video before any overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    None,
    /// 90 degrees clockwise
    Clockwise90,
    /// 90 degrees counter-clockwise
    CounterClockwise90,
    /// 180 degrees
    HalfTurn,
}

impl Rotation {
    pub const ALL: [Rotation; 4] = [
        Rotation::None,
        Rotation::Clockwise90,
        Rotation::CounterClockwise90,
        Rotation::HalfTurn,
    ];

    /// The ffmpeg filters that apply the rotation.
    pub fn filter(self) -> Option<&'static str> {
        match self {
            Rotation::None => None,
            Rotation::Clockwise90 => Some("transpose=1"),
            Rotation::CounterClockwise90 => Some("transpose=2"),
            Rotation::HalfTurn => Some("hflip,vflip"),
        }
    }

    /// Size after rotation, in (width, height).
    pub fn rotated_size(self, size: (u32, u32)) -> (u32, u32) {
        match self {
            Rotation::None | Rotation::HalfTurn => size,
            Rotation::Clockwise90 | Rotation::CounterClockwise90 => (size.1, size.0),
        }
    }
}

/// ffmpeg input arguments: headers and a fast seek to the start time.
pub fn input_args(stream: &Stream, start: f64) -> Vec<String> {
    let mut args = Vec::new();
    if !stream.headers.is_empty() {
        let block: String = stream
            .headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}\r\n"))
            .collect();
        args.extend(["-headers".into(), block]);
    }
    args.extend([
        "-ss".into(),
        format!("{start:.3}"),
        "-i".into(),
        stream.url.clone(),
    ]);
    args
}

/// An image shown over the first `duration` seconds of a clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Intro {
    pub image: PathBuf,
    pub duration: f64,
    /// The size of the output video, after rotation
    pub size: (u32, u32),
}

/// Fits an image into `size`, keeping its shape, with black bars if needed.
pub fn fit_filter((width, height): (u32, u32)) -> String {
    format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1"
    )
}

/// Builds the ffmpeg arguments for one clip using default MP4 output.
///
/// Inputs: the video is input 0, then the watermark (raw RGBA) if any, then the intro image
/// if any. The filter graph rotates the picture, adds the watermark, then the intro image.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(test), allow(dead_code))]
pub fn clip_args(
    stream: &Stream,
    start: f64,
    end: f64,
    exact: bool,
    rotation: Rotation,
    watermark: Option<&Overlay>,
    intro: Option<&Intro>,
    out: &Path,
) -> Vec<String> {
    let quality = if exact {
        Quality::Balanced
    } else {
        Quality::FastCopy
    };
    clip_args_with_options(
        stream,
        start,
        end,
        OutputFormat::Mp4,
        quality,
        ScaleSize::Original,
        rotation,
        watermark,
        intro,
        out,
    )
}

/// Builds the ffmpeg arguments for one clip with explicit container, quality, and scaling.
#[allow(clippy::too_many_arguments)]
pub fn clip_args_with_options(
    stream: &Stream,
    start: f64,
    end: f64,
    format: OutputFormat,
    quality: Quality,
    scale: ScaleSize,
    rotation: Rotation,
    watermark: Option<&Overlay>,
    intro: Option<&Intro>,
    out: &Path,
) -> Vec<String> {
    // Anything that touches the picture requires re-encoding.
    let filter = build_filter(rotation, scale, watermark, intro);
    let reencode = !quality.is_copy() || !filter.is_empty();
    let effective_quality = if reencode && quality.is_copy() {
        Quality::Balanced
    } else {
        quality
    };
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
        .map(String::from)
        .to_vec();
    args.extend(input_args(stream, start));
    if let Some(overlay) = watermark {
        args.extend(overlay_input_args(overlay.size()));
        args.extend([
            "-i".to_string(),
            overlay.file().to_string_lossy().into_owned(),
        ]);
    }
    if let Some(intro) = intro {
        args.extend(["-i".to_string(), intro.image.to_string_lossy().into_owned()]);
    }
    // `-map` belongs to the output, so it must come after every input.
    let video = if filter.is_empty() {
        "0:v:0"
    } else {
        args.extend(["-filter_complex".into(), filter]);
        "[v]"
    };
    args.extend(["-map", video, "-map", "0:a:0?"].map(String::from));
    args.extend(["-t".into(), format!("{:.3}", end - start)]);
    args.extend(
        effective_quality
            .encode_args()
            .iter()
            .map(|s| s.to_string()),
    );
    args.extend(
        [
            "-movflags",
            "+faststart",
            "-f",
            format.muxer(),
            "-progress",
            "pipe:1",
            "-nostats",
        ]
        .map(String::from),
    );
    args.push(out.to_string_lossy().into_owned());
    args
}

/// The watermark rawvideo input (RGBA), matching Overlay::args but without the filter.
fn overlay_input_args(size: (u32, u32)) -> Vec<String> {
    let (width, height) = size;
    [
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgba",
        "-video_size",
        &format!("{width}x{height}"),
    ]
    .map(String::from)
    .to_vec()
}

/// The filter graph: rotation, then scaling, then watermark, then the intro image at the start.
/// Empty when nothing touches the picture.
fn build_filter(
    rotation: Rotation,
    scale: ScaleSize,
    watermark: Option<&Overlay>,
    intro: Option<&Intro>,
) -> String {
    let mut steps = Vec::new();
    let mut label = "0:v:0";
    if let Some(rotate) = rotation.filter() {
        steps.push(format!("[{label}]{rotate}[rotated]"));
        label = "rotated";
    }
    if let Some(scale_filter) = scale.filter() {
        steps.push(format!("[{label}]{scale_filter}[scaled]"));
        label = "scaled";
    }
    if let Some(overlay) = watermark {
        // Quoted: a moving watermark's expressions contain commas.
        steps.push(format!(
            "[{label}][1:v]overlay=x='{}':y='{}'[marked]",
            overlay.x, overlay.y
        ));
        label = "marked";
    }
    if let Some(intro) = intro {
        let index = if watermark.is_some() { 2 } else { 1 };
        steps.push(format!("[{index}:v]{}[image]", fit_filter(intro.size)));
        steps.push(format!(
            "[{label}][image]overlay=enable='lt(t,{:.3})'[introduced]",
            intro.duration
        ));
        label = "introduced";
    }
    if steps.is_empty() {
        return String::new();
    }
    // libx264 (yuv420p) needs even dimensions; a video with an odd width or height is
    // cropped down by a pixel instead of failing.
    steps.push(format!(
        "[{label}]crop=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p[v]"
    ));
    steps.join(";")
}

/// An `out_time_us=...` line from `-progress` -> percent from 0 to 1
pub fn parse_progress(line: &str, total: f64) -> Option<f32> {
    let micros: f64 = line.strip_prefix("out_time_us=")?.trim().parse().ok()?;
    Some((micros / 1_000_000.0 / total.max(0.001)).clamp(0.0, 1.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(parse_time("25:29"), Some(1529.0));
        assert_eq!(parse_time("2:11:59"), Some(7919.0));
        assert_eq!(parse_time("۰۱:۳۰"), Some(90.0));
        assert_eq!(parse_time("90.5"), Some(90.5));
        for bad in ["", "1:75", "a", "-3", "1:2:3:4", "1.5:00", "inf", "nan"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
        assert_eq!(fmt_time(7919.9), "02:11:59");
    }

    #[test]
    fn user_dirs_and_download_progress() {
        let home = Path::new("/home/u");
        let dirs = "# x\nXDG_DOWNLOAD_DIR=\"$HOME/بارگیری‌ها\"\n";
        assert_eq!(parse_user_dirs(dirs, home), Some(home.join("بارگیری‌ها")));
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/\"", home), None);
        assert_eq!(
            parse_user_dirs("XDG_DOWNLOAD_DIR=\"/data/dl\"", home),
            Some("/data/dl".into())
        );
        assert!(is_video_file(Path::new("a.MP4")) && !is_video_file(Path::new("a.part")));
    }

    #[test]
    fn names() {
        assert_eq!(sanitize_name("../a/b: c?"), "a b c");
        assert_eq!(sanitize_name("  "), "clip");
        assert!(sanitize_name(&"ک".repeat(300)).len() <= 180);
    }

    #[test]
    fn ffmpeg_args_and_progress() {
        let stream = Stream {
            url: "https://x/a.m3u8".into(),
            headers: vec![],
        };
        let args = clip_args(
            &stream,
            10.0,
            25.0,
            false,
            Rotation::None,
            None,
            None,
            Path::new("o.part"),
        );
        let line = args.join(" ");
        assert!(
            line.contains(
                "-ss 10.000 -i https://x/a.m3u8 -map 0:v:0 -map 0:a:0? -t 15.000 -c copy"
            )
        );
        // A copy with no picture changes must not carry the even-size crop at all.
        assert!(!line.contains("crop="));
        assert_eq!(parse_progress("out_time_us=7500000", 15.0), Some(0.5));
        assert_eq!(parse_progress("out_time_us=N/A", 15.0), None);
    }

    /// Any re-encode normalizes odd width or height before yuv420p, or libx264 refuses.
    #[test]
    fn reencodes_crop_odd_sizes_to_even() {
        let filter = build_filter(Rotation::Clockwise90, ScaleSize::P720, None, None);
        assert_eq!(
            filter,
            "[0:v:0]transpose=1[rotated];[rotated]scale=-2:'min(720,ih)'[scaled];\
             [scaled]crop=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p[v]"
        );
        assert_eq!(
            build_filter(Rotation::None, ScaleSize::Original, None, None),
            ""
        );
    }
}
