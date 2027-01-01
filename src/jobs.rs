//! Running ffmpeg. All functions are blocking and are called off the UI thread.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::convert::{self, Capabilities, ConvertError, Custom, Encode, Invalid, SourceCodecs};
use crate::logic::{self, Stream, Video};
use crate::preset::{OutputFormat, Quality, ScaleSize};
use crate::proc::command;
use crate::settings;
use crate::timeline::{Render, Timeline};
use crate::watermark::Overlay;

pub const PREVIEW_W: u32 = 960;
pub const PREVIEW_H: u32 = 540;

/// The folder of the FFmpeg build that ships with the app, if this copy has one.
pub fn bundled_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let found = if cfg!(windows) {
        // Installer: ffmpeg\ next to cutlet.exe
        dir.join("ffmpeg")
    } else if cfg!(target_os = "macos") {
        // Cutlet.app/Contents/MacOS
        dir.to_owned()
    } else {
        // .deb: /usr/bin/cutlet and /usr/lib/cutlet/
        dir.parent()?.join("lib/cutlet")
    };
    found
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX))
        .is_file()
        .then_some(found)
}

/// The folder of the FFmpeg set up from a package in the settings, if there is one.
pub fn installed_dir() -> Option<PathBuf> {
    let dir = settings::ffmpeg_dir();
    dir.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX))
        .is_file()
        .then_some(dir)
}

/// The ffmpeg/ffprobe/ffplay command: the environment variable if set, then the copy set up
/// in the settings, then the bundled one, then `PATH`.
pub(crate) fn tool(env: &str, default: &str) -> String {
    // An empty variable (set but blank) means it is not set at all.
    if let Some(path) = std::env::var(env)
        .ok()
        .filter(|path| !path.trim().is_empty())
    {
        return path;
    }
    installed_dir()
        .or_else(bundled_dir)
        .map(|dir| dir.join(format!("{default}{}", std::env::consts::EXE_SUFFIX)))
        .filter(|path| path.is_file())
        .map_or_else(
            || system_program(default),
            |path| path.to_string_lossy().into_owned(),
        )
}

/// A program the user installed. Apps started from the macOS Finder don't have Homebrew's
/// folders on their `PATH`, so look there too.
fn system_program(name: &str) -> String {
    if cfg!(target_os = "macos") {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let path = Path::new(dir).join(name);
            if path.is_file() {
                return path.to_string_lossy().into_owned();
            }
        }
    }
    name.into()
}

pub(crate) fn spawn_error(name: &str, e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        trf!("jobs.was_not_found_please_install", name = name)
    } else {
        trf!("jobs.could_not_run", name = name, e = e)
    }
}

pub(crate) fn last_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(tr!("jobs.unknown_error"))
        .to_owned()
}

/// Writes through a temporary file, so an interrupted write cannot leave a corrupt file
/// behind and a reader of the old copy keeps its complete content.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = path
        .file_name()
        .map(std::ffi::OsString::from)
        .unwrap_or_default();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    std::fs::write(&tmp, bytes)?;
    if std::fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    // Windows refuses to replace a file another program has open; write in place then.
    std::fs::write(path, bytes)?;
    let _ = std::fs::remove_file(&tmp);
    Ok(())
}

