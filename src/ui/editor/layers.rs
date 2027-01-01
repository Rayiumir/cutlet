//! The layered timeline: lanes with drag and drop, the toolbar and the selected layer's fields.

use super::*;
use crate::timeline::{self, Item, Kind as LayerKind, Segment};

const ROW_H: f32 = 30.0;
const NAMES_W: f32 = 120.0;
const RULER_H: f32 = 18.0;
const HANDLE_W: f32 = 8.0;
/// Size of a resize corner on the player, in points.
const CORNER_PT: f32 = 12.0;
/// How close an edge has to be to snap, in points.
const SNAP_PT: f32 = 8.0;
const UNDO_LIMIT: usize = 100;
const MAX_ZOOM: u32 = 64;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hold {
    Move,
    Left,
    Right,
}

/// A corner of a picture layer on the player that scales it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// Horizontal and vertical direction from the center: -1 is top or left, 1 bottom or right.
    fn signs(self) -> (i8, i8) {
        match self {
            Corner::TopLeft => (-1, -1),
            Corner::TopRight => (1, -1),
            Corner::BottomLeft => (-1, 1),
            Corner::BottomRight => (1, 1),
        }
    }
}

/// Moving or scaling a picture layer directly on the player.
pub(super) struct PlayerGrab {
    id: u64,
    /// `None` moves the layer; a corner scales it.
    corner: Option<Corner>,
    before: Timeline,
    /// The layer's picture on the output picture when the drag began, in output pixels.
    at: (f32, f32),
    size: (f32, f32),
    /// Output picture size, in output pixels.
    canvas: (f32, f32),
    /// Output pixels per screen point.
    scale: f32,
}

/// A drag in progress, measured against the timeline as it was when it began.
pub(super) struct Grab {
    id: u64,
    hold: Hold,
    before: Timeline,
    /// Fixed for the whole drag, so the lanes don't rescale under the pointer.
    points_per_second: f64,
}

/// The selected layer's fields.
#[derive(Default)]
pub(super) struct Fields {
    at: TextEdit,
    source_in: TextEdit,
    length: TextEdit,
    size: TextEdit,
    x: TextEdit,
    y: TextEdit,
    volume: TextEdit,
}

/// The one-click effect chips offered in the inspector.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Preset {
    Grayscale,
    Mirror,
    FlipVertical,
    Blur,
    Brighten,
    Darken,
    Vivid,
    FadeIn,
    FadeOut,
    Fast,
    Slow,
}

type NewLayer = (LayerKind, String, Segment);

/// A range of the open video that is about to become a layer.
struct Selection {
    name: String,
    path: PathBuf,
    start: f64,
    end: f64,
    source_len: f64,
    size: Option<(u32, u32)>,
}

impl Selection {
    fn probe(self) -> Result<NewLayer, String> {
        let (codecs, _) = jobs::streams(&self.path.to_string_lossy())?;
        let segment = Segment {
            source_in: self.start,
            length: (self.end - self.start)
                .min(self.source_len - self.start)
                .max(timeline::MIN_LEN),
            source_len: self.source_len,
            has_audio: codecs.audio.is_some(),
            source_size: self.size,
            path: self.path,
        };
        Ok((LayerKind::Video, self.name, segment))
    }
}

