//! Codec, container and encoder choices. Pure logic: what FFmpeg can do is passed in as
//! [`Capabilities`], so every decision here can be tested.

use std::collections::HashSet;

use crate::preset::{OutputFormat, Quality};

macro_rules! choices {
    ($name:ident { $($variant:ident = ($id:literal, $label:literal)),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name {
            #[default]
            $($variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn id(self) -> &'static str {
                match self { $($name::$variant => $id),+ }
            }

            #[allow(dead_code)] // not every menu shows these
            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label),+ }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.id() == id)
            }
        }
    };
}

choices!(VideoCodec {
    Auto = ("auto", "Auto"),
    H264 = ("h264", "H.264 (x264)"),
    H265 = ("h265", "H.265 (x265)"),
    Vp9 = ("vp9", "VP9"),
    Divx = ("divx", "DivX"),
    Xvid = ("xvid", "Xvid"),
    Vvc = ("vvc", "H.266 (x266 / VVenC)"),
});

choices!(AudioCodec {
    Auto = ("auto", "Auto"),
    Aac = ("aac", "AAC"),
    HeAacV2 = ("he-aac-v2", "HE-AAC v2"),
    Opus = ("opus", "Opus"),
    Vorbis = ("vorbis", "Ogg Vorbis"),
    Mp3 = ("mp3", "MP3"),
});

choices!(VideoProfile {
    Auto = ("auto", "Auto"),
    Baseline = ("baseline", "Baseline"),
    Main = ("main", "Main"),
    High = ("high", "High"),
    High10 = ("high10", "High10"),
    High422 = ("high422", "High422"),
    High444 = ("high444", "High444"),
});

choices!(SpeedPreset {
    Medium = ("medium", "Medium"),
    UltraFast = ("ultrafast", "Ultra Fast"),
    VeryFast = ("veryfast", "Very Fast"),
    Faster = ("faster", "Faster"),
    Fast = ("fast", "Fast"),
    Slow = ("slow", "Slow"),
    Slower = ("slower", "Slower"),
    VerySlow = ("veryslow", "Very Slow"),
    Placebo = ("placebo", "Placebo"),
});

impl SpeedPreset {
    /// The order shown in the menu: fastest first.
    pub const MENU: [SpeedPreset; 9] = [
        SpeedPreset::UltraFast,
        SpeedPreset::VeryFast,
        SpeedPreset::Faster,
        SpeedPreset::Fast,
        SpeedPreset::Medium,
        SpeedPreset::Slow,
        SpeedPreset::Slower,
        SpeedPreset::VerySlow,
        SpeedPreset::Placebo,
    ];
}

choices!(RateMode {
    Crf = ("crf", "CRF"),
    Average = ("average", "ABR"),
});

choices!(Channels {
    Auto = ("auto", "Auto"),
    Mono = ("1", "Mono"),
    Stereo = ("2", "Stereo"),
    Surround51 = ("6", "5.1"),
    Surround71 = ("8", "7.1"),
});

impl Channels {
    fn count(self) -> Option<u32> {
        self.id().parse().ok()
    }
}

choices!(SampleRate {
    Auto = ("auto", "Auto"),
    Hz8000 = ("8000", "8000 Hz"),
    Hz16000 = ("16000", "16000 Hz"),
    Hz22050 = ("22050", "22050 Hz"),
    Hz32000 = ("32000", "32000 Hz"),
    Hz44100 = ("44100", "44100 Hz"),
    Hz48000 = ("48000", "48000 Hz"),
    Hz96000 = ("96000", "96000 Hz"),
});

impl SampleRate {
    fn hz(self) -> Option<u32> {
        self.id().parse().ok()
    }
}