/// An RGBA frame at time `at`, with `rotation` applied before scaling.
pub fn frame(
    stream: &Stream,
    at: f64,
    rotation: crate::logic::Rotation,
) -> Result<Vec<u8>, String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let rotate = rotation
        .filter()
        .map(|f| format!("{f},"))
        .unwrap_or_default();
    let scale = format!(
        "{rotate}scale={PREVIEW_W}:{PREVIEW_H}:force_original_aspect_ratio=decrease,\
         pad={PREVIEW_W}:{PREVIEW_H}:(ow-iw)/2:(oh-ih)/2"
    );
    let mut cmd = command(&bin);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-rw_timeout", "20000000"])
        .args(logic::input_args(stream, at));
    let out = cmd
        .args([
            "-vf",
            &scale,
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if out.stdout.len() == (PREVIEW_W * PREVIEW_H * 4) as usize {
        Ok(out.stdout)
    } else {
        Err(last_line(&out.stderr))
    }
}

fn load_direct(url: &str) -> Result<Video, String> {
    let bin = tool("FFPROBE", "ffprobe");
    let out = command(&bin)
        .args(["-v", "error", "-rw_timeout", "20000000"])
        .args(["-show_entries", "format=duration", "-of", "csv=p=0", url])
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if !out.status.success() {
        return Err(last_line(&out.stderr));
    }
    let duration = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .map_err(|_| tr!("jobs.the_video_duration_is_unknown").to_string())?;
    let stream = Stream {
        url: url.to_owned(),
        headers: vec![],
    };
    Ok(Video {
        title: "HLS".into(),
        duration,
        best: stream.clone(),
        preview: stream,
        size: None,
    })
}

/// An image as an RGBA picture of `size`, fitted the way the intro appears in the output.
pub fn still(image: &Path, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let out = command(&bin)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(image)
        .args(["-vf", &logic::fit_filter(size), "-frames:v", "1"])
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if out.stdout.len() == size.0 as usize * size.1 as usize * 4 {
        Ok(out.stdout)
    } else {
        Err(last_line(&out.stderr))
    }
}

/// A video on disk for the offline editor.
pub fn open_local(path: &Path) -> Result<Video, String> {
    if !path.is_file() {
        return Err(tr!("jobs.file_not_found").into());
    }
    let path_text = path.to_str().ok_or(tr!("jobs.invalid_file_path"))?;
    let mut video = load_direct(path_text)?;
    video.size = dimensions(path_text);
    video.title = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Ok(video)
}

/// Image dimensions as displayed (ffmpeg applies the rotation of a rotated phone video
/// by itself).
fn dimensions(path: &str) -> Option<(u32, u32)> {
    let out = command(tool("FFPROBE", "ffprobe"))
        .args(["-v", "error", "-select_streams", "v:0"])
        .args([
            "-show_entries",
            "stream=width,height:stream_side_data=rotation",
        ])
        .args(["-of", "json", path])
        .output()
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let stream = json.get("streams")?.get(0)?;
    let side = |key: &str| stream.get(key).and_then(serde_json::Value::as_u64);
    let size = (side("width")? as u32, side("height")? as u32);
    let sideways = stream
        .get("side_data_list")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| d.get("rotation")?.as_i64())
        .any(|degrees| degrees.rem_euclid(180) == 90);
    Some(if sideways { (size.1, size.0) } else { size })
}

/// Probed local video metadata including on-disk size in bytes.
pub struct ProbedFile {
    pub video: Video,
    pub file_size: Option<u64>,
}

/// Reads duration, displayed dimensions, and file size for a local video.
pub fn probe_file(path: &Path) -> Result<ProbedFile, String> {
    let file_size = std::fs::metadata(path).ok().map(|m| m.len());
    let video = open_local(path)?;
    Ok(ProbedFile { video, file_size })
}

pub struct ClipRequest {
    pub stream: Stream,
    pub start: f64,
    pub end: f64,
    pub format: OutputFormat,
    pub quality: Quality,
    pub scale: ScaleSize,
    pub rotation: crate::logic::Rotation,
    pub dir: PathBuf,
    pub name: String,
    pub watermark: Option<Overlay>,
    /// An image shown over the start of the clip.
    pub intro: Option<logic::Intro>,
    /// The "Customize" settings, if they are switched on.
    pub custom: Option<Custom>,
}

/// The layered timeline, ready to be rendered.
pub struct TimelineRequest {
    pub timeline: Timeline,
    /// The open video, which the rotation applies to.
    pub source: Option<PathBuf>,
    pub size: (u32, u32),
    pub fps: f64,
    pub rotation: crate::logic::Rotation,
    pub quality: Quality,
    pub dir: PathBuf,
    pub name: String,
    pub watermark: Option<Overlay>,
    pub intro: Option<logic::Intro>,
}

/// Asks the FFmpeg in use what it can write. Asked every time, because FFmpeg can be
/// installed or replaced while the app runs.
pub fn capabilities() -> Result<Capabilities, String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let list = |what: &str| {
        let out = command(&bin)
            .args(["-hide_banner", what])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| spawn_error(&bin, e))?;
        Ok::<_, String>(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    Ok(Capabilities::parse(&list("-encoders")?, &list("-muxers")?))
}

