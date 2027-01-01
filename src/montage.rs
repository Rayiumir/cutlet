//! Joining trimmed parts, extra videos and GIFs into one video, with an optional audio track.
//! Pure logic: it only builds the ffmpeg arguments.

use std::path::{Path, PathBuf};

use crate::convert::Encode;
use crate::logic::{self, Intro, Rotation};
use crate::watermark::Overlay;

/// The kind of a placed timeline element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemKind {
    /// A trimmed section of a video file.
    #[default]
    VideoClip,
    /// A GIF that repeats to fill its length.
    Gif,
    /// Audio only, mixed with other audio on its track.
    AudioTrack,
}

impl ItemKind {
    pub const ALL: [ItemKind; 3] = [
        ItemKind::VideoClip,
        ItemKind::Gif,
        ItemKind::AudioTrack,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ItemKind::VideoClip => "video",
            ItemKind::Gif => "gif",
            ItemKind::AudioTrack => "audio",
        }
    }

    pub fn is_video(self) -> bool {
        matches!(self, ItemKind::VideoClip | ItemKind::Gif)
    }
}

/// One element placed on the timeline at an absolute position.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineItem {
    pub id: u64,
    pub kind: ItemKind,
    pub path: PathBuf,
    /// Start time within the source file, in seconds.
    pub source_start: f64,
    /// Duration on the timeline, in seconds.
    pub length: f64,
    /// Start time on the timeline, in seconds.
    pub timeline_start: f64,
    /// Track index (0 = top). Items on different video tracks overlay; items on the same
    /// track play in timeline order.
    pub track: usize,
    /// Whether the source has an audio stream to mix.
    pub has_audio: bool,
    /// Cut from the open video, so the chosen rotation applies to it.
    pub rotate: bool,
    /// Repeat the file (a GIF) until `length` is reached.
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioMode {
    /// Play the tracks together.
    #[default]
    Mix,
    /// Play only the top audio track.
    Replace,
}

impl AudioMode {
    pub const ALL: [AudioMode; 2] = [AudioMode::Mix, AudioMode::Replace];
}

/// A complete timeline: all placed items plus settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub items: Vec<TimelineItem>,
    pub audio_mode: AudioMode,
}

impl Timeline {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            audio_mode: AudioMode::default(),
        }
    }

    /// Total length of the timeline in seconds.
    pub fn duration(&self) -> f64 {
        self.items
            .iter()
            .map(|i| i.timeline_start + i.length)
            .fold(0.0, f64::max)
    }

    /// Highest track index used plus one.
    pub fn track_count(&self) -> usize {
        self.items.iter().map(|i| i.track).max().unwrap_or(0) + 1
    }

    pub fn video_items(&self) -> Vec<&TimelineItem> {
        self.items.iter().filter(|i| i.kind.is_video()).collect()
    }

    pub fn audio_items(&self) -> Vec<&TimelineItem> {
        self.items
            .iter()
            .filter(|i| i.kind == ItemKind::AudioTrack)
            .collect()
    }
}

pub struct Montage<'a> {
    pub timeline: &'a Timeline,
    /// Size of the joined picture; other shapes get black bars.
    pub size: (u32, u32),
    pub fps: f64,
    pub rotation: Rotation,
    pub watermark: Option<&'a Overlay>,
    pub intro: Option<&'a Intro>,
}

