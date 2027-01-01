//! The layered timeline: every video clip, GIF and audio track is on its own layer with its
//! own place in time. Pure logic: editing, snapping and the ffmpeg filter graph.

use std::path::{Path, PathBuf};

use crate::convert::Encode;
use crate::logic::{self, Intro, Rotation};
use crate::watermark::Overlay;

/// The shortest piece that trimming or splitting can leave, in seconds.
pub const MIN_LEN: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Gif,
    Audio,
}

/// A stretch of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub path: PathBuf,
    /// Where it starts inside the file.
    pub source_in: f64,
    pub length: f64,
    /// Length of the whole file; a GIF repeats after it.
    pub source_len: f64,
    pub has_audio: bool,
    /// Picture dimensions of the file, when it has a picture.
    pub source_size: Option<(u32, u32)>,
}

/// Dynamic effects on one layer. Neutral values leave the picture and sound untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    /// Playback speed multiplier: 0.25–4.0.
    pub speed: f64,
    /// -1.0–1.0, 0 is unchanged.
    pub brightness: f32,
    /// 0.0–2.0, 1 is unchanged.
    pub contrast: f32,
    /// 0.0–2.0, 1 is unchanged.
    pub saturation: f32,
    /// Gaussian blur radius (sigma), 0 is off.
    pub blur: f32,
    pub grayscale: bool,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    /// Seconds of animation at the start and end of the layer.
    pub fade_in: f64,
    pub fade_out: f64,
    /// Percent, 100 is opaque.
    pub opacity: u32,
}

impl Default for Effects {
    fn default() -> Self {
        Effects {
            speed: 1.0,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            blur: 0.0,
            grayscale: false,
            flip_horizontal: false,
            flip_vertical: false,
            fade_in: 0.0,
            fade_out: 0.0,
            opacity: 100,
        }
    }
}

impl Effects {
    pub fn speed(&self) -> f64 {
        self.speed.clamp(0.25, 4.0)
    }

    fn has_color_change(&self) -> bool {
        (self.brightness).abs() > 1e-4
            || (self.contrast - 1.0).abs() > 1e-4
            || (self.saturation - 1.0).abs() > 1e-4
    }
}

/// One layer. Several segments (after merging) play back to back and move together.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    /// Where it starts on the timeline.
    pub at: f64,
    pub segments: Vec<Segment>,
    pub muted: bool,
    /// Percent.
    pub volume: u32,
    /// Largest share of the picture it covers, percent.
    pub size: u32,
    /// Position inside the free space, percent: 0 is left or top, 100 right or bottom.
    pub x: u32,
    pub y: u32,
    pub effects: Effects,
}

impl Item {
    pub fn length(&self) -> f64 {
        self.segments.iter().map(|s| s.length).sum()
    }

    pub fn end(&self) -> f64 {
        self.at + self.length()
    }

    pub fn has_audio(&self) -> bool {
        self.segments.iter().any(|s| s.has_audio)
    }

    /// The piece playing at `offset` seconds from the start of the layer.
    pub fn segment_at(&self, offset: f64) -> Option<&Segment> {
        if offset < 0.0 || offset >= self.length() {
            return None;
        }
        let mut start = 0.0;
        for segment in &self.segments {
            if offset < start + segment.length {
                return Some(segment);
            }
            start += segment.length;
        }
        self.segments.last()
    }
}

/// The layers, front first: a picture higher in the list covers the ones below it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    pub items: Vec<Item>,
    last_id: u64,
}

impl Timeline {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn duration(&self) -> f64 {
        self.items.iter().map(Item::end).fold(0.0, f64::max)
    }

    /// Where the next video clip goes so that it follows the others.
    pub fn video_end(&self) -> f64 {
        self.items
            .iter()
            .filter(|i| i.kind == Kind::Video)
            .map(Item::end)
            .fold(0.0, f64::max)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// Adds a new layer: pictures go to the front, audio to the bottom.
    pub fn add(&mut self, kind: Kind, name: String, segment: Segment, at: f64) -> u64 {
        let id = self.next_id();
        let (size, place) = match kind {
            Kind::Gif => (40, 50),
            Kind::Video | Kind::Audio => (100, 50),
        };
        let item = Item {
            id,
            kind,
            name,
            at: at.max(0.0),
            segments: vec![segment],
            muted: false,
            volume: 100,
            size,
            x: place,
            y: place,
            effects: Effects::default(),
        };
        match kind {
            Kind::Audio => self.items.push(item),
            Kind::Video | Kind::Gif => self.items.insert(0, item),
        }
        id
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
    }

    /// A copy right after the original, on its own layer.
    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let index = self.index_of(id)?;
        let new = self.next_id();
        let mut copy = self.items[index].clone();
        copy.id = new;
        copy.at = copy.end();
        self.items.insert(index, copy);
        Some(new)
    }