/// The codecs inside a file, and the frame rate of its picture.
pub fn streams(path: &str) -> Result<(SourceCodecs, Option<f64>), String> {
    let bin = tool("FFPROBE", "ffprobe");
    let out = command(&bin)
        .args(["-v", "error", "-show_entries"])
        .args([
            "stream=codec_type,codec_name,avg_frame_rate",
            "-of",
            "json",
            path,
        ])
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if !out.status.success() {
        return Err(last_line(&out.stderr));
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let mut codecs = SourceCodecs::default();
    let mut fps = None;
    let list = json.get("streams").and_then(serde_json::Value::as_array);
    for stream in list.into_iter().flatten() {
        let text = |key: &str| stream.get(key).and_then(serde_json::Value::as_str);
        let name = text("codec_name").map(str::to_owned);
        match text("codec_type") {
            Some("video") if codecs.video.is_none() => {
                codecs.video = name;
                fps = text("avg_frame_rate")
                    .and_then(|r| r.split_once('/'))
                    .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?))
                    .filter(|f| f.is_finite() && (1.0..=240.0).contains(f));
            }
            Some("audio") if codecs.audio.is_none() => codecs.audio = name,
            _ => {}
        }
    }
    Ok((codecs, fps))
}

/// A conversion problem in the interface language.
pub fn describe(error: &ConvertError) -> String {
    match error {
        ConvertError::Invalid(what) => match what {
            Invalid::Resolution => tr!("convert.bad_resolution"),
            Invalid::Fps => tr!("convert.bad_fps"),
            Invalid::Aspect => tr!("convert.bad_aspect"),
            Invalid::Crf => tr!("convert.bad_crf"),
            Invalid::VideoBitrate => tr!("convert.bad_video_bitrate"),
            Invalid::AudioBitrate => tr!("convert.bad_audio_bitrate"),
            Invalid::Params => tr!("convert.bad_params"),
        }
        .to_string(),
        ConvertError::MissingMuxer(name) => trf!("convert.missing_muxer", name = name),
        ConvertError::MissingEncoder(name) => trf!("convert.missing_encoder", name = name),
        ConvertError::Incompatible(format, codec) => {
            trf!("convert.incompatible", format = format, codec = codec)
        }
        ConvertError::ProfileUnsupported => tr!("convert.bad_profile").into(),
        ConvertError::ParamsUnsupported => tr!("convert.params_unsupported").into(),
        ConvertError::AudioLayout(codec) => trf!("convert.audio_layout", codec = codec),
        ConvertError::NoAudio => tr!("convert.no_audio").into(),
    }
}

/// Builds the clip into a temporary `.part` file and gives it its final name only on success.
pub fn export(
    req: &ClipRequest,
    cancel: &Arc<AtomicBool>,
    mut progress: impl FnMut(f32),
) -> Result<PathBuf, String> {
    let caps = capabilities()?;
    // Asked so that "fast copy" only copies what the container accepts.
    let source = streams(&req.stream.url).ok().map(|(codecs, _)| codecs);
    let resize = req.scale.filter();
    let touched = req.rotation != crate::logic::Rotation::None
        || resize.is_some()
        || req.watermark.is_some()
        || req.intro.is_some();
    let encode = convert::plan(
        req.format,
        req.quality,
        req.custom.as_ref(),
        touched && !req.format.is_audio(),
        source.as_ref(),
        &caps,
    )
    .map_err(|e| describe(&e))?;
    save(&req.dir, &req.name, req.format, |part| {
        let args = logic::render_args(
            &req.stream,
            req.start,
            req.end,
            req.rotation,
            resize.as_deref(),
            req.watermark.as_ref(),
            req.intro.as_ref(),
            &encode,
            req.format.muxer(),
            part,
        );
        run_ffmpeg(args, req.end - req.start, cancel, &mut progress)
    })
}

/// Renders the timeline into one MP4.
pub fn export_timeline(
    req: &TimelineRequest,
    cancel: &Arc<AtomicBool>,
    mut progress: impl FnMut(f32),
) -> Result<PathBuf, String> {
    let format = OutputFormat::Mp4;
    let render = Render {
        timeline: &req.timeline,
        canvas: req.size,
        fps: req.fps,
        rotation: req.rotation,
        source: req.source.as_deref(),
    };
    let encode: Encode = convert::plan(format, req.quality, None, true, None, &capabilities()?)
        .map_err(|e| describe(&e))?;
    save(&req.dir, &req.name, format, |part| {
        let args = render.export_args(
            &encode,
            req.watermark.as_ref(),
            req.intro.as_ref(),
            format.muxer(),
            part,
        );
        run_ffmpeg(args, req.timeline.duration(), cancel, &mut progress)
    })
}