/// `00:01:02.250`
fn precise(secs: f64) -> String {
    let millis = (secs.max(0.0) * 1000.0).round() as u64;
    format!("{}.{:03}", fmt_time((millis / 1000) as f64), millis % 1000)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The aspect ratio of the piece of `item` playing at `playhead`.
fn layer_aspect(item: &Item, playhead: f64) -> f32 {
    item.segment_at(playhead - item.at)
        .and_then(|s| s.source_size)
        .filter(|(w, h)| *w > 0 && *h > 0)
        .map_or(16.0 / 9.0, |(w, h)| w as f32 / h as f32)
}

/// Where a picture layer lands on a `canvas`-sized output picture: `(x, y, width, height)` in
/// output pixels, the same way the ffmpeg graph scales and places it.
fn layer_rect(item: &Item, aspect: f32, canvas: (f32, f32)) -> (f32, f32, f32, f32) {
    let (canvas_w, canvas_h) = canvas;
    let share = item.size.min(100) as f32 / 100.0;
    let box_w = canvas_w * share;
    let box_h = canvas_h * share;
    let (width, height) = if box_w / box_h.max(1.0) > aspect {
        (box_h * aspect, box_h)
    } else {
        (box_w, box_w / aspect.max(1e-3))
    };
    let x = (canvas_w - width) * item.x.min(100) as f32 / 100.0;
    let y = (canvas_h - height) * item.y.min(100) as f32 / 100.0;
    (x, y, width, height)
}

/// 0–100 from a position inside the free space of the canvas.
fn share(position: f32, canvas: f32, size: f32) -> u32 {
    if canvas <= size + 1e-3 {
        return 0;
    }
    ((position.clamp(0.0, canvas - size) / (canvas - size)) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u32
}

impl Editor {
    /// Whether the player shows the composed layers instead of the source video.
    pub fn shows_timeline(&self) -> bool {
        self.on_timeline && !self.timeline.is_empty()
    }

    /// The playhead of whatever the player shows.
    pub(super) fn now(&self) -> f64 {
        if self.shows_timeline() {
            self.playhead
        } else {
            self.position
        }
    }

    pub(super) fn set_now(&mut self, at: f64) {
        if self.shows_timeline() {
            self.playhead = at;
        } else {
            self.position = at;
        }
    }

    pub(super) fn total(&self) -> f64 {
        if self.shows_timeline() {
            self.timeline.duration()
        } else {
            self.video.as_ref().map_or(0.0, |v| v.duration)
        }
    }

    /// The seconds the lanes span: the layers and some room after them.
    fn span(&self) -> f64 {
        let timeline = self.grab.as_ref().map_or(&self.timeline, |g| &g.before);
        (timeline.duration() * 1.2).max(10.0)
    }

    /// The first second shown and how many seconds are visible.
    fn window(&self) -> (f64, f64) {
        let span = self.span();
        let visible = span / f64::from(self.zoom.max(1));
        let mut start = self.view_start;
        // Playback turns the page when the playhead leaves it.
        if self.playing.is_some() && !(start..start + visible).contains(&self.playhead) {
            start = self.playhead;
        }
        (start.clamp(0.0, (span - visible).max(0.0)), visible)
    }

    fn remember(&mut self, before: Timeline) {
        if self.undo.len() >= UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(before);
    }

    pub(super) fn load_fields(&mut self) {
        let Some(item) = self.selected.and_then(|id| self.timeline.get(id)) else {
            self.selected = None;
            return;
        };
        self.fields = Fields {
            at: TextEdit::new(precise(item.at)),
            source_in: TextEdit::new(precise(item.segments.first().map_or(0.0, |s| s.source_in))),
            length: TextEdit::new(precise(item.length())),
            size: TextEdit::new(item.size.to_string()),
            x: TextEdit::new(item.x.to_string()),
            y: TextEdit::new(item.y.to_string()),
            volume: TextEdit::new(item.volume.to_string()),
        };
    }
}

impl State {
    /// The layers changed: keep the playhead inside them and redraw.
    fn layers_changed(&mut self) {
        let e = &mut self.editor;
        if e.timeline.is_empty() {
            e.on_timeline = false;
        }
        e.playhead = e.playhead.min((e.timeline.duration() - 0.1).max(0.0));
        e.load_fields();
        self.refresh_frame();
    }

    /// One undoable change to the layers.
    fn edit_layers(&mut self, change: impl FnOnce(&mut Editor)) {
        if self.editor.grab.is_some() {
            return;
        }
        self.pause();
        let before = self.editor.timeline.clone();
        change(&mut self.editor);
        if self.editor.timeline != before {
            self.editor.remember(before);
        }
        self.layers_changed();
    }

    fn edit_selected(&mut self, change: impl FnOnce(&mut Editor, u64)) {
        if let Some(id) = self.editor.selected {
            self.edit_layers(|e| change(e, id));
        }
    }

    pub fn show_timeline(&mut self, on: bool) {
        self.pause();
        self.editor.on_timeline = on;
        self.refresh_frame();
    }

    /// Adds layers as one undoable step, in order.
    fn add_layers(&mut self, layers: Vec<NewLayer>) {
        self.edit_layers(|e| {
            for (kind, name, segment) in layers {
                let at = match kind {
                    LayerKind::Video => e.timeline.video_end(),
                    LayerKind::Gif | LayerKind::Audio if e.on_timeline => e.playhead,
                    LayerKind::Gif | LayerKind::Audio => 0.0,
                };
                e.selected = Some(e.timeline.add(kind, name, segment, at));
            }
            e.on_timeline = true;
        });
    }

    /// The selected range of the open video, or all of it.
    fn selection(&self) -> Result<Selection, String> {
        let video = self
            .editor
            .video
            .as_ref()
            .ok_or(tr!("jobs.file_not_found"))?;
        let whole =
            self.editor.start.text.trim().is_empty() && self.editor.end.text.trim().is_empty();
        let (start, end) = if whole {
            (0.0, video.duration)
        } else {
            self.range()?
        };
        Ok(Selection {
            name: format!("{} {}–{}", video.title, fmt_time(start), fmt_time(end)),
            path: PathBuf::from(&video.best.url),
            start,
            end,
            source_len: video.duration,
            size: self.editor.output_size(),
        })
    }

    /// Adds the selection as a video layer.
    pub(super) fn add_selection(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let selection = match self.selection() {
            Ok(selection) => selection,
            Err(e) => return self.fail(e),
        };
        std::thread::spawn(move || {
            let result = selection.probe();
            handle.update(move |s, _| match result {
                Ok(layer) => s.add_layers(vec![layer]),
                Err(e) => s.fail(e),
            });
        });
    }

    /// Reads a new layer in the background. A GIF or audio layer needs a picture under it,
    /// so on an empty timeline the selection goes in first.
    fn add_with_base(
        &mut self,
        needs_base: bool,
        read: impl FnOnce() -> Result<NewLayer, String> + Send + 'static,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let base = match (needs_base && self.editor.timeline.is_empty()).then(|| self.selection()) {
            Some(Ok(selection)) => Some(selection),
            Some(Err(e)) => return self.fail(e),
            None => None,
        };
        std::thread::spawn(move || {
            let result = read().and_then(|layer| {
                let mut layers = Vec::new();
                if let Some(base) = base {
                    layers.push(base.probe()?);
                }
                layers.push(layer);
                Ok(layers)
            });
            handle.update(move |s, _| match result {
                Ok(layers) => s.add_layers(layers),
                Err(e) => s.fail(e),
            });
        });
    }

    fn browse_clip(&mut self, tx: &mut Tx) {
        let mut extensions = VIDEO_EXTENSIONS.to_vec();
        extensions.push("gif");
        let options = FileDialogOptions {
            title: tr!("timeline.add_file").into(),
            ..Default::default()
        }
        .filter("Video / GIF", &extensions);
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.add_clip_file(path),
            Ok(None) => {}
            Err(e) => s.fail(trf!("editor.could_not_open_the_file", e = e)),
        });
    }

    fn browse_audio(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: tr!("timeline.add_audio").into(),
            ..Default::default()
        }
        .filter("Audio", AUDIO_EXTENSIONS);
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.add_audio_file(path),
            Ok(None) => {}
            Err(e) => s.fail(trf!("editor.could_not_open_the_file", e = e)),
        });
    }

    fn add_clip_file(&mut self, path: PathBuf) {
        let gif = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        let typed = self.editor.gif_seconds.text.trim();
        let repeat = match (gif, typed) {
            (false, _) | (true, "") => None,
            (true, text) => match parse_time(text).filter(|v| *v > 0.0) {
                Some(seconds) => Some(seconds),
                None => return self.fail(tr!("timeline.bad_gif_seconds")),
            },
        };
        self.add_with_base(gif, move || {
            let video = jobs::open_local(&path)?;
            let (codecs, _) = jobs::streams(&path.to_string_lossy())?;
            let source_len = video.duration.max(timeline::MIN_LEN);
            let kind = if gif {
                LayerKind::Gif
            } else {
                LayerKind::Video
            };
            let segment = Segment {
                source_in: 0.0,
                length: repeat.unwrap_or(source_len),
                source_len,
                has_audio: codecs.audio.is_some(),
                source_size: video.size,
                path,
            };
            Ok((kind, file_name(&segment.path), segment))
        });
    }

    fn add_audio_file(&mut self, path: PathBuf) {
        self.add_with_base(true, move || {
            let source_len = jobs::probe_file(&path)?
                .video
                .duration
                .max(timeline::MIN_LEN);
            let segment = Segment {
                source_in: 0.0,
                length: source_len,
                source_len,
                has_audio: true,
                source_size: None,
                path,
            };
            Ok((LayerKind::Audio, file_name(&segment.path), segment))
        });
    }

    fn select_layer(&mut self, id: u64) {
        self.editor.selected = Some(id);
        self.editor.section = Section::Timeline;
        self.editor.load_fields();
    }

    /// Moving or trimming a layer with the mouse.
    fn drag_layer(&mut self, d: &Drag, id: u64, hold: Hold, points_per_second: f64) {
        if d.phase == Phase::Down {
            self.pause();
            self.select_layer(id);
            self.editor.grab = Some(Grab {
                id,
                hold,
                before: self.editor.timeline.clone(),
                points_per_second,
            });
            return;
        }
        let e = &mut self.editor;
        let Some(grab) = e.grab.as_ref().filter(|g| g.id == id && g.hold == hold) else {
            return;
        };
        let mut layers = grab.before.clone();
        let pps = grab.points_per_second.max(0.001);
        let (Some(item), Some(row)) = (layers.get(id).cloned(), layers.index_of(id)) else {
            e.grab = None;
            return;
        };
        // A click that shakes a little is not a drag.
        let moved = d.dx.abs() >= 3.0;
        let dt = if moved { f64::from(d.dx) / pps } else { 0.0 };
        let points = layers.snap_points(id, e.playhead);
        let reach = if e.snap_off || !moved {
            -1.0
        } else {
            f64::from(SNAP_PT) / pps
        };
        match hold {
            Hold::Move => {
                let at = item.at + dt;
                let at = at + timeline::snap(&[at, at + item.length()], &points, reach);
                layers.move_to(id, at);
                let rows = (d.dy / ROW_H).round() as i64;
                layers.set_layer(id, (row as i64 + rows).max(0) as usize);
            }
            Hold::Left => {
                let edge = item.at + dt;
                let edge = edge + timeline::snap(&[edge], &points, reach);
                layers.trim_start(id, edge - item.at);
            }
            Hold::Right => {
                let edge = item.end() + dt;
                let edge = edge + timeline::snap(&[edge], &points, reach);
                layers.trim_end(id, edge - item.end());
            }
        }
        e.timeline = layers;
        if d.phase == Phase::Up {
            let Some(grab) = e.grab.take() else {
                return;
            };
            if d.cancelled() {
                e.timeline = grab.before;
            } else if e.timeline != grab.before {
                e.remember(grab.before);
            }
            return self.layers_changed();
        }
        e.load_fields();
        self.refresh_frame();
    }

    /// Moving or scaling a picture layer on the player.
    fn drag_player_layer(
        &mut self,
        d: &Drag,
        id: u64,
        corner: Option<Corner>,
        aspect: f32,
        canvas: (f32, f32),
        scale: f32,
    ) {
        if d.phase == Phase::Down {
            self.pause();
            self.select_layer(id);
            let Some(item) = self.editor.timeline.get(id) else {
                return;
            };
            let (x, y, w, h) = layer_rect(item, aspect, canvas);
            self.editor.player_grab = Some(PlayerGrab {
                id,
                corner,
                before: self.editor.timeline.clone(),
                at: (x, y),
                size: (w, h),
                canvas,
                scale: scale.max(0.0001),
            });
            return;
        }
        let Some(grab) = self
            .editor
            .player_grab
            .as_ref()
            .filter(|g| g.id == id && g.corner == corner)
        else {
            return;
        };
        let mut layers = grab.before.clone();
        let (canvas_w, canvas_h) = grab.canvas;
        let (x0, y0) = grab.at;
        let (w0, h0) = grab.size;
        let dx = d.dx / grab.scale;
        let dy = d.dy / grab.scale;
        let Some(item) = layers.get_mut(id) else {
            self.editor.player_grab = None;
            return;
        };
        match corner {
            None => {
                // The pointer grabs the layer wherever it was pressed.
                let x = (x0 + dx).clamp(0.0, (canvas_w - w0).max(0.0));
                let y = (y0 + dy).clamp(0.0, (canvas_h - h0).max(0.0));
                item.x = share(x, canvas_w, w0);
                item.y = share(y, canvas_h, h0);
            }
            Some(corner) => {
                let (sx, sy) = corner.signs();
                // Scale from the layer's own starting box, so non-16:9 sources (GIFs, vertical
                // videos) grow by the same factor as the pointer. The axis that moved more
                // decides, keeping both axes proportional.
                let current = item.size as f32;
                let from_width = current * (w0 + dx * f32::from(sx)) / w0.max(1.0);
                let from_height = current * (h0 + dy * f32::from(sy)) / h0.max(1.0);
                let target = if (from_width - current).abs() >= (from_height - current).abs() {
                    from_width
                } else {
                    from_height
                };
                let size = target.round().clamp(5.0, 100.0) as u32;
                item.size = size;
                let (_, _, w, h) = layer_rect(item, aspect, grab.canvas);
                // The opposite corner stays where it was.
                let x = if sx > 0 { x0 } else { x0 + w0 - w };
                let y = if sy > 0 { y0 } else { y0 + h0 - h };
                item.x = share(x, canvas_w, w);
                item.y = share(y, canvas_h, h);
            }
        }
        self.editor.timeline = layers;
        if d.phase == Phase::Up {
            let Some(grab) = self.editor.player_grab.take() else {
                return;
            };
            if d.cancelled() {
                self.editor.timeline = grab.before;
            } else if self.editor.timeline != grab.before {
                self.editor.remember(grab.before);
            }
            return self.layers_changed();
        }
        self.editor.load_fields();
        self.refresh_frame();
    }

    fn scrub_ruler(&mut self, d: &Drag, start: f64, visible: f64) {
        if !self.editor.on_timeline {
            self.pause();
            self.editor.on_timeline = true;
        }
        let ratio = f64::from((d.x / d.w.max(1.0)).clamp(0.0, 1.0));
        self.scrub(start + ratio * visible, d.phase);
    }

    /// Scrolls the lane rows by `delta` pixels, staying inside the track.
    fn scroll_lanes(&mut self, delta: f32, view_h: f32, content_h: f32) {
        let max = (content_h - view_h).max(0.0);
        self.editor.lanes_scroll = (self.editor.lanes_scroll + delta).clamp(0.0, max);
    }

    /// Dragging the lane scrollbar thumb.
    fn drag_lanes_scrollbar(&mut self, d: &Drag, view_h: f32, content_h: f32, thumb_h: f32) {
        if d.phase == Phase::Down {
            self.editor.lanes_drag = Some(self.editor.lanes_scroll);
            return;
        }
        let Some(start) = self.editor.lanes_drag else {
            return;
        };
        let max = (content_h - view_h).max(0.0);
        let travel = (view_h - thumb_h).max(1.0);
        self.editor.lanes_scroll = (start + d.dy * max / travel).clamp(0.0, max);
        if d.phase == Phase::Up {
            self.editor.lanes_drag = None;
            if d.cancelled() {
                self.editor.lanes_scroll = start;
            }
        }
    }

    pub fn split_layer(&mut self) {
        self.edit_selected(|e, id| {
            if let Some(new) = e.timeline.split(id, e.playhead) {
                e.selected = Some(new);
            }
        });
    }

    fn merge_layer(&mut self) {
        self.edit_selected(|e, id| {
            e.timeline.merge_next(id);
        });
    }

    fn duplicate_layer(&mut self) {
        self.edit_selected(|e, id| {
            if let Some(new) = e.timeline.duplicate(id) {
                e.selected = Some(new);
            }
        });
    }

    pub fn remove_layer(&mut self) {
        self.edit_selected(|e, id| e.timeline.remove(id));
    }

    fn raise_layer(&mut self, down: bool) {
        self.edit_selected(|e, id| {
            if let Some(row) = e.timeline.index_of(id) {
                let row = if down { row + 1 } else { row.saturating_sub(1) };
                e.timeline.set_layer(id, row);
            }
        });
    }

    /// Moves the selected layer by exactly `seconds`.
    pub fn nudge_layer(&mut self, seconds: f64) {
        self.edit_selected(|e, id| {
            if let Some(at) = e.timeline.get(id).map(|i| i.at) {
                e.timeline.move_to(id, at + seconds);
            }
        });
    }

    fn toggle_mute(&mut self) {
        self.edit_selected(|e, id| {
            if let Some(item) = e.timeline.get_mut(id) {
                item.muted = !item.muted;
            }
        });
    }

    pub fn undo_layers(&mut self) {
        if self.editor.grab.is_some() {
            return;
        }
        self.pause();
        if let Some(before) = self.editor.undo.pop() {
            self.editor.on_timeline |= self.editor.timeline.is_empty();
            self.editor.timeline = before;
            self.layers_changed();
        }
    }

    fn zoom_layers(&mut self, closer: bool) {
        let e = &mut self.editor;
        let zoom = e.zoom.max(1);
        e.zoom = if closer {
            (zoom * 2).min(MAX_ZOOM)
        } else {
            (zoom / 2).max(1)
        };
        // Zooming keeps the playhead in the middle.
        e.view_start = (e.playhead - e.span() / f64::from(e.zoom) / 2.0).max(0.0);
    }

    fn pan_layers(&mut self, pages: f64) {
        let (start, visible) = self.editor.window();
        self.editor.view_start =
            (start + pages * visible).clamp(0.0, (self.editor.span() - visible).max(0.0));
    }

    /// Applies the typed values to the selected layer.
    fn apply_fields(&mut self) {
        let Some(item) = self
            .editor
            .selected
            .and_then(|id| self.editor.timeline.get(id))
            .cloned()
        else {
            return;
        };
        let f = &self.editor.fields;
        let percent = |t: &TextEdit, low: u32, high: u32| {
            parse_time(&t.text)
                .filter(|v| (f64::from(low)..=f64::from(high)).contains(v))
                .map(|v| v.round() as u32)
        };
        let (Some(at), Some(source_in), Some(length), Some(size), Some(x), Some(y), Some(volume)) = (
            parse_time(&f.at.text),
            parse_time(&f.source_in.text),
            parse_time(&f.length.text).filter(|v| *v >= timeline::MIN_LEN),
            percent(&f.size, 5, 100),
            percent(&f.x, 0, 100),
            percent(&f.y, 0, 100),
            percent(&f.volume, 0, 200),
        ) else {
            return self.fail(tr!("timeline.bad_value"));
        };
        self.status = Status::Idle;
        let id = item.id;
        self.edit_layers(|e| {
            if let Some(layer) = e.timeline.get_mut(id) {
                let speed = layer.effects.speed();
                // The start inside the file moves without moving the layer.
                if let Some(first) = layer.segments.first_mut() {
                    let last_start = (first.source_len - first.length * speed).max(0.0);
                    if (first.source_in - source_in).abs() > 5e-4 {
                        first.source_in = match layer.kind {
                            LayerKind::Gif => source_in.rem_euclid(first.source_len.max(0.001)),
                            LayerKind::Video | LayerKind::Audio => source_in.min(last_start),
                        };
                    }
                }
                layer.size = size;
                layer.x = x;
                layer.y = y;
                layer.volume = volume;
            }
            // Untouched fields hold rounded values and must not move anything.
            if (at - item.at).abs() > 5e-4 {
                e.timeline.move_to(id, at);
            }
            if (length - item.length()).abs() > 5e-4 {
                e.timeline.trim_end(id, length - item.length());
            }
        });
    }

    /// Adds an effect to the selected layer, or removes it when it is already on.
    fn toggle_preset(&mut self, preset: Preset) {
        self.edit_selected(|e, id| {
            let Some(item) = e.timeline.get_mut(id) else {
                return;
            };
            let fx = &mut item.effects;
            match preset {
                Preset::Grayscale => fx.grayscale = !fx.grayscale,
                Preset::Mirror => fx.flip_horizontal = !fx.flip_horizontal,
                Preset::FlipVertical => fx.flip_vertical = !fx.flip_vertical,
                Preset::Blur => fx.blur = if fx.blur > 0.01 { 0.0 } else { 4.0 },
                Preset::Brighten => fx.brightness = if fx.brightness > 0.01 { 0.0 } else { 0.12 },
                Preset::Darken => fx.brightness = if fx.brightness < -0.01 { 0.0 } else { -0.12 },
                Preset::Vivid => {
                    if fx.saturation > 1.01 {
                        fx.saturation = 1.0;
                        fx.contrast = 1.0;
                    } else {
                        fx.saturation = 1.5;
                        fx.contrast = 1.1;
                    }
                }
                Preset::FadeIn => fx.fade_in = if fx.fade_in > 0.0 { 0.0 } else { 0.5 },
                Preset::FadeOut => fx.fade_out = if fx.fade_out > 0.0 { 0.0 } else { 0.5 },
                Preset::Fast | Preset::Slow => {
                    let target = match preset {
                        Preset::Fast => 2.0,
                        _ => 0.5,
                    };
                    let old = fx.speed();
                    let active = match preset {
                        Preset::Fast => old > 1.01,
                        _ => old < 0.99,
                    };
                    let new_speed = if active { 1.0 } else { target };
                    if (new_speed - old).abs() > 1e-4 {
                        let ratio = old / new_speed;
                        for segment in &mut item.segments {
                            segment.length = (segment.length * ratio).max(timeline::MIN_LEN);
                        }
                        item.effects.speed = new_speed;
                    }
                }
            }
        });
    }

    /// Keys for the selected layer. `false` means the key isn't one of them.
    pub(in crate::ui) fn timeline_key(&mut self, key: &str, shift: bool) -> bool {
        // Undo also brings back the last layer after it was deleted.
        if matches!(key, "z" | "Z" | "ظ") && !self.editor.undo.is_empty() {
            self.undo_layers();
            return true;
        }
        if !self.editor.shows_timeline() {
            return false;
        }
        let step = if shift { 1.0 } else { 1.0 / 30.0 };
        // The second letter of each pair is the same key on a Persian keyboard.
        match key {
            "s" | "S" | "س" => self.split_layer(),
            "x" | "X" | "ط" => self.remove_layer(),
            "," | "<" | "و" => self.nudge_layer(-step),
            "." | ">" => self.nudge_layer(step),
            _ => return false,
        }
        true
    }
}