    pub fn move_to(&mut self, id: u64, at: f64) {
        if let Some(item) = self.get_mut(id) {
            item.at = at.max(0.0);
        }
    }

    pub fn set_layer(&mut self, id: u64, index: usize) {
        if let Some(from) = self.index_of(id) {
            let item = self.items.remove(from);
            self.items.insert(index.min(self.items.len()), item);
        }
    }

    /// Moves the left edge by `delta` seconds; the right edge stays.
    pub fn trim_start(&mut self, id: u64, delta: f64) {
        let Some(item) = self.get_mut(id) else {
            return;
        };
        let (kind, at, speed) = (item.kind, item.at, item.effects.speed());
        let Some(first) = item.segments.first_mut() else {
            return;
        };
        let lowest = match kind {
            Kind::Gif => -at,
            Kind::Video | Kind::Audio => -(first.source_in / speed).min(at),
        };
        let delta = delta.clamp(lowest.min(0.0), (first.length - MIN_LEN).max(0.0));
        first.source_in += delta * speed;
        if kind == Kind::Gif && first.source_len > 0.0 {
            first.source_in = first.source_in.rem_euclid(first.source_len);
        }
        first.length -= delta;
        item.at += delta;
    }

    /// Moves the right edge by `delta` seconds.
    pub fn trim_end(&mut self, id: u64, delta: f64) {
        let Some(item) = self.get_mut(id) else {
            return;
        };
        let kind = item.kind;
        let speed = item.effects.speed();
        let Some(last) = item.segments.last_mut() else {
            return;
        };
        let most = match kind {
            Kind::Gif => f64::MAX,
            Kind::Video | Kind::Audio => {
                ((last.source_len - last.source_in) / speed - last.length).max(0.0)
            }
        };
        last.length += delta.clamp((MIN_LEN - last.length).min(0.0), most);
    }

    /// Cuts a layer in two at a timeline time. The second half gets its own layer below.
    pub fn split(&mut self, id: u64, time: f64) -> Option<u64> {
        let index = self.index_of(id)?;
        let item = &self.items[index];
        if time < item.at + MIN_LEN || time > item.end() - MIN_LEN {
            return None;
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut start = item.at;
        for segment in &item.segments {
            let cut = time - start;
            start += segment.length;
            if cut >= segment.length - 1e-6 {
                left.push(segment.clone());
            } else if cut <= 1e-6 {
                right.push(segment.clone());
            } else {
                left.push(Segment {
                    length: cut,
                    ..segment.clone()
                });
                let mut source_in = segment.source_in + cut * item.effects.speed();
                if item.kind == Kind::Gif && segment.source_len > 0.0 {
                    source_in = source_in.rem_euclid(segment.source_len);
                }
                right.push(Segment {
                    source_in,
                    length: segment.length - cut,
                    ..segment.clone()
                });
            }
        }
        let new = self.next_id();
        let mut second = self.items[index].clone();
        second.id = new;
        second.at = time;
        second.segments = right;
        self.items[index].segments = left;
        self.items.insert(index + 1, second);
        Some(new)
    }

    /// The layer of the same kind that comes next in time.
    pub fn merge_partner(&self, id: u64) -> Option<u64> {
        let item = self.get(id)?;
        self.items
            .iter()
            .filter(|i| i.id != id && i.kind == item.kind && i.at >= item.at)
            .min_by(|a, b| a.at.total_cmp(&b.at))
            .map(|i| i.id)
    }

    /// Joins the next layer of the same kind onto the end of this one.
    pub fn merge_next(&mut self, id: u64) -> bool {
        let Some(partner) = self.merge_partner(id).and_then(|p| self.index_of(p)) else {
            return false;
        };
        let other = self.items.remove(partner);
        let Some(item) = self.get_mut(id) else {
            return false;
        };
        let speed = item.effects.speed();
        for segment in other.segments {
            match item.segments.last_mut() {
                // Two halves of a split become one stretch again.
                Some(last)
                    if item.kind != Kind::Gif
                        && last.path == segment.path
                        && (last.source_in + last.length * speed - segment.source_in).abs() < 1e-3 =>
                {
                    last.length += segment.length;
                }
                _ => item.segments.push(segment),
            }
        }
        true
    }

    /// Times that edges snap to: zero, the playhead and the edges of the other layers.
    pub fn snap_points(&self, except: u64, playhead: f64) -> Vec<f64> {
        let mut points = vec![0.0, playhead];
        for item in self.items.iter().filter(|i| i.id != except) {
            points.extend([item.at, item.end()]);
        }
        points
    }

    /// The layers' stretches that fall inside a window of time, back layer first.
    fn portions(&self, from: f64, length: f64) -> Vec<Portion<'_>> {
        let mut portions = Vec::new();
        for item in self.items.iter().rev() {
            let mut start = item.at;
            let speed = item.effects.speed();
            for segment in &item.segments {
                let begin = start.max(from);
                let end = (start + segment.length).min(from + length);
                let skipped = begin - start;
                start += segment.length;
                if end - begin < 1e-3 {
                    continue;
                }
                let mut source_at = segment.source_in + skipped * speed;
                if item.kind == Kind::Gif && segment.source_len > 0.0 {
                    source_at = source_at.rem_euclid(segment.source_len);
                }
                portions.push(Portion {
                    item,
                    segment,
                    source_at,
                    offset: begin - from,
                    length: end - begin,
                });
            }
        }
        portions
    }
}