/// One frame of the timeline at `at`, as a preview picture.
pub fn timeline_frame(render: &Render, at: f64) -> Result<Vec<u8>, String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let mut graph = render.graph(at, 0.1, true, false);
    graph.steps.push(format!("[vc]{}[v]", preview_pad()));
    let out = command(&bin)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(&graph.inputs)
        .args(["-filter_complex", &graph.steps.join(";")])
        .args(["-map", "[v]", "-frames:v", "1"])
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if out.stdout.len() == (PREVIEW_W * PREVIEW_H * 4) as usize {
        Ok(out.stdout)
    } else {
        Err(last_line(&out.stderr))
    }
}

/// The filter that puts a picture in the middle of the preview frame.
pub fn preview_pad() -> String {
    format!("pad={PREVIEW_W}:{PREVIEW_H}:(ow-iw)/2:(oh-ih)/2")
}

/// The largest picture of the same shape that fits the preview.
pub fn preview_canvas((width, height): (u32, u32)) -> (u32, u32) {
    let fit = (f64::from(PREVIEW_W) / f64::from(width.max(1)))
        .min(f64::from(PREVIEW_H) / f64::from(height.max(1)));
    let even = |v: u32| {
        let v = (f64::from(v) * fit) as u32;
        (v - v % 2).max(2)
    };
    (even(width), even(height))
}