/// "Source / Timeline" above the player, once there are layers.
pub(super) fn preview_tabs(s: &State) -> Option<El> {
    if s.editor.timeline.is_empty() {
        return None;
    }
    let dark_mode = s.settings.dark_mode;
    let on = s.editor.shows_timeline();
    let tab = |key: &str, label: &str, glyph, timeline: bool| {
        tab_button(key, label, glyph, on == timeline, dark_mode)
            .h(30.0)
            .px(10.0)
            .on_press(move |s: &mut State| s.show_timeline(timeline))
    };
    Some(
        row()
            .w_full()
            .gap(6.0)
            .justify_center()
            .child(tab(
                "preview-source",
                tr!("timeline.source"),
                &icons::FILM,
                false,
            ))
            .child(tab(
                "preview-timeline",
                tr!("timeline.result"),
                &icons::LAYERS,
                true,
            )),
    )
}

/// Drag areas and resize corners of the picture layers shown on the player.
pub(super) fn player_layers(s: &State, width: f32) -> Vec<El> {
    let e = &s.editor;
    if !e.shows_timeline() || !e.has_preview {
        return Vec::new();
    }
    let Some(video) = e.output_size() else {
        return Vec::new();
    };
    let (frame_w, frame_h) = (jobs::PREVIEW_W as f32, jobs::PREVIEW_H as f32);
    let fit = (frame_w / video.0 as f32).min(frame_h / video.1 as f32);
    let zoom = width / frame_w;
    let scale = fit * zoom;
    let left = (frame_w - video.0 as f32 * fit) / 2.0 * zoom;
    let top = (frame_h - video.1 as f32 * fit) / 2.0 * zoom;
    let canvas = (video.0 as f32, video.1 as f32);
    let accent = tok::accent(0, s.settings.dark_mode);
    let playhead = e.playhead;
    // Back layers first, so the front one takes the pointer where they overlap.
    let mut visible: Vec<&Item> = e
        .timeline
        .items
        .iter()
        .filter(|i| i.kind != LayerKind::Audio && i.at <= playhead && playhead < i.end())
        .collect();
    visible.reverse();

    let mut overlays = Vec::new();
    let mut corners = None;
    for item in visible {
        let id = item.id;
        let aspect = layer_aspect(item, playhead);
        let (x, y, w, h) = layer_rect(item, aspect, canvas);
        let (sx, sy, sw, sh) = (left + x * scale, top + y * scale, w * scale, h * scale);
        let selected = e.selected == Some(id);
        let mut block = el()
            .key(format!("player-layer-{id}"))
            .role("button")
            .label(format!(
                "{} — {}",
                item.name,
                tr!("timeline.move_on_player")
            ))
            .absolute(sx, sy)
            .size(sw, sh)
            .radius(3.0)
            .cursor(Cursor::Grab)
            .on_drag(move |s: &mut State, d: &mut Drag, _| {
                s.drag_player_layer(d, id, None, aspect, canvas, scale)
            });
        if selected {
            block = block.border(1.5, accent).fill(accent.alpha(0.08));
            corners = Some((id, aspect, sx, sy, sw, sh));
        }
        overlays.push(block);
    }
    // The selected layer can be resized from any corner.
    if let Some((id, aspect, sx, sy, sw, sh)) = corners {
        let t = tok::theme(s.settings.dark_mode);
        for corner in [
            Corner::TopLeft,
            Corner::TopRight,
            Corner::BottomLeft,
            Corner::BottomRight,
        ] {
            let (hx, hy) = corner.signs();
            let hx = if hx > 0 { sx + sw } else { sx };
            let hy = if hy > 0 { sy + sh } else { sy };
            overlays.push(
                el().key(format!("player-corner-{id}-{hx}-{hy}"))
                    .role("button")
                    .label(tr!("timeline.scale_layer"))
                    .absolute(hx - CORNER_PT / 2.0, hy - CORNER_PT / 2.0)
                    .size(CORNER_PT, CORNER_PT)
                    .radius(2.0)
                    .fill(t.text)
                    .border(1.5, accent)
                    .cursor(Cursor::Grab)
                    .on_drag(move |s: &mut State, d: &mut Drag, _| {
                        s.drag_player_layer(d, id, Some(corner), aspect, canvas, scale)
                    }),
            );
        }
    }
    overlays
}