struct Portion<'a> {
    item: &'a Item,
    segment: &'a Segment,
    source_at: f64,
    /// Where it starts inside the window.
    offset: f64,
    length: f64,
}

/// The nearest snap point within `threshold` of any of the edges, as the correction to apply.
pub fn snap(edges: &[f64], points: &[f64], threshold: f64) -> f64 {
    edges
        .iter()
        .flat_map(|edge| points.iter().map(move |point| point - edge))
        .filter(|d| d.abs() <= threshold)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(0.0)
}

/// How to draw the layers.
pub struct Render<'a> {
    pub timeline: &'a Timeline,
    /// Size of the picture.
    pub canvas: (u32, u32),
    pub fps: f64,
    pub rotation: Rotation,
    /// The open video; the chosen rotation applies to pieces cut from it.
    pub source: Option<&'a Path>,
}

/// ffmpeg inputs and filter steps. The picture ends in `[vc]`, the sound in `[ac]`.
pub struct Graph {
    pub inputs: Vec<String>,
    pub steps: Vec<String>,
    pub count: usize,
}

impl Render<'_> {
    pub fn graph(&self, from: f64, length: f64, picture: bool, sound: bool) -> Graph {
        const SOUND: &str = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";
        let (width, height) = (even(self.canvas.0), even(self.canvas.1));
        let fps = self.fps;
        let mut inputs = Vec::new();
        let mut steps = Vec::new();
        let mut count = 0;
        let mut layer = "base".to_owned();
        if picture {
            steps.push(format!(
                "color=c=black:s={width}x{height}:r={fps}:d={length:.3}[base]"
            ));
        }
        let mut sounds = String::new();
        let mut sound_count = 0;
        for p in self.timeline.portions(from, length) {
            let shows = picture && p.item.kind != Kind::Audio;
            let plays = sound && p.segment.has_audio && !p.item.muted && p.item.volume > 0;
            if !shows && !plays {
                continue;
            }
            let i = count;
            count += 1;
            if p.item.kind == Kind::Gif {
                inputs.extend(["-stream_loop".into(), "-1".into()]);
            }
            let effects = &p.item.effects;
            let speed = effects.speed();
            let input_len = p.length * speed;
            inputs.extend([
                "-ss".into(),
                format!("{:.3}", p.source_at),
                "-t".into(),
                format!("{:.3}", input_len),
                "-i".into(),
                p.segment.path.to_string_lossy().into_owned(),
            ]);
            let (offset, len) = (p.offset, p.length);
            // Time inside the layer, so time-based effects are right in exported frames and in
            // the preview and playback windows, which start partway through the timeline.
            let base = (from + offset - p.item.at).max(0.0);
            let layer_len = p.item.length();
            if shows {
                let rotate = (self.source == Some(p.segment.path.as_path()))
                    .then(|| self.rotation.filter())
                    .flatten()
                    .map(|f| format!("{f},"))
                    .unwrap_or_default();
                let w = even(width * p.item.size / 100);
                let h = even(height * p.item.size / 100);
                let mut chain = format!(
                    "[{i}:v:0]{rotate}scale={w}:{h}:force_original_aspect_ratio=decrease,\
                     setsar=1,fps={fps},format=yuva420p,trim=duration={input_len:.3},\
                     setpts=(PTS-STARTPTS)/{speed:.4}+{base:.3}/TB"
                );
                if effects.has_color_change() {
                    chain.push_str(&format!(
                        ",eq=brightness={:.3}:contrast={:.3}:saturation={:.3}",
                        effects.brightness, effects.contrast, effects.saturation
                    ));
                }
                if effects.grayscale {
                    chain.push_str(",hue=s=0");
                }
                if effects.blur > 0.01 {
                    chain.push_str(&format!(",gblur=sigma={:.2}", effects.blur));
                }
                if effects.flip_horizontal {
                    chain.push_str(",hflip");
                }
                if effects.flip_vertical {
                    chain.push_str(",vflip");
                }
                if effects.opacity < 100 {
                    let alpha = effects.opacity.min(100) as f32 / 100.0;
                    chain.push_str(&format!(",colorchannelmixer=aa={alpha:.3}"));
                }
                if effects.fade_in > 0.0 && base < effects.fade_in {
                    let d = effects.fade_in.min(layer_len);
                    chain.push_str(&format!(",fade=t=in:st=0:d={d:.3}:alpha=1"));
                }
                if effects.fade_out > 0.0 && base + len > layer_len - effects.fade_out {
                    let d = effects.fade_out.min(layer_len);
                    let at = (layer_len - d).max(0.0);
                    chain.push_str(&format!(",fade=t=out:st={at:.3}:d={d:.3}:alpha=1"));
                }
                chain.push_str(&format!(",setpts=PTS-STARTPTS+{offset:.3}/TB[p{i}]"));
                steps.push(chain);
                let (x, y) = (p.item.x.min(100), p.item.y.min(100));
                steps.push(format!(
                    "[{layer}][p{i}]overlay=x='(W-w)*{x}/100':y='(H-h)*{y}/100':eof_action=pass:\
                     enable='gte(t,{offset:.3})*lt(t,{:.3})'[o{i}]",
                    offset + len
                ));
                layer = format!("o{i}");
            }
            if plays {
                let volume = f64::from(p.item.volume) / 100.0;
                let delay = (offset * 1000.0).round();
                let mut sound_chain = format!(
                    "[{i}:a:0]{SOUND}{},volume={volume:.2},apad,atrim=duration={len:.3},\
                     asetpts=PTS-STARTPTS+{base:.3}/TB",
                    atempo(speed)
                );
                if effects.fade_in > 0.0 && base < effects.fade_in {
                    let d = effects.fade_in.min(layer_len);
                    sound_chain.push_str(&format!(",afade=t=in:st=0:d={d:.3}"));
                }
                if effects.fade_out > 0.0 && base + len > layer_len - effects.fade_out {
                    let d = effects.fade_out.min(layer_len);
                    let at = (layer_len - d).max(0.0);
                    sound_chain.push_str(&format!(",afade=t=out:st={at:.3}:d={d:.3}"));
                }
                sound_chain.push_str(&format!(
                    ",asetpts=PTS-STARTPTS,adelay={delay}:all=1[s{i}]"
                ));
                steps.push(sound_chain);
                sounds.push_str(&format!("[s{i}]"));
                sound_count += 1;
            }
        }
        if picture {
            steps.push(format!("[{layer}]format=yuv420p[vc]"));
        }
        if sound {
            // Silence underneath, so gaps stay gaps and the length is exact.
            steps.push(format!(
                "anullsrc=r=48000:cl=stereo,atrim=duration={length:.3}[quiet]"
            ));
            steps.push(if sound_count == 0 {
                "[quiet]anull[ac]".to_owned()
            } else {
                format!(
                    "[quiet]{sounds}amix=inputs={}:duration=first:normalize=0[ac]",
                    sound_count + 1
                )
            });
        }
        Graph {
            inputs,
            steps,
            count,
        }
    }

    /// The complete ffmpeg command line for the finished video.
    pub fn export_args(
        &self,
        encode: &Encode,
        watermark: Option<&Overlay>,
        intro: Option<&Intro>,
        muxer: &str,
        out: &Path,
    ) -> Vec<String> {
        let duration = self.timeline.duration();
        let mut graph = self.graph(0.0, duration, true, true);
        let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
            .map(String::from)
            .to_vec();
        args.append(&mut graph.inputs);
        let mut next = graph.count;
        let watermark = watermark.map(|overlay| {
            args.extend(logic::overlay_input_args(overlay.size()));
            args.extend(["-i".into(), overlay.file().to_string_lossy().into_owned()]);
            next += 1;
            (overlay, next - 1)
        });
        let intro = intro.map(|intro| {
            args.extend(["-i".into(), intro.image.to_string_lossy().into_owned()]);
            (intro, next)
        });
        graph.steps.push(logic::picture_chain(
            "vc",
            None,
            encode.resize.as_deref(),
            watermark,
            intro,
            &encode.finish,
            encode.pix_fmt,
        ));
        let mut sound = "ac";
        if let Some(filter) = encode.audio_filter {
            graph.steps.push(format!("[ac]{filter}[aout]"));
            sound = "aout";
        }
        args.extend(["-filter_complex".into(), graph.steps.join(";")]);
        args.extend(["-map".into(), "[v]".into()]);
        args.extend(["-map".into(), format!("[{sound}]")]);
        args.extend(["-t".into(), format!("{duration:.3}")]);
        args.extend(encode.args.iter().cloned());
        args.extend(logic::output_args(muxer, out));
        args
    }
}

