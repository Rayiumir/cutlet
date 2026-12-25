//! The app's pure logic (no UI and no process execution) so it can be fully tested.

use std::path::{Path, PathBuf};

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

/// Empty = no manual proxy. HTTP only, because ffmpeg has no SOCKS proxy support.
pub fn parse_proxy(input: &str) -> Result<Option<String>, &'static str> {
    let bad = tr!("logic.invalid_proxy_example_http_127");
    let input = latin_digits(input.trim());
    if input.is_empty() {
        return Ok(None);
    }
    let rest = match input.split_once("://") {
        Some(("http", rest)) => rest,
        Some(_) => {
            return Err(tr!("logic.only_http_proxies_are_supported"));
        }
        None => &input,
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = rest.rsplit_once(':').ok_or(bad)?;
    let port_ok = port.parse::<u16>().is_ok_and(|p| p > 0);
    if host.is_empty() || !port_ok || rest.contains(['/', ' ', '?', '#']) {
        return Err(bad);
    }
    Ok(Some(format!("http://{rest}")))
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
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let base = sanitize_name(name);
    let mut path = dir.join(format!("{base}.mp4"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).mp4"));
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

/// `exact = false`: without re-encoding (fast, starts at the nearest keyframe).
pub fn clip_args(
    stream: &Stream,
    start: f64,
    end: f64,
    exact: bool,
    watermark: Option<&Overlay>,
    out: &Path,
) -> Vec<String> {
    // The watermark is drawn onto the picture, so a copy without re-encoding is not possible.
    let exact = exact || watermark.is_some();
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
        .map(String::from)
        .to_vec();
    args.extend(input_args(stream, start));
    if let Some(overlay) = watermark {
        args.extend(overlay.args());
    }
    args.extend(["-t".into(), format!("{:.3}", end - start)]);
    let codec: &[&str] = if exact {
        &[
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-c:a", "aac", "-b:a", "160k",
        ]
    } else {
        &["-c", "copy"]
    };
    args.extend(codec.iter().map(|s| s.to_string()));
    args.extend(
        [
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
            "-progress",
            "pipe:1",
            "-nostats",
        ]
        .map(String::from),
    );
    args.push(out.to_string_lossy().into_owned());
    args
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
    fn proxies() {
        let ok = Ok(Some("http://127.0.0.1:2080".to_string()));
        assert_eq!(parse_proxy(" http://127.0.0.1:2080/ "), ok);
        assert_eq!(parse_proxy("127.0.0.1:2080"), ok);
        assert_eq!(parse_proxy("127.0.0.1:۲۰۸۰"), ok);
        assert_eq!(parse_proxy("  "), Ok(None));
        for bad in [
            "socks5://127.0.0.1:2080",
            "127.0.0.1",
            "http://:2080",
            "a:0",
            "a:99999",
            "a:1/x",
        ] {
            assert!(parse_proxy(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn user_dirs() {
        let home = Path::new("/home/u");
        let dirs = "# x\nXDG_DOWNLOAD_DIR=\"$HOME/بارگیری‌ها\"\n";
        assert_eq!(parse_user_dirs(dirs, home), Some(home.join("بارگیری‌ها")));
        assert_eq!(parse_user_dirs("XDG_DOWNLOAD_DIR=\"$HOME/\"", home), None);
        assert_eq!(
            parse_user_dirs("XDG_DOWNLOAD_DIR=\"/data/dl\"", home),
            Some("/data/dl".into())
        );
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
        let args = clip_args(&stream, 10.0, 25.0, false, None, Path::new("o.part"));
        let line = args.join(" ");
        assert!(line.contains("-ss 10.000 -i https://x/a.m3u8 -t 15.000 -c copy"));
        assert_eq!(parse_progress("out_time_us=7500000", 15.0), Some(0.5));
        assert_eq!(parse_progress("out_time_us=N/A", 15.0), None);
    }
}