fn toolbar(s: &State, width: f32) -> El {
    let dark_mode = s.settings.dark_mode;
    // One row on wide players, two rows when the tools would not fit side by side.
    let two_rows = width < 680.0;
    let gap = if width < 320.0 {
        2.0
    } else if width < 440.0 {
        3.0
    } else {
        4.0
    };
    let snap_w = if two_rows {
        (width * 0.34).clamp(64.0, 100.0)
    } else {
        92.0
    };
    let snap = tab_button(
        "snap",
        tr!("timeline.snap"),
        &icons::MAGNET,
        !s.editor.snap_off,
        dark_mode,
    )
    .h(34.0)
    .w(snap_w)
    .px(4.0)
    .on_press(|s: &mut State| s.editor.snap_off = !s.editor.snap_off);
    // Every group is budgeted from the actual width, so no row can run past the player.
    let (edit_w, view_w) = if two_rows {
        let edit = ((width - gap * 6.0) / 7.0).clamp(18.0, 42.0);
        let avail = (width - snap_w - gap * 4.0).max(4.0);
        (edit, (avail / 4.0).clamp(18.0, 42.0))
    } else {
        let w = ((width - snap_w - gap * 12.0) / 11.0).clamp(22.0, 42.0);
        (w, w)
    };
    let tool = |key: &str, label: &str, glyph, action: fn(&mut State), w: f32| {
        icon_button(key, label, glyph, dark_mode)
            .w(w)
            .on_press(action)
    };
    let edit = row()
        .gap(gap)
        .center_y()
        .child(tool(
            "split",
            tr!("timeline.split"),
            &icons::SCISSORS,
            State::split_layer,
            edit_w,
        ))
        .child(tool(
            "merge",
            tr!("timeline.merge"),
            &icons::MERGE,
            State::merge_layer,
            edit_w,
        ))
        .child(tool(
            "duplicate",
            tr!("timeline.duplicate"),
            &icons::COPY,
            State::duplicate_layer,
            edit_w,
        ))
        .child(tool(
            "delete",
            tr!("timeline.delete"),
            &icons::TRASH,
            State::remove_layer,
            edit_w,
        ))
        .child(tool(
            "layer-up",
            tr!("timeline.layer_up"),
            &icons::UP,
            |s| s.raise_layer(false),
            edit_w,
        ))
        .child(tool(
            "layer-down",
            tr!("timeline.layer_down"),
            &icons::CHEVRON_DOWN,
            |s| s.raise_layer(true),
            edit_w,
        ))
        .child(tool(
            "undo",
            tr!("timeline.undo"),
            &icons::UNDO,
            State::undo_layers,
            edit_w,
        ));
    let view = row()
        .gap(gap)
        .center_y()
        .child(tool(
            "pan-back",
            tr!("timeline.earlier"),
            &icons::BACK1,
            |s| s.pan_layers(-0.5),
            view_w,
        ))
        .child(tool(
            "pan-on",
            tr!("timeline.later"),
            &icons::FWD1,
            |s| s.pan_layers(0.5),
            view_w,
        ))
        .child(tool(
            "zoom-out",
            tr!("timeline.zoom_out"),
            &icons::ZOOM_OUT,
            |s| s.zoom_layers(false),
            view_w,
        ))
        .child(tool(
            "zoom-in",
            tr!("timeline.zoom_in"),
            &icons::ZOOM_IN,
            |s| s.zoom_layers(true),
            view_w,
        ));
    if two_rows {
        col()
            .w_full()
            .gap(4.0)
            .child(edit)
            .child(row().gap(gap).center_y().child(view).child(snap))
    } else {
        row()
            .w_full()
            .gap(gap)
            .center_y()
            .child(edit)
            .child(el().w(1.0).grow(1.0))
            .child(snap)
            .child(view)
    }
}