/// The "Customize" settings, as typed. Empty text means "leave it to the quality preset".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Custom {
    pub video_codec: VideoCodec,
    pub audio_codec: AudioCodec,
    pub profile: VideoProfile,
    pub speed: SpeedPreset,
    pub rate_mode: RateMode,
    pub crf: String,
    pub video_kbps: String,
    pub resolution: String,
    pub fps: String,
    pub aspect: String,
    pub audio_kbps: String,
    pub channels: Channels,
    pub sample_rate: SampleRate,
    /// Extra x264 or x265 settings, `key=value:key=value`.
    pub params: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    Resolution,
    Fps,
    Aspect,
    Crf,
    VideoBitrate,
    AudioBitrate,
    Params,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConvertError {
    Invalid(Invalid),
    /// The FFmpeg in use cannot write this container.
    MissingMuxer(&'static str),
    /// The FFmpeg in use has no encoder for this codec.
    MissingEncoder(&'static str),
    /// The container cannot hold this codec.
    Incompatible(&'static str, &'static str),
    ProfileUnsupported,
    ParamsUnsupported,
    /// The codec cannot use this channel count or sample rate.
    AudioLayout(&'static str),
    NoAudio,
}

impl From<Invalid> for ConvertError {
    fn from(value: Invalid) -> Self {
        ConvertError::Invalid(value)
    }
}

#[derive(Debug, Default, PartialEq)]
struct Parsed {
    resolution: Option<(u32, u32)>,
    fps: Option<f64>,
    aspect: Option<(u32, u32)>,
    crf: Option<u32>,
    video_kbps: Option<u32>,
    audio_kbps: Option<u32>,
}

fn optional<T>(
    text: &str,
    invalid: Invalid,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, Invalid> {
    match text.trim() {
        "" => Ok(None),
        text => parse(text).map(Some).ok_or(invalid),
    }
}

fn pair(text: &str, separators: &[char]) -> Option<(u32, u32)> {
    let (a, b) = text.split_once(|c| separators.contains(&c))?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn number_in(text: &str, range: std::ops::RangeInclusive<u32>) -> Option<u32> {
    text.parse().ok().filter(|v| range.contains(v))
}

impl Custom {
    fn parse(&self) -> Result<Parsed, Invalid> {
        let crf_mode = self.rate_mode == RateMode::Crf;
        let params = self.params.trim();
        let good_params = params.split(':').all(|entry| {
            let key = entry.split('=').next().unwrap_or_default();
            !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        }) && !params.chars().any(char::is_control);
        if !params.is_empty() && !good_params {
            return Err(Invalid::Params);
        }
        let parsed = Parsed {
            // Even sizes only: 4:2:0 video cannot have an odd width or height.
            resolution: optional(&self.resolution, Invalid::Resolution, |t| {
                pair(t, &['x', 'X', '×', '*'])
                    .filter(|&(w, h)| [w, h].iter().all(|v| (16..=8192).contains(v) && v % 2 == 0))
            })?,
            fps: optional(&self.fps, Invalid::Fps, |t| {
                t.parse::<f64>().ok().filter(|v| (1.0..=240.0).contains(v))
            })?,
            aspect: optional(&self.aspect, Invalid::Aspect, |t| {
                pair(t, &[':', '/']).filter(|&(a, b)| a > 0 && b > 0)
            })?,
            crf: if crf_mode {
                optional(&self.crf, Invalid::Crf, |t| number_in(t, 0..=63))?
            } else {
                None
            },
            video_kbps: if crf_mode {
                None
            } else {
                Some(number_in(self.video_kbps.trim(), 16..=400_000).ok_or(Invalid::VideoBitrate)?)
            },
            audio_kbps: optional(&self.audio_kbps, Invalid::AudioBitrate, |t| {
                number_in(t, 8..=1536)
            })?,
        };
        Ok(parsed)
    }

    /// The requested output size, if one was typed correctly.
    pub fn resolution(&self) -> Option<(u32, u32)> {
        pair(self.resolution.trim(), &['x', 'X', '×', '*'])
    }

    /// Total bits per second when both bitrates are known, for the size estimate.
    pub fn bitrate_bps(&self, audio_only: bool) -> Option<f64> {
        let parsed = self.parse().ok()?;
        let audio = f64::from(parsed.audio_kbps.unwrap_or(160)) * 1000.0;
        if audio_only {
            return parsed.audio_kbps.map(|_| audio);
        }
        parsed.video_kbps.map(|v| f64::from(v) * 1000.0 + audio)
    }
}

/// What the FFmpeg in use can write.
#[derive(Clone, Debug, Default)]
pub struct Capabilities {
    pub encoders: HashSet<String>,
    pub muxers: HashSet<String>,
}

impl Capabilities {
    /// Parses the output of `ffmpeg -encoders` and `ffmpeg -muxers`.
    pub fn parse(encoders: &str, muxers: &str) -> Self {
        // Both lists start after a line of dashes.
        let names = |text: &str| {
            text.lines()
                .skip_while(|l| {
                    let l = l.trim();
                    l.is_empty() || !l.chars().all(|c| c == '-')
                })
                .skip(1)
                .filter_map(|l| l.split_whitespace().nth(1))
                .flat_map(|name| name.split(','))
                .map(str::to_owned)
                .collect()
        };
        Capabilities {
            encoders: names(encoders),
            muxers: names(muxers),
        }
    }

    fn first(&self, names: &[&'static str]) -> Option<&'static str> {
        names.iter().copied().find(|n| self.encoders.contains(*n))
    }
}

/// The codecs of the source, as ffprobe names them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceCodecs {
    pub video: Option<String>,
    pub audio: Option<String>,
}

/// How to encode one output.
#[derive(Clone, Debug, PartialEq)]
pub struct Encode {
    /// Codec options.
    pub args: Vec<String>,
    /// Streams are copied; the picture is not touched.
    pub copy: bool,
    pub has_video: bool,
    pub has_audio: bool,
    /// Resize step, applied before the watermark.
    pub resize: Option<String>,
    /// Frame rate and aspect steps, applied after the overlays.
    pub finish: Vec<String>,
    pub pix_fmt: &'static str,
    /// Audio filter needed by the chosen encoder.
    pub audio_filter: Option<&'static str>,
}

fn video_allowed(format: OutputFormat, codec: VideoCodec) -> bool {
    use VideoCodec::{Auto, Divx, H264, H265, Vp9, Vvc, Xvid};
    match format {
        OutputFormat::Mp4 => codec != Auto,
        OutputFormat::Mkv => !matches!(codec, Auto | Vvc),
        OutputFormat::Mov => matches!(codec, H264 | H265 | Divx | Xvid),
        OutputFormat::Webm => codec == Vp9,
        OutputFormat::Avi => matches!(codec, H264 | Divx | Xvid),
        _ => false,
    }
}

fn audio_allowed(format: OutputFormat, codec: AudioCodec) -> bool {
    use AudioCodec::{Aac, Auto, HeAacV2, Mp3, Opus, Vorbis};
    match format {
        OutputFormat::Mp4 => matches!(codec, Aac | HeAacV2 | Mp3 | Opus),
        OutputFormat::Mov => matches!(codec, Aac | HeAacV2 | Mp3),
        OutputFormat::Mkv | OutputFormat::Mka => codec != Auto,
        OutputFormat::Webm | OutputFormat::Ogg => matches!(codec, Opus | Vorbis),
        OutputFormat::Avi => matches!(codec, Aac | Mp3),
        OutputFormat::Mp3 => codec == Mp3,
        OutputFormat::M4a => matches!(codec, Aac | HeAacV2),
        OutputFormat::Opus => codec == Opus,
    }
}

fn video_encoders(codec: VideoCodec) -> &'static [&'static str] {
    match codec {
        VideoCodec::Auto => &[],
        VideoCodec::H264 => &["libx264"],
        VideoCodec::H265 => &["libx265"],
        VideoCodec::Vp9 => &["libvpx-vp9"],
        VideoCodec::Divx => &["mpeg4"],
        VideoCodec::Xvid => &["libxvid", "mpeg4"],
        VideoCodec::Vvc => &["libvvenc"],
    }
}

fn audio_encoders(codec: AudioCodec) -> &'static [&'static str] {
    match codec {
        AudioCodec::Auto => &[],
        AudioCodec::Aac => &["aac"],
        // FFmpeg's own AAC encoder cannot write HE-AAC.
        AudioCodec::HeAacV2 => &["libfdk_aac"],
        AudioCodec::Opus => &["libopus", "opus"],
        AudioCodec::Vorbis => &["libvorbis", "vorbis"],
        AudioCodec::Mp3 => &["libmp3lame", "libshine", "mp3_mf"],
    }
}

/// The codec to use: the requested one, or for `Auto` the first that fits and is available.
fn choose_video(
    format: OutputFormat,
    wanted: VideoCodec,
    caps: &Capabilities,
) -> Result<(VideoCodec, &'static str), ConvertError> {
    use VideoCodec::{H264, H265, Vp9, Xvid};
    let auto: &[VideoCodec] = match format {
        OutputFormat::Webm => &[Vp9],
        OutputFormat::Avi => &[Xvid, H264],
        _ => &[H264, H265],
    };
    if wanted != VideoCodec::Auto {
        if !video_allowed(format, wanted) {
            return Err(ConvertError::Incompatible(format.label(), wanted.label()));
        }
        return caps
            .first(video_encoders(wanted))
            .map(|e| (wanted, e))
            .ok_or(ConvertError::MissingEncoder(wanted.label()));
    }
    auto.iter()
        .find_map(|&c| caps.first(video_encoders(c)).map(|e| (c, e)))
        .ok_or(ConvertError::MissingEncoder(auto[0].label()))
}

fn choose_audio(
    format: OutputFormat,
    wanted: AudioCodec,
    caps: &Capabilities,
) -> Result<(AudioCodec, &'static str), ConvertError> {
    use AudioCodec::{Aac, Mp3, Opus, Vorbis};
    let auto: &[AudioCodec] = match format {
        OutputFormat::Webm | OutputFormat::Opus => &[Opus, Vorbis],
        OutputFormat::Ogg => &[Vorbis, Opus],
        OutputFormat::Avi | OutputFormat::Mp3 => &[Mp3, Aac],
        _ => &[Aac, Mp3, Opus],
    };
    if wanted != AudioCodec::Auto {
        if !audio_allowed(format, wanted) {
            return Err(ConvertError::Incompatible(format.label(), wanted.label()));
        }
        return caps
            .first(audio_encoders(wanted))
            .map(|e| (wanted, e))
            .ok_or(ConvertError::MissingEncoder(wanted.label()));
    }
    auto.iter()
        .filter(|&&c| audio_allowed(format, c))
        .find_map(|&c| caps.first(audio_encoders(c)).map(|e| (c, e)))
        .ok_or(ConvertError::MissingEncoder(auto[0].label()))
}

/// Whether the source streams can be put into `format` as they are.
pub fn can_copy(format: OutputFormat, source: &SourceCodecs) -> bool {
    let video = source.video.as_deref();
    let audio = source.audio.as_deref();
    if format.is_audio() {
        let fits = |a: &str| match format {
            OutputFormat::Mp3 => a == "mp3",
            OutputFormat::M4a => a == "aac",
            OutputFormat::Ogg => a == "vorbis" || a == "opus",
            OutputFormat::Opus => a == "opus",
            _ => true,
        };
        return audio.is_some_and(fits);
    }
    let fits = |value: Option<&str>, list: &[&str]| value.is_none_or(|v| list.contains(&v));
    match format {
        OutputFormat::Mkv => true,
        OutputFormat::Mp4 => {
            fits(video, &["h264", "hevc", "mpeg4", "vp9", "av1", "vvc"])
                && fits(audio, &["aac", "mp3", "opus", "ac3"])
        }
        OutputFormat::Mov => {
            fits(video, &["h264", "hevc", "mpeg4", "prores"])
                && fits(audio, &["aac", "mp3", "ac3", "pcm_s16le"])
        }
        OutputFormat::Webm => {
            fits(video, &["vp8", "vp9", "av1"]) && fits(audio, &["opus", "vorbis"])
        }
        OutputFormat::Avi => fits(video, &["mpeg4", "mjpeg"]) && fits(audio, &["mp3", "ac3"]),
        _ => false,
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn quality_index(quality: Quality) -> usize {
    match quality {
        Quality::High => 0,
        Quality::FastCopy | Quality::Balanced => 1,
        Quality::Compact => 2,
    }
}

/// Decides how to encode. `touched` means a filter changes the picture or the sound, so
/// nothing can be copied. `source` is `None` when it is not known yet.
pub fn plan(
    format: OutputFormat,
    quality: Quality,
    custom: Option<&Custom>,
    touched: bool,
    source: Option<&SourceCodecs>,
    caps: &Capabilities,
) -> Result<Encode, ConvertError> {
    if !caps.muxers.contains(format.muxer()) {
        return Err(ConvertError::MissingMuxer(format.label()));
    }
    let parsed = match custom {
        Some(custom) => custom.parse()?,
        None => Parsed::default(),
    };
    let audio_only = format.is_audio();
    if audio_only && source.is_some_and(|s| s.audio.is_none()) {
        return Err(ConvertError::NoAudio);
    }
    let mut encode = Encode {
        args: Vec::new(),
        copy: false,
        has_video: !audio_only,
        has_audio: true,
        resize: None,
        finish: Vec::new(),
        pix_fmt: "yuv420p",
        audio_filter: None,
    };

    // Fast copy, but only when the container accepts what the source holds.
    if quality.is_copy()
        && custom.is_none()
        && !touched
        && source.is_none_or(|s| can_copy(format, s))
    {
        encode.copy = true;
        encode.args = strings(&["-c", "copy"]);
        return Ok(encode);
    }

    let level = quality_index(quality);
    let settings = custom.cloned().unwrap_or_else(|| Custom {
        speed: SpeedPreset::VeryFast,
        ..Default::default()
    });

    if !audio_only {
        let (codec, encoder) = choose_video(format, settings.video_codec, caps)?;
        video_args(
            &mut encode,
            format,
            codec,
            encoder,
            &settings,
            &parsed,
            level,
        )?;
        if let Some((w, h)) = parsed.resolution {
            encode.resize = Some(format!("scale={w}:{h}"));
        }
        if let Some(fps) = parsed.fps {
            // 23.976 is the usual short form of 24000/1001.
            let value = if (fps - 23.976).abs() < 1e-9 {
                "24000/1001".to_owned()
            } else {
                fps.to_string()
            };
            encode.finish.push(format!("fps={value}"));
        }
        if let Some((a, b)) = parsed.aspect {
            encode.finish.push(format!("setdar={a}/{b}"));
        }
    }

    let (codec, encoder) = choose_audio(format, settings.audio_codec, caps)?;
    audio_args(&mut encode, codec, encoder, &settings, &parsed, level)?;
    Ok(encode)
}

fn video_args(
    encode: &mut Encode,
    format: OutputFormat,
    codec: VideoCodec,
    encoder: &'static str,
    settings: &Custom,
    parsed: &Parsed,
    level: usize,
) -> Result<(), ConvertError> {
    use VideoProfile as P;
    let args = &mut encode.args;
    let mut push = |name: &str, value: &str| args.extend([name.to_owned(), value.to_owned()]);
    push("-c:v", encoder);

    let profile = settings.profile;
    let (profile_name, pix_fmt) = match (codec, profile) {
        (_, P::Auto) => (None, "yuv420p"),
        (VideoCodec::H264, P::Baseline | P::Main | P::High) => (Some(profile.id()), "yuv420p"),
        (VideoCodec::H264, P::High10) => (Some("high10"), "yuv420p10le"),
        (VideoCodec::H264, P::High422) => (Some("high422"), "yuv422p"),
        (VideoCodec::H264, P::High444) => (Some("high444"), "yuv444p"),
        // x265 has its own names for the same ideas.
        (VideoCodec::H265, P::Main) => (Some("main"), "yuv420p"),
        (VideoCodec::H265, P::High10) => (Some("main10"), "yuv420p10le"),
        (VideoCodec::H265, P::High422) => (Some("main422-10"), "yuv422p10le"),
        (VideoCodec::H265, P::High444) => (Some("main444-8"), "yuv444p"),
        _ => return Err(ConvertError::ProfileUnsupported),
    };
    encode.pix_fmt = pix_fmt;
    if let Some(name) = profile_name {
        push("-profile:v", name);
    }

    let speed = settings.speed;
    match codec {
        VideoCodec::H264 | VideoCodec::H265 => push("-preset", speed.id()),
        VideoCodec::Vvc => push(
            "-preset",
            match speed {
                SpeedPreset::UltraFast | SpeedPreset::VeryFast | SpeedPreset::Faster => "faster",
                SpeedPreset::Fast => "fast",
                SpeedPreset::Medium => "medium",
                SpeedPreset::Slow => "slow",
                SpeedPreset::Slower | SpeedPreset::VerySlow | SpeedPreset::Placebo => "slower",
            },
        ),
        VideoCodec::Vp9 => {
            let (deadline, cpu) = match speed {
                SpeedPreset::UltraFast => ("realtime", "8"),
                SpeedPreset::VeryFast => ("good", "5"),
                SpeedPreset::Faster => ("good", "4"),
                SpeedPreset::Fast => ("good", "3"),
                SpeedPreset::Medium => ("good", "2"),
                SpeedPreset::Slow => ("good", "1"),
                SpeedPreset::Slower | SpeedPreset::VerySlow => ("good", "0"),
                SpeedPreset::Placebo => ("best", "0"),
            };
            push("-deadline", deadline);
            push("-cpu-used", cpu);
            push("-row-mt", "1");
        }
        _ => {}
    }

    if let Some(kbps) = parsed.video_kbps {
        push("-b:v", &format!("{kbps}k"));
    } else {
        match codec {
            VideoCodec::H264 | VideoCodec::H265 => {
                let default = if codec == VideoCodec::H264 {
                    [18, 22, 28]
                } else {
                    [21, 25, 31]
                }[level];
                let crf = parsed.crf.unwrap_or(default);
                // x264 and x265 stop at 51; lossless needs a profile that allows it.
                if crf > 51 || (crf == 0 && !matches!(profile, P::Auto | P::High444)) {
                    return Err(Invalid::Crf.into());
                }
                push("-crf", &crf.to_string());
            }
            VideoCodec::Vp9 => {
                push(
                    "-crf",
                    &parsed.crf.unwrap_or([28, 32, 38][level]).to_string(),
                );
                push("-b:v", "0");
            }
            VideoCodec::Vvc => {
                push(
                    "-qp",
                    &parsed.crf.unwrap_or([27, 32, 37][level]).to_string(),
                );
            }
            // MPEG-4 has no CRF; the value is mapped onto its 1–31 quantizer scale.
            _ => {
                let q = parsed
                    .crf
                    .map_or([2, 4, 8][level], |crf| 1 + crf.min(51) * 30 / 51);
                push("-q:v", &q.to_string());
            }
        }
    }

    let params = settings.params.trim();
    if !params.is_empty() {
        match codec {
            VideoCodec::H264 => push("-x264-params", params),
            VideoCodec::H265 => push("-x265-params", params),
            _ => return Err(ConvertError::ParamsUnsupported),
        }
    }

    // Tags that players look for.
    let tagged = matches!(format, OutputFormat::Avi | OutputFormat::Mkv);
    match codec {
        VideoCodec::Divx if tagged => push("-vtag", "DIVX"),
        VideoCodec::Xvid if tagged => push("-vtag", "XVID"),
        VideoCodec::H265 if matches!(format, OutputFormat::Mp4 | OutputFormat::Mov) => {
            push("-tag:v", "hvc1");
        }
        _ => {}
    }
    Ok(())
}

fn audio_args(
    encode: &mut Encode,
    codec: AudioCodec,
    encoder: &'static str,
    settings: &Custom,
    parsed: &Parsed,
    level: usize,
) -> Result<(), ConvertError> {
    let mut channels = settings.channels.count();
    let rate = settings.sample_rate.hz();
    let refuse = ConvertError::AudioLayout(codec.label());
    match codec {
        AudioCodec::HeAacV2 => {
            // Parametric stereo exists only for two channels.
            if channels.is_some_and(|c| c != 2) {
                return Err(refuse);
            }
            channels = Some(2);
        }
        AudioCodec::Mp3 => {
            if channels.is_some_and(|c| c > 2) || rate.is_some_and(|r| r > 48_000) {
                return Err(refuse);
            }
        }
        AudioCodec::Opus => {
            if rate.is_some_and(|r| ![8000, 16_000, 48_000].contains(&r)) {
                return Err(refuse);
            }
            // libopus rejects the "side" surround layouts many videos use.
            encode.audio_filter = Some("aformat=channel_layouts=7.1|5.1|stereo|mono");
        }
        AudioCodec::Vorbis if encoder == "vorbis" => {
            if channels.is_some_and(|c| c != 2) {
                return Err(refuse);
            }
            channels = Some(2);
        }
        _ => {}
    }
    let args = &mut encode.args;
    let mut push = |name: &str, value: &str| args.extend([name.to_owned(), value.to_owned()]);
    push("-c:a", encoder);
    if codec == AudioCodec::HeAacV2 {
        push("-profile:a", "aac_he_v2");
    }
    // FFmpeg's built-in Opus and Vorbis encoders must be allowed explicitly.
    if matches!(encoder, "opus" | "vorbis") {
        push("-strict", "-2");
    }
    let default = match codec {
        AudioCodec::HeAacV2 => [64, 48, 32],
        AudioCodec::Opus => [160, 128, 96],
        _ => [192, 160, 128],
    }[level];
    match parsed.audio_kbps {
        // libvorbis refuses a bitrate that is too high for the sample rate, so without a
        // typed one it is asked for a quality level instead.
        None if codec == AudioCodec::Vorbis => push("-q:a", ["6", "5", "4"][level]),
        kbps => push("-b:a", &format!("{}k", kbps.unwrap_or(default))),
    }
    if let Some(channels) = channels {
        push("-ac", &channels.to_string());
    } else if codec == AudioCodec::Mp3 {
        // MP3 holds at most two channels.
        encode.audio_filter = Some("aformat=channel_layouts=stereo|mono");
    }
    if let Some(rate) = rate {
        push("-ar", &rate.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(encoders: &[&str]) -> Capabilities {
        Capabilities {
            encoders: encoders.iter().map(|s| s.to_string()).collect(),
            muxers: OutputFormat::ALL
                .iter()
                .map(|f| f.muxer().to_string())
                .collect(),
        }
    }

    fn everything() -> Capabilities {
        caps(&[
            "libx264",
            "libx265",
            "libvpx-vp9",
            "libxvid",
            "mpeg4",
            "libvvenc",
            "aac",
            "libfdk_aac",
            "libopus",
            "libvorbis",
            "libmp3lame",
        ])
    }

    fn line(e: &Encode) -> String {
        e.args.join(" ")
    }

    #[test]
    fn webm_never_gets_h264_or_aac() {
        let source = SourceCodecs {
            video: Some("h264".into()),
            audio: Some("aac".into()),
        };
        for quality in Quality::ALL {
            let e = plan(
                OutputFormat::Webm,
                quality,
                None,
                false,
                Some(&source),
                &everything(),
            )
            .unwrap();
            assert!(!e.copy, "{quality:?}");
            assert!(line(&e).contains("libvpx-vp9") && line(&e).contains("libopus"));
        }
    }

    #[test]
    fn copies_only_what_fits() {
        let h264 = SourceCodecs {
            video: Some("h264".into()),
            audio: Some("aac".into()),
        };
        let go = |f| {
            plan(
                f,
                Quality::FastCopy,
                None,
                false,
                Some(&h264),
                &everything(),
            )
            .unwrap()
        };
        assert!(go(OutputFormat::Mkv).copy);
        assert!(go(OutputFormat::M4a).copy);
        assert!(!go(OutputFormat::Avi).copy);
        assert!(!go(OutputFormat::Mp3).copy);
    }

    #[test]
    fn missing_parts_are_named() {
        let mut none = caps(&["libx264", "aac"]);
        let webm = plan(OutputFormat::Webm, Quality::High, None, false, None, &none);
        assert_eq!(webm, Err(ConvertError::MissingEncoder("VP9")));
        none.muxers.remove("matroska");
        let mkv = plan(OutputFormat::Mkv, Quality::High, None, false, None, &none);
        assert_eq!(mkv, Err(ConvertError::MissingMuxer("MKV")));
    }

    #[test]
    fn custom_settings_reach_ffmpeg() {
        let custom = Custom {
            video_codec: VideoCodec::H265,
            resolution: "352x288".into(),
            fps: "23.97".into(),
            aspect: "4:3".into(),
            profile: VideoProfile::High10,
            speed: SpeedPreset::Slow,
            crf: "24".into(),
            params: "bframes=8:ref=5".into(),
            channels: Channels::Mono,
            sample_rate: SampleRate::Hz44100,
            audio_kbps: "96".into(),
            ..Default::default()
        };
        let e = plan(
            OutputFormat::Mp4,
            Quality::FastCopy,
            Some(&custom),
            false,
            None,
            &everything(),
        )
        .unwrap();
        assert_eq!(e.resize.as_deref(), Some("scale=352:288"));
        assert_eq!(e.finish, ["fps=23.97", "setdar=4/3"]);
        assert_eq!(e.pix_fmt, "yuv420p10le");
        assert_eq!(
            line(&e),
            "-c:v libx265 -profile:v main10 -preset slow -crf 24 -x265-params bframes=8:ref=5 \
             -tag:v hvc1 -c:a aac -b:a 96k -ac 1 -ar 44100"
        );
    }

    #[test]
    fn rejects_bad_input() {
        let go = |custom: Custom| {
            plan(
                OutputFormat::Mp4,
                Quality::High,
                Some(&custom),
                false,
                None,
                &everything(),
            )
        };
        let invalid = |i| Err(ConvertError::Invalid(i));
        let c = |f: fn(&mut Custom)| {
            let mut c = Custom::default();
            f(&mut c);
            c
        };
        assert_eq!(
            go(c(|c| c.resolution = "353x288".into())),
            invalid(Invalid::Resolution)
        );
        assert_eq!(go(c(|c| c.fps = "0".into())), invalid(Invalid::Fps));
        assert_eq!(
            go(c(|c| c.aspect = "wide".into())),
            invalid(Invalid::Aspect)
        );
        assert_eq!(go(c(|c| c.crf = "60".into())), invalid(Invalid::Crf));
        assert_eq!(
            go(c(|c| c.params = "a=1::b".into())),
            invalid(Invalid::Params)
        );
        assert_eq!(
            go(c(|c| c.rate_mode = RateMode::Average)),
            invalid(Invalid::VideoBitrate)
        );
    }

    #[test]
    fn audio_only_needs_audio() {
        let silent = SourceCodecs {
            video: Some("h264".into()),
            audio: None,
        };
        let e = plan(
            OutputFormat::Mp3,
            Quality::High,
            None,
            false,
            Some(&silent),
            &everything(),
        );
        assert_eq!(e, Err(ConvertError::NoAudio));
    }

    #[test]
    fn parses_ffmpeg_lists() {
        let c = Capabilities::parse(
            "Encoders:\n V..... = Video\n ------\n V....D libx264   H.264\n A....D aac  AAC\n",
            "Formats:\n  E = Muxing\n ---\n  E matroska  Matroska\n  E mov,mp4  x\n",
        );
        assert!(c.encoders.contains("libx264") && c.encoders.contains("aac"));
        assert!(c.muxers.contains("matroska") && c.muxers.contains("mp4"));
    }
}