impl Montage<'_> {
    /// Total length of the timeline in seconds.
    pub fn duration(&self) -> f64 {
        self.timeline.duration()
    }

    /// The complete ffmpeg command line.
    pub fn args(&self, encode: &Encode, muxer: &str, out: &Path) -> Vec<String> {
        let timeline = self.timeline;
        let total = timeline.duration().max(0.001);
        let (width, height) = self.size;
        let fit = logic::fit_filter((width - width % 2, height - height % 2));
        let fps = self.fps;
        let mut args: Vec<String> = [
            "-hide_banner", "-loglevel", "error", "-nostdin", "-y",
        ]
        .map(String::from)
        .to_vec();

        let video_items: Vec<&TimelineItem> = timeline.video_items();
        let audio_items: Vec<&TimelineItem> = timeline.audio_items();

        // Inputs: each video item, an optional black base, then each audio item.
        let mut input_count = 0usize;
        for item in &video_items {
            if item.repeat {
                args.extend(["-stream_loop".into(), "-1".into()]);
            }
            args.extend([
                "-ss".into(),
                format!("{:.3}", item.source_start),
                "-t".into(),
                format!("{:.3}", item.length),
                "-i".into(),
                item.path.to_string_lossy().into_owned(),
            ]);
            input_count += 1;
        }
        let has_video = !video_items.is_empty();
        let base_index = if has_video {
            args.extend([
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!(
                    "color=c=black:s={width}x{height}:r={fps}:d={total:.3}"
                ),
            ]);
            input_count += 1;
            Some(input_count - 1)
        } else {
            None
        };
        for item in &audio_items {
            args.extend(["-i".into(), item.path.to_string_lossy().into_owned()]);
            input_count += 1;
        }

        const SOUND: &str = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";
        let mut steps: Vec<String> = Vec::new();

        // ---- Video: place each item on the timeline via overlay compositing ----
        let mut comp: Option<String> = None;
        if has_video {
            for (seq, item) in video_items.iter().enumerate() {
                let rotate = item
                    .rotate
                    .then(|| self.rotation.filter())
                    .flatten()
                    .map(|f| format!("{f},"))
                    .unwrap_or_default();
                steps.push(format!(
                    "[{seq}:v:0]{rotate}{fit},fps={fps},format=yuv420p,\
                     trim=duration={len:.3},setpts=PTS-STARTPTS+({ts:.3})/TB[v{seq}]",
                    seq = seq,
                    rotate = rotate,
                    fit = fit,
                    fps = fps,
                    len = item.length,
                    ts = item.timeline_start,
                ));
            }
            comp = Some(format!("[{}:v]", base_index.unwrap()));
            for (seq, item) in video_items.iter().enumerate() {
                let next = format!("[c{seq}]");
                steps.push(format!(
                    "{}[v{}]overlay=enable=between(t\\,{:.3}\\,{:.3}){}",
                    comp.as_ref().unwrap(),
                    seq,
                    item.timeline_start,
                    item.timeline_start + item.length,
                    next,
                ));
                comp = Some(next);
            }
            steps.push(format!(
                "{}crop=trunc(iw/2)*2:trunc(ih/2)*2,format={}[v]",
                comp.as_ref().unwrap(),
                encode.pix_fmt
            ));
        }

        // ---- Audio: extract, trim, delay to timeline position, then mix ----
        let mut audio_labels: Vec<String> = Vec::new();
        let audio_input_index = |jj: usize| -> usize {
            base_index.map_or(0, |b| b + 1) + jj
        };
        for (jj, item) in audio_items.iter().enumerate() {
            let idx = audio_input_index(jj);
            let label = format!("[{idx}:a:0]{SOUND},atrim=duration={:.3}", item.length);
            let trimmed = format!("[a{jj}]");
            steps.push(format!("{label}{trimmed}"));
            let ms = (item.timeline_start * 1000.0).round() as i64;
            steps.push(format!(
                "[a{jj}]adelay={ms}|{ms}[ad{jj}]"
            ));
            audio_labels.push(format!("[ad{jj}]"));
        }

        // Audio from video items: they share the video input index.
        let mut va_seq = 0usize;
        for (seq, item) in video_items.iter().enumerate() {
            if !item.has_audio {
                continue;
            }
            let ms = (item.timeline_start * 1000.0).round() as i64;
            let trimmed = format!("[va{va_seq}]");
            steps.push(format!(
                "[{seq}:a:0]{SOUND},atrim=duration={:.3}{trimmed}",
                item.length
            ));
            steps.push(format!(
                "[va{va_seq}]adelay={ms}|{ms}[vad{va_seq}]"
            ));
            audio_labels.push(format!("[vad{va_seq}]"));
            va_seq += 1;
        }

        let has_audio = !audio_labels.is_empty();
        if has_audio {
            let joined = audio_labels.join("");
            match timeline.audio_mode {
                AudioMode::Mix => {
                    steps.push(format!(
                        "{joined}amix=inputs={n}:duration=longest[mixed]",
                        n = audio_labels.len()
                    ));
                    steps.push("[mixed]anull[aout]".to_string());
                }
                AudioMode::Replace => {
                    // Use the last (top) audio track; silence the rest.
                    let top = audio_labels.last().unwrap();
                    steps.push(format!("{top}anull[aout]"));
                    for label in &audio_labels {
                        if label != top {
                            steps.push(format!("{label}anullsink"));
                        }
                    }
                }
            }
        }

        // ---- Video picture chain: watermark, intro, finish ----
        if has_video {
            let mut label = "v";
            if let Some(overlay) = self.watermark {
                let widx = input_count;
                args.extend(logic::overlay_input_args(overlay.size()));
                args.extend(["-i".into(), overlay.file().to_string_lossy().into_owned()]);
                input_count += 1;
                steps.push(format!(
                    "[{label}][{widx}:v]overlay=x='{}':y='{}'[marked]",
                    overlay.x, overlay.y
                ));
                label = "marked";
            }
            if let Some(intro) = self.intro {
                let iidx = input_count;
                args.extend(["-i".into(), intro.image.to_string_lossy().into_owned()]);
                input_count += 1;
                steps.push(format!("[{iidx}:v]{}[image]", fit_filter(intro.size)));
                steps.push(format!(
                    "[{label}][image]overlay=enable='lt(t,{:.3})'[introduced]",
                    intro.duration
                ));
                label = "introduced";
            }
            let mut last = format!("[{label}]crop=trunc(iw/2)*2:trunc(ih/2)*2");
            for step in &encode.finish {
                last.push(',');
                last.push_str(step);
            }
            last.push_str(&format!(",format={}[vout]", encode.pix_fmt));
            steps.push(last);
        }

        args.extend(["-filter_complex".into(), steps.join(";")]);
        if has_video {
            args.extend(["-map".into(), "[vout]".into()]);
        }
        if has_audio {
            args.extend(["-map".into(), "[aout]".into()]);
        }
        args.extend(["-t".into(), format!("{:.3}", total)]);
        args.extend(encode.args.iter().cloned());
        args.extend(logic::output_args(muxer, out));
        args
    }
}