/// The distance between ruler labels: the first round number that leaves them room.
fn tick(visible: f64, width: f32) -> f64 {
    let room = visible * 80.0 / f64::from(width.max(1.0));
    [
        0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0,
    ]
    .into_iter()
    .find(|step| *step >= room)
    .unwrap_or(3600.0)
}

/// The ruler and one lane per layer. `max_h` is the tallest the rows may get before scrolling.
pub(super) fn lanes(s: &State, width: f32, max_h: f32) -> Option<El> {
    let e = &s.editor;
    if e.timeline.is_empty() && e.undo.is_empty() {
        return None;
    }
    let t = tok::theme(s.settings.dark_mode);
    let accent = tok::accent(0, s.settings.dark_mode);
    // The names column narrows with the player so the lanes keep their room.
    let names_w = (width * 0.28).clamp(72.0, NAMES_W);
    // The scrollbar's room is kept clear so the lanes never scroll sideways.
    let bar_w = 18.0;
    let track_w = (width - names_w - bar_w).max(80.0);
    let (start, visible) = e.window();
    let pps = f64::from(track_w) / visible;
    let x = |secs: f64| ((secs - start) * pps) as f32;

    let mut ruler = el()
        .key("ruler")
        .role("slider")
        .label(tr!("timeline.playhead"))
        .w(track_w)
        .h(RULER_H)
        .fill(t.control_off)
        .on_drag(move |s: &mut State, d: &mut Drag, _| s.scrub_ruler(d, start, visible));
    let step = tick(visible, track_w);
    let mut at = (start / step).ceil() * step;
    while at < start + visible {
        let label = if step < 1.0 {
            format!("{}.{}", fmt_time(at), (at * 10.0).round() as u64 % 10)
        } else {
            fmt_time(at)
        };
        ruler = ruler.child(
            text(label)
                .font(type_::LABEL.mono())
                .color(t.text_secondary)
                .absolute(x(at) + 2.0, 0.0),
        );
        at += step;
    }

    let count = e.timeline.items.len();
    let content_h = (ROW_H * count as f32).max(ROW_H);
    let view_h = content_h.min(max_h.max(ROW_H * 2.0));
    let max_scroll = (content_h - view_h).max(0.0);
    let scroll = e.lanes_scroll.clamp(0.0, max_scroll);
    let first = (scroll / ROW_H).floor() as usize;
    let last = (((scroll + view_h) / ROW_H).ceil() as usize + 1).min(count);
    let mut names = el().key("lane-names").w(names_w).h(view_h);
    let mut area = el().key("lanes").w(track_w).h(view_h);
    for (index, item) in e
        .timeline
        .items
        .iter()
        .enumerate()
        .skip(first)
        .take(last - first)
    {
        let id = item.id;
        let selected = e.selected == Some(id);
        let y = index as f32 * ROW_H - scroll;
        names = names.child(
            row()
                .key(format!("name-{id}"))
                .role("button")
                .focusable(true)
                .absolute(0.0, y)
                .w(names_w)
                .h(ROW_H)
                .gap(4.0)
                .center_y()
                .child(icon(kind_icon(item), 14.0).color(t.text_secondary))
                .child(
                    text(item.name.clone())
                        .font(type_::LABEL)
                        .color(if selected { t.text } else { t.text_secondary })
                        .shrink()
                        .truncate()
                        .dir(Direction::Auto),
                )
                .on_press(move |s: &mut State| s.select_layer(id)),
        );
        area = area.child(
            el().key(format!("lane-{id}"))
                .absolute(0.0, y + 1.0)
                .size(track_w, ROW_H - 2.0)
                .fill(t.control_off.alpha(0.35)),
        );

        let held = e.grab.as_ref().is_some_and(|g| g.id == id);
        let (mut left, mut right) = (x(item.at), x(item.end()));
        // A held layer stays on screen, or the drag would lose it.
        if !held && (right <= 0.0 || left >= track_w) {
            continue;
        }
        left = left.clamp(0.0, track_w - 2.0);
        right = right.clamp(left + 2.0, track_w);
        let strength = match (selected, item.muted) {
            (true, _) => 0.95,
            (false, false) => 0.55,
            (false, true) => 0.3,
        };
        let block_w = right - left;
        area = area.child(
            el().key(format!("layer-{id}"))
                .label(item.name.clone())
                .absolute(left, y + 2.0)
                .size(block_w, ROW_H - 4.0)
                .radius(4.0)
                .fill(accent.alpha(strength))
                .cursor(if held { Cursor::Grabbing } else { Cursor::Grab })
                .on_drag(move |s: &mut State, d: &mut Drag, _| {
                    s.drag_layer(d, id, Hold::Move, pps)
                }),
        );
        // Where merged pieces meet.
        let mut seam = item.at;
        for (n, before) in item.segments.windows(2).enumerate() {
            seam += before[0].length;
            if (0.0..track_w).contains(&x(seam)) {
                area = area.child(
                    el().key(format!("seam-{id}-{n}"))
                        .absolute(x(seam), y + 2.0)
                        .size(1.0, ROW_H - 4.0)
                        .fill(t.text),
                );
            }
        }
        // Trim handles, unless the block is too small to still be grabbed between them.
        if block_w >= HANDLE_W * 3.0 || held {
            for (hold, key, at) in [
                (Hold::Left, "trim-start", left),
                (Hold::Right, "trim-end", right - HANDLE_W),
            ] {
                area = area.child(
                    el().key(format!("{key}-{id}"))
                        .absolute(at.max(0.0), y + 2.0)
                        .size(HANDLE_W, ROW_H - 4.0)
                        .radius(3.0)
                        .fill(t.text.alpha(if selected { 0.8 } else { 0.35 }))
                        .cursor(Cursor::Grab)
                        .on_drag(move |s: &mut State, d: &mut Drag, _| {
                            s.drag_layer(d, id, hold, pps)
                        }),
                );
            }
        }
    }
    if (0.0..=track_w).contains(&x(e.playhead)) {
        area = area.child(
            el().key("layer-head")
                .absolute((x(e.playhead) - 1.0).max(0.0), 0.0)
                .size(2.0, view_h)
                .fill(t.text),
        );
    }

    let viewport = row().items_start().child(names).child(area);
    let rows = if max_scroll > 0.0 || view_h < content_h {
        let step = ROW_H;
        let arrow = |key: &str, up: bool, glyph, delta: f32| {
            icon_button(
                key,
                if up {
                    tr!("timeline.layers_up")
                } else {
                    tr!("timeline.layers_down")
                },
                glyph,
                s.settings.dark_mode,
            )
            .w(bar_w)
            .h(16.0)
            .px(0.0)
            .on_press(move |s: &mut State| s.scroll_lanes(delta, view_h, content_h))
        };
        let arrows = view_h >= 76.0;
        let bar_h = if arrows { view_h - 36.0 } else { view_h }.max(20.0);
        let thumb_h = ((bar_h * view_h) / content_h.max(1.0)).clamp(22.0, bar_h);
        let thumb_top = if max_scroll > 0.0 {
            (bar_h - thumb_h) * scroll / max_scroll
        } else {
            0.0
        };
        let thumb = el()
            .key("lanes-thumb")
            .role("slider")
            .label(tr!("timeline.scroll_layers"))
            .absolute(0.0, thumb_top)
            .size(bar_w, thumb_h)
            .radius(6.0)
            .fill(accent.alpha(0.9))
            .cursor(Cursor::Grab)
            .on_drag(move |s: &mut State, d: &mut Drag, _| {
                s.drag_lanes_scrollbar(d, view_h, content_h, thumb_h)
            });
        let track = el()
            .key("lanes-track")
            .w(bar_w)
            .h(bar_h)
            .radius(6.0)
            .fill(t.control_off.alpha(0.4))
            .child(thumb);
        let mut bar = col()
            .key("lanes-scrollbar")
            .w(bar_w)
            .h(view_h)
            .gap(2.0)
            .items_center();
        if arrows {
            bar = bar
                .child(arrow("lanes-up", true, &icons::UP, -step))
                .child(track)
                .child(arrow("lanes-down", false, &icons::CHEVRON_DOWN, step));
        } else {
            bar = bar.child(track);
        }
        row()
            .w(width)
            .gap(0.0)
            .items_start()
            .child(viewport)
            .child(bar)
    } else {
        row().w(width).items_start().child(viewport)
    };
    // For many layers the names and lanes scroll together.
    Some(
        col()
            .key("layers")
            // Time runs left to right in both languages.
            .dir(Direction::Ltr)
            .w(width)
            .gap(6.0)
            .child(toolbar(s, width))
            .child(row().child(el().w(names_w).h(RULER_H)).child(ruler))
            .child(rows),
    )
}

