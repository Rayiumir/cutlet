//! پخش داخل برنامه: یک ffmpeg تصویر را به‌صورت فریم خام (stdout) و صدا را به‌صورت WAV
//! (سوکت محلی) می‌دهد؛ فریم‌ها در خود پنجره نشان داده می‌شوند و صدا را `ffplay -nodisp` پخش می‌کند.
//! توقف یعنی بستن هر دو پروسه؛ ادامه یعنی شروع دوباره از همان زمان.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rune::Pixels;

use crate::jobs::{PREVIEW_H, PREVIEW_W, command, last_line, spawn_error, tool};
use crate::logic::{self, Stream};

const FPS: u32 = 30;
/// پیام ffmpeg وقتی خروجیِ صدا هیچ جریانی ندارد.
const NO_STREAM: &str = "does not contain any stream";

#[derive(Default)]
struct Shared {
    stopped: AtomicBool,
    children: Mutex<Vec<Child>>,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn children(&self) -> MutexGuard<'_, Vec<Child>> {
        self.children.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// پروسه را برای توقف ثبت می‌کند؛ اگر توقف زودتر رسیده باشد همان‌جا بسته می‌شود.
    fn adopt(&self, mut child: Child) {
        let mut children = self.children();
        if self.stopped() {
            let _ = child.kill();
        }
        children.push(child);
    }

    fn kill_all(&self) {
        for child in self.children().iter_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// دسته‌ی یک پخش در جریان؛ با drop شدن متوقف می‌شود.
pub struct Playback(Arc<Shared>);

impl Drop for Playback {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        self.0.kill_all();
    }
}

pub struct Request {
    pub stream: Stream,
    pub from: f64,
    /// `None` یعنی تا آخر ویدیو.
    pub length: Option<f64>,
    pub proxy: Option<String>,
}

/// `on_time` زمان فعلی ویدیو را می‌دهد. `on_end` فقط وقتی صدا زده می‌شود که پخش خودش
/// تمام شود یا خطا بدهد، نه وقتی کاربر متوقفش کند.
pub fn start(
    request: Request,
    pixels: Pixels,
    on_time: impl FnMut(f64) + Send + 'static,
    on_end: impl FnOnce(Result<(), String>) + Send + 'static,
) -> Playback {
    let shared = Arc::new(Shared::default());
    let worker = shared.clone();
    std::thread::spawn(move || {
        let mut on_time = on_time;
        let mut result = run(&worker, &request, &pixels, &mut on_time, true);
        // ویدیوی بدون صدا: خروجی صوتی خالی می‌ماند و ffmpeg اصلاً شروع نمی‌کند.
        if matches!(&result, Err(e) if e == NO_STREAM) {
            result = run(&worker, &request, &pixels, &mut on_time, false);
        }
        if !worker.stopped() {
            on_end(result);
        }
    });
    Playback(shared)
}

fn run(
    shared: &Arc<Shared>,
    request: &Request,
    pixels: &Pixels,
    on_time: &mut impl FnMut(f64),
    with_audio: bool,
) -> Result<(), String> {
    let bin = tool("FFMPEG", "ffmpeg");
    let mut cmd = command(&bin, request.proxy.as_deref());
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-rw_timeout", "20000000"])
        .args(logic::input_args(&request.stream, request.from));
    let length = request.length.map(|l| format!("{l:.3}"));
    let limit = |cmd: &mut std::process::Command| {
        if let Some(length) = &length {
            cmd.args(["-t", length]);
        }
    };
    let scale = format!(
        "fps={FPS},scale={PREVIEW_W}:{PREVIEW_H}:force_original_aspect_ratio=decrease,\
         pad={PREVIEW_W}:{PREVIEW_H}:(ow-iw)/2:(oh-ih)/2"
    );
    limit(&mut cmd);
    cmd.args(["-map", "0:v:0", "-vf", &scale])
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);

    let finished = Arc::new(AtomicBool::new(false));
    let mut audio = None;
    if with_audio {
        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|e| trf!("playback.audio", e = e))?;
        let port = listener
            .local_addr()
            .map_err(|e| trf!("playback.audio", e = e))?
            .port();
        limit(&mut cmd);
        cmd.args(["-map", "0:a:0?", "-ac", "2", "-ar", "48000", "-f", "wav"])
            .arg(format!("tcp://127.0.0.1:{port}"));
        let (shared, finished) = (shared.clone(), finished.clone());
        audio = Some(std::thread::spawn(move || {
            play_audio(&shared, &listener, &finished)
        }));
    }

    let result = show_video(shared, cmd, &bin, request.from, pixels, on_time);
    finished.store(true, Ordering::SeqCst);
    if let Some(audio) = audio {
        // صدا بافر دارد؛ صبر می‌کنیم تا آخرش پخش شود (توقف کاربر آن را می‌بُرد).
        let _ = audio.join();
    }
    result
}