fn fit_filter((width, height): (u32, u32)) -> String {
    format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_is_max_end() {
        let timeline = Timeline {
            items: vec![
                TimelineItem {
                    id: 0,
                    kind: ItemKind::VideoClip,
                    path: PathBuf::from("a.mp4"),
                    source_start: 0.0,
                    length: 5.0,
                    timeline_start: 0.0,
                    track: 0,
                    has_audio: false,
                    rotate: false,
                    repeat: false,
                },
                TimelineItem {
                    id: 1,
                    kind: ItemKind::VideoClip,
                    path: PathBuf::from("b.mp4"),
                    source_start: 10.0,
                    length: 3.0,
                    timeline_start: 10.0,
                    track: 0,
                    has_audio: false,
                    rotate: false,
                    repeat: false,
                },
                TimelineItem {
                    id: 2,
                    kind: ItemKind::VideoClip,
                    path: PathBuf::from("c.mp4"),
                    source_start: 2.0,
                    length: 4.0,
                    timeline_start: 2.0,
                    track: 1,
                    has_audio: false,
                    rotate: false,
                    repeat: false,
                },
            ],
            audio_mode: AudioMode::Mix,
        };
        assert_eq!(timeline.duration(), 13.0);
        assert_eq!(timeline.track_count(), 2);
    }

    #[test]
    fn empty_timeline_duration_is_zero() {
        let timeline = Timeline::new();
        assert_eq!(timeline.duration(), 0.0);
        assert_eq!(timeline.track_count(), 1);
    }
}