fn kind_icon(item: &Item) -> &'static rune::Icon {
    match item.kind {
        LayerKind::Video => &icons::FILM,
        LayerKind::Gif => &icons::RANGE,
        LayerKind::Audio if item.muted => &icons::CANCEL,
        LayerKind::Audio => &icons::MUSIC,
    }
}

/// The fields of the selected layer.
fn inspector(s: &State, item: &Item) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let f = &s.editor.fields;
    let input = |edit: &TextEdit, key: &str, label: &str, get: fn(&mut State) -> &mut TextEdit| {
        labelled(
            label,
            ltr_field(edit, key, "", get, dark_mode).on_submit(|s: &mut State, _| s.apply_fields()),
            dark_mode,
        )
    };
    let pair = |a: El, b: El| {
        row()
            .w_full()
            .gap(6.0)
            .child(a.grow(1.0))
            .child(b.grow(1.0))
    };
    let mut col = col()
        .key("inspector")
        .w_full()
        .gap(8.0)
        .child(
            text(item.name.clone())
                .font(type_::LABEL)
                .color(t.text)
                .w_full()
                .truncate()
                .dir(Direction::Auto),
        )
        .child(input(&f.at, "layer-at", tr!("timeline.at"), |s| {
            &mut s.editor.fields.at
        }))
        .child(pair(
            input(&f.source_in, "layer-in", tr!("timeline.trim_in"), |s| {
                &mut s.editor.fields.source_in
            }),
            input(&f.length, "layer-length", tr!("timeline.length"), |s| {
                &mut s.editor.fields.length
            }),
        ));
    if item.kind != LayerKind::Audio {
        col = col
            .child(input(&f.size, "layer-size", tr!("timeline.size"), |s| {
                &mut s.editor.fields.size
            }))
            .child(pair(
                input(&f.x, "layer-x", tr!("timeline.x"), |s| {
                    &mut s.editor.fields.x
                }),
                input(&f.y, "layer-y", tr!("timeline.y"), |s| {
                    &mut s.editor.fields.y
                }),
            ));
    }
    let fx = item.effects;
    let chip = |key: &str, label: &str, glyph: &'static rune::Icon, on: bool, preset: Preset| {
        tab_button(key, label, glyph, on, dark_mode)
            .h(34.0)
            .px(8.0)
            .grow(1.0)
            .on_press(move |s: &mut State| s.toggle_preset(preset))
    };
    let mut fx_col = rune::col()
        .key("effects")
        .w_full()
        .gap(8.0)
        .child(
            text(tr!("timeline.effects"))
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            text(tr!("timeline.effects_hint"))
                .font(type_::LABEL)
                .color(t.text_secondary)
                .w_full()
                .wrap(),
        );
    if item.kind != LayerKind::Audio {
        fx_col = fx_col
            .child(pair(
                chip(
                    "fx-bw",
                    tr!("timeline.bw"),
                    &icons::STAMP,
                    fx.grayscale,
                    Preset::Grayscale,
                ),
                chip(
                    "fx-vivid",
                    tr!("timeline.vivid"),
                    &icons::RANGE,
                    fx.saturation > 1.01,
                    Preset::Vivid,
                ),
            ))
            .child(pair(
                chip(
                    "fx-mirror",
                    tr!("timeline.mirror"),
                    &icons::REFRESH,
                    fx.flip_horizontal,
                    Preset::Mirror,
                ),
                chip(
                    "fx-flip-v",
                    tr!("timeline.flip_v"),
                    &icons::REFRESH,
                    fx.flip_vertical,
                    Preset::FlipVertical,
                ),
            ))
            .child(pair(
                chip(
                    "fx-blur",
                    tr!("timeline.blur_preset"),
                    &icons::SETTINGS,
                    fx.blur > 0.01,
                    Preset::Blur,
                ),
                chip(
                    "fx-brighten",
                    tr!("timeline.brighten"),
                    &icons::ADD,
                    fx.brightness > 0.01,
                    Preset::Brighten,
                ),
            ))
            .child(
                chip(
                    "fx-darken",
                    tr!("timeline.darken"),
                    &icons::CANCEL,
                    fx.brightness < -0.01,
                    Preset::Darken,
                )
                .w_full()
                .px(8.0),
            );
    }
    fx_col = fx_col
        .child(pair(
            chip(
                "fx-fast",
                tr!("timeline.fast"),
                &icons::FWD5,
                fx.speed() > 1.01,
                Preset::Fast,
            ),
            chip(
                "fx-slow",
                tr!("timeline.slow"),
                &icons::BACK5,
                fx.speed() < 0.99,
                Preset::Slow,
            ),
        ))
        .child(pair(
            chip(
                "fx-fade-in",
                tr!("timeline.fade_in"),
                &icons::MARK_IN,
                fx.fade_in > 0.0,
                Preset::FadeIn,
            ),
            chip(
                "fx-fade-out",
                tr!("timeline.fade_out"),
                &icons::MARK_OUT,
                fx.fade_out > 0.0,
                Preset::FadeOut,
            ),
        ));
    col = col.child(fx_col);
    if item.has_audio() {
        col = col
            .child(input(
                &f.volume,
                "layer-volume",
                tr!("timeline.volume"),
                |s| &mut s.editor.fields.volume,
            ))
            .child(
                tab_button(
                    "mute",
                    tr!("timeline.mute"),
                    &icons::CANCEL,
                    item.muted,
                    dark_mode,
                )
                .w_full()
                .h(34.0)
                .on_press(State::toggle_mute),
            );
    }
    col.child(
        button(
            "apply-layer",
            tr!("timeline.apply"),
            &icons::CHECK,
            dark_mode,
        )
        .w_full()
        .on_press(State::apply_fields),
    )
}