fn show_video(
    shared: &Shared,
    mut cmd: std::process::Command,
    bin: &str,
    from: f64,
    pixels: &Pixels,
    on_time: &mut impl FnMut(f64),
) -> Result<(), String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_error(bin, e))?;
    let mut video = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    shared.adopt(child);

    let mut frame = vec![0; (PREVIEW_W * PREVIEW_H * 4) as usize];
    let step = Duration::from_secs(1) / FPS;
    let mut due: Option<Instant> = None;
    let mut count = 0u32;
    while !shared.stopped() && video.read_exact(&mut frame).is_ok() {
        let now = Instant::now();
        let mut at = due.unwrap_or(now);
        // بعد از مکث شبکه، ساعت از نو تنظیم می‌شود تا فریم‌ها پشت‌سرهم رد نشوند.
        if now > at + Duration::from_millis(250) {
            at = now;
        }
        std::thread::sleep(at.saturating_duration_since(now));
        due = Some(at + step);
        if shared.stopped() {
            break;
        }
        pixels.set(PREVIEW_W, PREVIEW_H, frame.clone());
        count += 1;
        if count.is_multiple_of(FPS / 4) {
            on_time(from + f64::from(count) / f64::from(FPS));
        }
    }
    drop(video);
    let stderr = errors.join().unwrap_or_default();
    if count > 0 {
        on_time(from + f64::from(count) / f64::from(FPS));
        Ok(())
    } else {
        // دلیل اصلی همیشه در خط آخر نیست.
        let all = String::from_utf8_lossy(&stderr);
        Err(match all.contains(NO_STREAM) {
            true => NO_STREAM.to_owned(),
            false => last_line(&stderr),
        })
    }
}

/// WAV را از ffmpeg می‌گیرد و به ffplay می‌دهد. اگر پخش صدا ممکن نباشد، داده فقط
/// خالی می‌شود تا ffmpeg (و در نتیجه تصویر) متوقف نماند.
fn play_audio(shared: &Shared, listener: &TcpListener, finished: &AtomicBool) {
    let Some(mut socket) = accept(shared, listener, finished) else {
        return;
    };
    let mut player = spawn_audio_player(shared);
    let mut buf = [0; 16 * 1024];
    loop {
        let n = match socket.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if player
            .as_mut()
            .is_some_and(|p| p.write_all(&buf[..n]).is_err())
        {
            player = None;
        }
    }
    drop(player);
    while !shared.stopped()
        && shared
            .children()
            .iter_mut()
            .any(|c| matches!(c.try_wait(), Ok(None)))
    {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn accept(shared: &Shared, listener: &TcpListener, finished: &AtomicBool) -> Option<TcpStream> {
    listener.set_nonblocking(true).ok()?;
    while !shared.stopped() {
        // پیش از accept خوانده می‌شود تا اتصالی که تازه رسیده از دست نرود.
        let done = finished.load(Ordering::SeqCst);
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).ok()?;
                return Some(socket);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && !done => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
    None
}

fn spawn_audio_player(shared: &Shared) -> Option<ChildStdin> {
    let mut child = command(&tool("FFPLAY", "ffplay"), None)
        .args(["-hide_banner", "-loglevel", "quiet", "-nodisp", "-autoexit"])
        .args(["-probesize", "4096", "-analyzeduration", "0"])
        .args(["-f", "wav", "-i", "pipe:0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| eprintln!("audio disabled, ffplay failed: {e}"))
        .ok()?;
    let stdin = child.stdin.take();
    shared.adopt(child);
    stdin
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// `cargo test -- --ignored playback` (نیاز به ffmpeg، ffplay و libx264)
    #[test]
    #[ignore]
    fn playback_runs_in_real_time_and_stops_on_demand() {
        let dir = std::env::temp_dir().join(format!("kc-play-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, audio) in [("av.mp4", true), ("silent.mp4", false)] {
            let mut cmd = std::process::Command::new("ffmpeg");
            cmd.args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360",
            ]);
            if audio {
                cmd.args(["-f", "lavfi", "-i", "sine"]);
            }
            assert!(
                cmd.args(["-t", "8"])
                    .arg(dir.join(name))
                    .status()
                    .unwrap()
                    .success()
            );

            let request = |length| Request {
                stream: Stream {
                    url: dir.join(name).to_string_lossy().into_owned(),
                    headers: vec![],
                },
                from: 1.0,
                length,
                proxy: None,
            };
            let (tx, rx) = mpsc::channel();
            let (time_tx, times) = mpsc::channel();
            let pixels = Pixels::new();
            let began = Instant::now();
            let playing = start(
                request(Some(2.0)),
                pixels.clone(),
                move |t| time_tx.send(t).unwrap(),
                move |r| tx.send(r).unwrap(),
            );
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(15)).unwrap(),
                Ok(()),
                "{name}"
            );
            let took = began.elapsed().as_secs_f64();
            assert!((1.8..6.0).contains(&took), "{name}: {took}");
            assert!((times.try_iter().last().unwrap() - 3.0).abs() < 0.2);
            assert_eq!(pixels.size(), (PREVIEW_W, PREVIEW_H));
            drop(playing);

            let (tx, rx) = mpsc::channel();
            let playing = start(request(None), pixels, |_| {}, move |r| tx.send(r).unwrap());
            std::thread::sleep(Duration::from_millis(900));
            let stopping = Instant::now();
            drop(playing);
            assert!(stopping.elapsed() < Duration::from_secs(1));
            // متوقف‌شده: on_end صدا زده نمی‌شود.
            assert!(rx.recv_timeout(Duration::from_secs(3)).is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