/// Runs `write` on a temporary file in `dir` and renames it on success.
fn save(
    dir: &Path,
    name: &str,
    format: OutputFormat,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| trf!("jobs.could_not_create_the_folder", e = e))?;
    let ext = format.extension();
    let target = logic::unique_path_with_ext(dir, name, ext);
    let part = target.with_extension(format!("{ext}.part"));
    match write(&part) {
        Ok(()) => {
            std::fs::rename(&part, &target).map_err(|e| trf!("jobs.could_not_save", e = e))?;
            Ok(target)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn run_ffmpeg(
    args: Vec<String>,
    duration: f64,
    cancel: &Arc<AtomicBool>,
    progress: &mut impl FnMut(f32),
) -> Result<(), String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let child = command(&bin)
        .args(["-rw_timeout", "30000000"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_error(&bin, e))?;
    let child = Arc::new(Mutex::new(child));

    // stderr is drained separately so a full buffer doesn't stall ffmpeg.
    let mut stderr = child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .stderr
        .take()
        .expect("piped");
    let errors = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    let stdout = BufReader::new(
        child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stdout
            .take()
            .expect("piped"),
    );
    // The watchdog answers the cancel button even when ffmpeg has stopped writing
    // progress lines (a stalled network, for example).
    let watchdog = {
        let child = Arc::clone(&child);
        let cancel = Arc::clone(cancel);
        std::thread::spawn(move || {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    if let Ok(mut child) = child.lock() {
                        let _ = child.kill();
                    }
                    return;
                }
                let finished = child
                    .lock()
                    .ok()
                    .and_then(|mut child| child.try_wait().ok())
                    .flatten()
                    .is_some();
                if finished {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        })
    };
    for line in stdout.lines().map_while(Result::ok) {
        if cancel.load(Ordering::Relaxed) {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
            }
            break;
        }
        if let Some(p) = logic::parse_progress(&line, duration) {
            progress(p);
        }
    }
    let _ = watchdog.join();
    let status = child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .wait()
        .map_err(|e| e.to_string())?;
    let stderr = errors.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        Err(tr!("jobs.cancelled").into())
    } else if status.success() {
        Ok(())
    } else {
        // The first line usually names the cause; the last one only says that it failed.
        let text = String::from_utf8_lossy(&stderr);
        let first = text.lines().find(|l| !l.trim().is_empty());
        let last = last_line(&stderr);
        Err(match first {
            Some(first) if first != last => format!("{first} — {last}"),
            _ => last,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// End-to-end test on a local HLS: `cargo test -- --ignored` (requires ffmpeg and libx264).
    #[test]
    #[ignore]
    fn exports_a_clip_and_a_frame_from_local_hls() {
        let dir = std::env::temp_dir().join(format!("kc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let playlist = dir.join("a.m3u8");
        let ok = command("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=30",
            ])
            .args([
                "-f", "lavfi", "-i", "sine", "-t", "20", "-c:v", "libx264", "-g", "60",
            ])
            .args([
                "-c:a",
                "aac",
                "-f",
                "hls",
                "-hls_time",
                "2",
                "-hls_playlist_type",
                "vod",
            ])
            .arg(&playlist)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let stream = Stream {
            url: playlist.to_string_lossy().into_owned(),
            headers: vec![],
        };
        assert!(frame(&stream, 5.0, crate::logic::Rotation::None).is_ok());
        for exact in [false, true] {
            let req = ClipRequest {
                stream: stream.clone(),
                start: 4.0,
                end: 10.0,
                format: OutputFormat::Mp4,
                quality: if exact {
                    Quality::Balanced
                } else {
                    Quality::FastCopy
                },
                scale: ScaleSize::Original,
                rotation: crate::logic::Rotation::None,
                dir: dir.clone(),
                name: "کلیپ تست".into(),
                watermark: None,
                intro: None,
                custom: None,
            };
            let mut last = 0.0;
            let out = export(&req, &Arc::default(), |p| last = p).unwrap();
            let probe = load_direct(out.to_str().unwrap()).unwrap();
            assert!((probe.duration - 6.0).abs() < 0.5, "{}", probe.duration);
            assert!(last > 0.8, "{last}");
        }
        assert!(dir.join("کلیپ تست (2).mp4").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Real output with a text watermark (Persian, with special characters) and an image watermark.
    #[test]
    #[ignore]
    fn exports_with_watermarks() {
        use crate::watermark::{Kind, Watermark};
        let dir = std::env::temp_dir().join(format!("kc-watermark-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ffmpeg = |input: &[&str], out: &str| {
            let status = command("ffmpeg")
                .args(["-v", "error", "-y"])
                .args(input)
                .arg(dir.join(out))
                .status()
                .unwrap();
            assert!(status.success());
        };
        let picture = ["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30"];
        let sound = ["-f", "lavfi", "-i", "sine", "-t", "4"];
        ffmpeg(&[&picture[..], &sound[..]].concat(), "src.mp4");
        ffmpeg(&[&picture[..], &["-t", "4"]].concat(), "silent.mp4");
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=orange:s=400x160",
                "-frames:v",
                "1",
            ],
            "logo [v1], test's.png",
        );
        // A path with characters that are meaningful in the filter graph
        let cache = dir.join("c:a'c,he [x];");
        let text = Watermark {
            kind: Kind::Text,
            text: "کانال من 100% : 'ray' \\ [code], %{n}".into(),
            ..Default::default()
        };
        let image = Watermark {
            kind: Kind::Image,
            image: dir
                .join("logo [v1], test's.png")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        for (source, name) in [("src.mp4", "av"), ("silent.mp4", "silent")] {
            let video = open_local(&dir.join(source)).unwrap();
            assert_eq!(video.size, Some((1280, 720)));
            for (mark, kind) in [(&text, "text"), (&image, "image")] {
                let size = video.size.unwrap();
                let sprite = mark.render(size, &cache).unwrap().unwrap();
                assert!(sprite.width > 20 && sprite.height > 10);
                assert!(sprite.rgba.chunks(4).any(|p| p[3] > 100));
                let overlay = mark.overlay(size, &cache).unwrap();
                let request = ClipRequest {
                    stream: video.best.clone(),
                    start: 1.0,
                    end: 3.0,
                    format: OutputFormat::Mp4,
                    quality: Quality::FastCopy,
                    scale: ScaleSize::Original,
                    rotation: crate::logic::Rotation::None,
                    dir: dir.join("out"),
                    name: format!("{name}-{kind}"),
                    watermark: overlay,
                    intro: None,
                    custom: None,
                };
                export(&request, &Arc::default(), |_| {}).unwrap();
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Every output format from one source, with both kinds of quality, then a layered timeline.
    #[test]
    #[ignore]
    fn converts_to_every_format_and_renders_layers() {
        use crate::timeline::{Kind, Segment};
        let dir = std::env::temp_dir().join(format!("cutlet-convert-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |args: &[&str], name: &str| {
            let out = dir.join(name);
            let ok = command("ffmpeg")
                .args(["-v", "error", "-y"])
                .args(args)
                .arg(&out)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{name}");
            out
        };
        let video = "testsrc2=size=640x360:rate=30:duration=4";
        let av = make(
            &[
                "-f",
                "lavfi",
                "-i",
                video,
                "-f",
                "lavfi",
                "-i",
                "sine=duration=4",
            ],
            "source.mp4",
        );
        let gif = make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=120x90:rate=10:duration=1",
            ],
            "anim.gif",
        );
        let music = make(&["-f", "lavfi", "-i", "sine=f=300:duration=2"], "music.wav");
        let request = |format, quality, custom| ClipRequest {
            stream: Stream {
                url: av.to_string_lossy().into_owned(),
                headers: vec![],
            },
            start: 1.0,
            end: 3.0,
            format,
            quality,
            scale: ScaleSize::Original,
            rotation: crate::logic::Rotation::None,
            dir: dir.join("out"),
            name: format!("{}", format_args!("{} out", OutputFormat::id(format))),
            watermark: None,
            intro: None,
            custom,
        };
        for format in OutputFormat::ALL {
            for quality in [Quality::FastCopy, Quality::Compact] {
                let out = export(&request(format, quality, None), &Arc::default(), |_| {})
                    .unwrap_or_else(|e| panic!("{format:?} {quality:?}: {e}"));
                assert!(load_direct(out.to_str().unwrap()).unwrap().duration > 1.5);
            }
        }
        let custom = Custom {
            resolution: "352x288".into(),
            fps: "23.97".into(),
            aspect: "4:3".into(),
            params: "ref=4:bframes=5".into(),
            ..Default::default()
        };
        let out = export(
            &request(OutputFormat::Mkv, Quality::FastCopy, Some(custom)),
            &Arc::default(),
            |_| {},
        )
        .unwrap();
        assert_eq!(dimensions(out.to_str().unwrap()), Some((352, 288)));
        // A video, a GIF on top of its second half and music after a one-second delay.
        let segment = |path: &Path, length, source_len, has_audio| Segment {
            path: path.to_owned(),
            source_in: 0.0,
            length,
            source_len,
            has_audio,
            source_size: None,
        };
        let mut timeline = Timeline::default();
        timeline.add(Kind::Video, "v".into(), segment(&av, 2.0, 4.0, true), 0.0);
        timeline.add(Kind::Video, "v2".into(), segment(&av, 2.0, 4.0, true), 3.0);
        timeline.add(Kind::Gif, "g".into(), segment(&gif, 3.5, 1.0, false), 2.0);
        timeline.add(
            Kind::Audio,
            "m".into(),
            segment(&music, 2.0, 2.0, true),
            1.0,
        );
        let req = TimelineRequest {
            timeline,
            source: Some(av.clone()),
            size: (640, 360),
            fps: 30.0,
            rotation: crate::logic::Rotation::None,
            quality: Quality::Balanced,
            dir: dir.join("out"),
            name: "layers".into(),
            watermark: None,
            intro: None,
        };
        let out = export_timeline(&req, &Arc::default(), |_| {}).unwrap();
        let duration = load_direct(out.to_str().unwrap()).unwrap().duration;
        assert!((duration - 5.5).abs() < 0.2, "{duration}");
        let render = Render {
            timeline: &req.timeline,
            canvas: preview_canvas(req.size),
            fps: 30.0,
            rotation: req.rotation,
            source: req.source.as_deref(),
        };
        // Inside a clip, in a gap under the GIF, and at the very end.
        for at in [0.0, 2.5, 5.4] {
            let frame = timeline_frame(&render, at).unwrap();
            assert!(frame.iter().step_by(4).any(|red| *red > 40), "{at}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The temporary file never survives a completed write.
    #[test]
    fn atomic_writes_are_complete() {
        let dir = std::env::temp_dir().join(format!("cutlet-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("data.bin");
        write_atomic(&file, b"one").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"one");
        write_atomic(&file, b"two bytes").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two bytes");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