fn even(value: u32) -> u32 {
    (value - value % 2).max(2)
}

/// ffmpeg `atempo` filters that change the tempo by `speed`, chained for 0.25–4×.
fn atempo(speed: f64) -> String {
    let mut speed = speed.clamp(0.25, 4.0);
    let mut chain = String::new();
    while speed > 2.0 {
        chain.push_str(",atempo=2.0");
        speed /= 2.0;
    }
    while speed < 0.5 {
        chain.push_str(",atempo=0.5");
        speed /= 0.5;
    }
    if (speed - 1.0).abs() > 1e-4 {
        chain.push_str(&format!(",atempo={speed:.4}"));
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(path: &str, source_in: f64, length: f64) -> Segment {
        Segment {
            path: path.into(),
            source_in,
            length,
            source_len: 10.0,
            has_audio: true,
            source_size: None,
        }
    }

    fn one(kind: Kind) -> (Timeline, u64) {
        let mut t = Timeline::default();
        let id = t.add(kind, "a".into(), segment("a", 2.0, 4.0), 3.0);
        (t, id)
    }

    #[test]
    fn pictures_go_in_front_and_audio_below() {
        let (mut t, video) = one(Kind::Video);
        let music = t.add(Kind::Audio, "m".into(), segment("m", 0.0, 1.0), 0.0);
        let gif = t.add(Kind::Gif, "g".into(), segment("g", 0.0, 1.0), 0.0);
        let order: Vec<u64> = t.items.iter().map(|i| i.id).collect();
        assert_eq!(order, [gif, video, music]);
        t.set_layer(music, 0);
        assert_eq!(t.index_of(music), Some(0));
        t.set_layer(music, 99);
        assert_eq!(t.index_of(music), Some(2));
    }

    #[test]
    fn trimming_stays_inside_the_file() {
        let (mut t, id) = one(Kind::Video);
        t.trim_start(id, -50.0);
        let item = t.get(id).unwrap();
        assert_eq!(
            (item.at, item.segments[0].source_in, item.length()),
            (1.0, 0.0, 6.0)
        );
        t.trim_end(id, 50.0);
        assert_eq!(t.get(id).unwrap().length(), 10.0);
        t.trim_end(id, -50.0);
        assert!((t.get(id).unwrap().length() - MIN_LEN).abs() < 1e-9);
    }

    #[test]
    fn gifs_can_be_longer_than_their_file() {
        let (mut t, id) = one(Kind::Gif);
        t.trim_end(id, 100.0);
        assert_eq!(t.get(id).unwrap().length(), 104.0);
    }

    #[test]
    fn split_and_merge_are_opposites() {
        let (mut t, id) = one(Kind::Video);
        let before = t.get(id).unwrap().clone();
        assert_eq!(t.split(id, 3.0), None);
        let second = t.split(id, 4.5).unwrap();
        assert_eq!(t.get(id).unwrap().length(), 1.5);
        let right = t.get(second).unwrap();
        assert_eq!(
            (right.at, right.segments[0].source_in, right.length()),
            (4.5, 3.5, 2.5)
        );
        assert!(t.merge_next(id));
        assert_eq!(t.get(id).unwrap(), &before);
        assert_eq!(t.items.len(), 1);
        assert!(!t.merge_next(id));
    }

    #[test]
    fn merging_different_files_keeps_both_pieces() {
        let (mut t, id) = one(Kind::Video);
        t.add(Kind::Video, "b".into(), segment("b", 0.0, 2.0), 20.0);
        assert!(t.merge_next(id));
        let item = t.get(id).unwrap();
        assert_eq!((item.segments.len(), item.end()), (2, 9.0));
    }

    #[test]
    fn edges_snap_only_when_close() {
        let (t, _) = one(Kind::Video);
        let points = t.snap_points(0, 12.0);
        assert!((snap(&[6.9, 9.0], &points, 0.2) - 0.1).abs() < 1e-9);
        assert_eq!(snap(&[5.0], &points, 0.2), 0.0);
    }

    #[test]
    fn a_window_takes_only_what_it_covers() {
        let (t, _) = one(Kind::Video);
        let portions = t.portions(5.0, 10.0);
        assert_eq!(portions.len(), 1);
        let p = &portions[0];
        assert_eq!((p.source_at, p.offset, p.length), (4.0, 0.0, 2.0));
        assert!(t.portions(0.0, 2.0).is_empty());
    }

    #[test]
    fn effects_are_written_into_the_graph() {
        let (mut t, id) = one(Kind::Video);
        let fx = &mut t.get_mut(id).unwrap().effects;
        fx.speed = 2.0;
        fx.brightness = 0.2;
        fx.contrast = 1.5;
        fx.saturation = 0.5;
        fx.blur = 3.0;
        fx.grayscale = true;
        fx.flip_horizontal = true;
        fx.flip_vertical = true;
        fx.opacity = 50;
        fx.fade_in = 0.4;
        fx.fade_out = 0.5;
        let graph = Render {
            timeline: &t,
            canvas: (640, 360),
            fps: 30.0,
            rotation: Rotation::None,
            source: None,
        }
        .graph(0.0, 4.0, true, true);
        let steps = graph.steps.join(";");
        assert!(steps.contains("eq=brightness=0.200:contrast=1.500:saturation=0.500"));
        assert!(steps.contains("hue=s=0") && steps.contains("gblur=sigma=3.00"));
        assert!(steps.contains("hflip") && steps.contains("vflip"));
        assert!(steps.contains("colorchannelmixer=aa=0.500"));
        assert!(steps.contains("fade=t=in:st=0:d=0.400:alpha=1"));
        assert!(steps.contains("fade=t=out:st=3.500:d=0.500:alpha=1"));
        assert!(steps.contains("atempo=2.0"));
        assert!(graph.inputs.iter().any(|v| v == "2.000"));
    }

    #[test]
    fn speed_keeps_the_source_stretch() {
        let (mut t, id) = one(Kind::Video);
        t.get_mut(id).unwrap().effects.speed = 2.0;
        // At 2x, 4 seconds of timeline use 8 seconds of the 8 seconds left in the file.
        t.trim_end(id, 5.0);
        assert_eq!(t.get(id).unwrap().length(), 4.0);
        t.trim_end(id, -1.0);
        assert_eq!(t.get(id).unwrap().length(), 3.0);
        t.trim_start(id, -1.0);
        let item = t.get(id).unwrap();
        assert_eq!((item.at, item.segments[0].source_in), (2.0, 0.0));
    }

    #[test]
    fn muted_layers_and_audio_layers_are_handled() {
        let (mut t, id) = one(Kind::Audio);
        let render = |t: &Timeline| {
            Render {
                timeline: t,
                canvas: (641, 360),
                fps: 30.0,
                rotation: Rotation::None,
                source: None,
            }
            .graph(0.0, 7.0, true, true)
        };
        let graph = render(&t);
        let steps = graph.steps.join(";");
        assert!(steps.contains("adelay=3000:all=1") && !steps.contains("overlay"));
        assert!(steps.contains("s=640x360"));
        t.get_mut(id).unwrap().muted = true;
        assert_eq!(render(&t).count, 0);
    }
}
