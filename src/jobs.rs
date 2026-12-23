//! Running yt-dlp and ffmpeg. All functions are blocking and are called off the UI thread.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use crate::logic::{self, Stream, Video, VodEntry};
use crate::watermark::Overlay;

pub const PREVIEW_W: u32 = 960;
pub const PREVIEW_H: u32 = 540;

pub(crate) fn tool(env: &str, default: &str) -> String {
    std::env::var(env).unwrap_or_else(|_| default.into())
}

/// Builds the command with the proxy. It is passed through an environment variable so that yt-dlp and
/// the ffmpeg tools (including playlists and HLS segments) behave the same.
pub(crate) fn command(bin: &str, proxy: Option<&str>) -> Command {
    let mut cmd = Command::new(bin);
    if let Some(proxy) = proxy {
        for key in [
            "http_proxy",
            "https_proxy",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
        ] {
            cmd.env(key, proxy);
        }
        cmd.env_remove("all_proxy");
    }
    cmd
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

/// A direct HLS link doesn't need yt-dlp.
pub fn needs_ytdlp(url: &str) -> bool {
    let hls = url.split('?').next().is_some_and(|u| u.ends_with(".m3u8"));
    url.contains("kick.com/") && !hls
}

pub fn load(url: &str, proxy: Option<&str>, ytdlp: &Path) -> Result<Video, String> {
    // ffprobe provides the duration of a direct link.
    if !needs_ytdlp(url) {
        return load_direct(url, proxy);
    }
    let bin = ytdlp.to_string_lossy().into_owned();
    let mut cmd = command(&bin, proxy);
    if let Some(proxy) = proxy {
        cmd.args(["--proxy", proxy]);
    }
    let out = cmd
        .args([
            "-J",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "20",
            "-f",
            "best",
            "--",
        ])
        .arg(url)
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if !out.status.success() {
        return Err(last_line(&out.stderr));
    }
    logic::parse_metadata(&String::from_utf8_lossy(&out.stdout))
}

/// A channel's saved videos. Kick's official API has no such list; yt-dlp uses the same
/// API as the website itself.
pub fn list_videos(slug: &str, proxy: Option<&str>, ytdlp: &Path) -> Result<Vec<VodEntry>, String> {
    let bin = ytdlp.to_string_lossy().into_owned();
    let mut cmd = command(&bin, proxy);
    if let Some(proxy) = proxy {
        cmd.args(["--proxy", proxy]);
    }
    let out = cmd
        .args([
            "-J",
            "--flat-playlist",
            "--no-warnings",
            "--socket-timeout",
            "20",
            "--",
        ])
        .arg(format!("https://kick.com/{slug}/videos"))
        .output()
        .map_err(|e| spawn_error(&bin, e))?;
    if !out.status.success() {
        let error = last_line(&out.stderr);
        return Err(
            if error.contains("Unsupported URL") || error.contains("not currently live") {
                trf!("jobs.yt_dlp_is_outdated_press", error = error)
            } else {
                error
            },
        );
    }
    logic::parse_channel(&String::from_utf8_lossy(&out.stdout), slug)
}

fn load_direct(url: &str, proxy: Option<&str>) -> Result<Video, String> {
    let bin = tool("FFPROBE", "ffprobe");
    let out = command(&bin, proxy)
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

/// An RGBA frame at time `at`.
#[expect(dead_code)]
pub fn frame(stream: &Stream, at: f64, proxy: Option<&str>) -> Result<Vec<u8>, String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let scale = format!(
        "scale={PREVIEW_W}:{PREVIEW_H}:force_original_aspect_ratio=decrease,\
         pad={PREVIEW_W}:{PREVIEW_H}:(ow-iw)/2:(oh-ih)/2"
    );
    let mut cmd = command(&bin, proxy);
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

/// A video on disk for the offline editor.
#[expect(dead_code)]
pub fn open_local(path: &Path) -> Result<Video, String> {
    if !path.is_file() {
        return Err(tr!("jobs.file_not_found").into());
    }
    let path_text = path.to_str().ok_or(tr!("jobs.invalid_file_path"))?;
    let mut video = load_direct(path_text, None)?;
    video.size = dimensions(path_text);
    video.title = path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Ok(video)
}

/// Image dimensions as displayed (ffmpeg applies the rotation of a rotated phone video
/// by itself).
fn dimensions(path: &str) -> Option<(u32, u32)> {
    let out = command(&tool("FFPROBE", "ffprobe"), None)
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

/// Full download with yt-dlp: several concurrent fragments and resuming from where it left off.
/// `target` is the final `.mp4` path.
pub fn download(
    url: &str,
    target: &Path,
    proxy: Option<&str>,
    ytdlp: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32, String),
) -> Result<(), String> {
    let dir = target.parent().ok_or(tr!("jobs.invalid_output_path"))?;
    let stem = target
        .file_stem()
        .ok_or(tr!("jobs.invalid_file_name"))?
        .to_string_lossy();
    std::fs::create_dir_all(dir).map_err(|e| trf!("jobs.could_not_create_the_folder", e = e))?;
    let bin = ytdlp.to_string_lossy().into_owned();
    let mut cmd = command(&bin, proxy);
    if let Some(proxy) = proxy {
        cmd.args(["--proxy", proxy]);
    }
    cmd.args(["--no-warnings", "--no-playlist", "--color", "never", "--newline"])
        .args(["--progress-template", "download:PROG %(progress.fragment_index)s %(progress.fragment_count)s %(progress._percent_str)s %(progress._speed_str)s"])
        .args(["--socket-timeout", "30", "--retries", "10", "-N", "8"])
        .args(["-f", "best", "--remux-video", "mp4"])
        .arg("-P")
        .arg(dir)
        // A `%` in a title must not be treated as a yt-dlp template.
        .args(["-o", &format!("{}.%(ext)s", stem.replace('%', "%%"))])
        .arg("--")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The standalone yt-dlp and ffmpeg both have child processes; cancelling must kill the whole group.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().map_err(|e| spawn_error(&bin, e))?;
    let stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    let (lines, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    // Cancelling must work even when the network is stuck and no output arrives.
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            break;
        }
        match received.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                if let Some((ratio, speed)) = logic::parse_download_progress(&line) {
                    progress(ratio, speed);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err(tr!("jobs.cancelled_downloading_again_resumes_from").into());
    }
    let stderr = errors.join().unwrap_or_default();
    if !status.success() {
        Err(last_line(&stderr))
    } else if !target.is_file() {
        Err(tr!("jobs.yt_dlp_finished_but_no").into())
    } else {
        Ok(())
    }
}

fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id();
    #[cfg(unix)]
    let tree = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .status();
    #[cfg(windows)]
    let tree = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .status();
    if !tree.is_ok_and(|s| s.success()) {
        let _ = child.kill();
    }
}

pub struct ClipRequest {
    pub stream: Stream,
    pub start: f64,
    pub end: f64,
    pub exact: bool,
    pub dir: PathBuf,
    pub name: String,
    pub proxy: Option<String>,
    pub watermark: Option<Overlay>,
}

/// Builds the clip into a temporary `.part` file and gives it its final name only on success.
pub fn export(
    req: &ClipRequest,
    cancel: &Arc<AtomicBool>,
    mut progress: impl FnMut(f32),
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&req.dir)
        .map_err(|e| trf!("jobs.could_not_create_the_folder", e = e))?;
    let target = logic::unique_path(&req.dir, &req.name);
    let part = target.with_extension("mp4.part");
    let result = run_ffmpeg(req, &part, cancel, &mut progress);
    match result {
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
    req: &ClipRequest,
    out: &Path,
    cancel: &Arc<AtomicBool>,
    progress: &mut impl FnMut(f32),
) -> Result<(), String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let mut child = command(&bin, req.proxy.as_deref())
        .args(["-rw_timeout", "30000000"])
        .args(logic::clip_args(
            &req.stream,
            req.start,
            req.end,
            req.exact,
            req.watermark.as_ref(),
            out,
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_error(&bin, e))?;

    // stderr is drained separately so a full buffer doesn't stall ffmpeg.
    let mut stderr = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    let stdout = BufReader::new(child.stdout.take().expect("piped"));
    for line in stdout.lines().map_while(Result::ok) {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            break;
        }
        if let Some(p) = logic::parse_progress(&line, req.end - req.start) {
            progress(p);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let stderr = errors.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        Err(tr!("jobs.cancelled").into())
    } else if status.success() {
        Ok(())
    } else {
        Err(last_line(&stderr))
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
        let ok = Command::new("ffmpeg")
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
        assert!(frame(&stream, 5.0, None).is_ok());
        for exact in [false, true] {
            let req = ClipRequest {
                stream: stream.clone(),
                start: 4.0,
                end: 10.0,
                exact,
                dir: dir.clone(),
                name: "کلیپ تست".into(),
                proxy: None,
                watermark: None,
            };
            let mut last = 0.0;
            let out = export(&req, &Arc::default(), |p| last = p).unwrap();
            let probe = load_direct(out.to_str().unwrap(), None).unwrap();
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
            let status = Command::new("ffmpeg")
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
                    exact: false,
                    dir: dir.join("out"),
                    name: format!("{name}-{kind}"),
                    proxy: None,
                    watermark: Some(overlay),
                };
                export(&request, &Arc::default(), |_| {}).unwrap();
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