/// The sidebar section.
pub(super) fn section(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let e = &s.editor;
    let note = |message: &str| {
        text(message.to_owned())
            .font(type_::LABEL)
            .color(t.text_secondary)
            .w_full()
            .wrap()
    };
    let mut section = col()
        .key("timeline-section")
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(
                    tile_button(
                        "add-selection",
                        tr!("timeline.add_selection"),
                        &icons::SCISSORS,
                        false,
                        dark_mode,
                        64.0,
                    )
                    .grow(1.0)
                    .on_press(State::add_selection),
                )
                .child(
                    tile_button(
                        "add-clip",
                        tr!("timeline.add_file"),
                        &icons::ADD,
                        false,
                        dark_mode,
                        64.0,
                    )
                    .grow(1.0)
                    .on_press_tx(State::browse_clip),
                ),
        )
        .child(
            tile_button(
                "add-audio",
                tr!("timeline.add_audio"),
                &icons::MUSIC,
                false,
                dark_mode,
                52.0,
            )
            .w_full()
            .on_press_tx(State::browse_audio),
        )
        .child(labelled(
            tr!("timeline.gif_seconds"),
            ltr_field(
                &e.gif_seconds,
                "gif-seconds",
                "",
                |s| &mut s.editor.gif_seconds,
                dark_mode,
            ),
            dark_mode,
        ));
    match e.selected.and_then(|id| e.timeline.get(id)) {
        Some(item) => section = section.child(inspector(s, item)),
        None => section = section.child(note(tr!("timeline.hint"))),
    }
    if !e.timeline.is_empty() {
        section = section.child(note(&trf!(
            "timeline.total",
            value = precise(e.timeline.duration())
        )));
    }
    section
}
