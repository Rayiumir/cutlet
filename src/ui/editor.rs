//! Editor tab: a video on disk, offline player, and clip creation.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

mod layers;

use rune::tok::{self, radius, type_};
use rune::{
    Align, Cursor, Direction, Drag, El, FileDialogOptions, Phase, Pixels, ScrollSpec, SurfaceFit,
    TextEdit, Tx, col, el, icon, row, text,
};

use crate::checklist::{ExportPlan, PlannedItem, build_checklist, free_disk_space};
use crate::icons;
use crate::jobs;
use crate::logic::{
    AUDIO_EXTENSIONS, Intro, Rotation, VIDEO_EXTENSIONS, Video, fmt_time, is_video_file, parse_time,
};
use crate::playback;
use crate::preset::{OutputFormat, Quality, ScaleSize};
use crate::settings::cache_dir;
use crate::timeline::{Render, Timeline};
use crate::watermark::{IMAGE_EXTENSIONS, Kind, Position, Watermark, is_image_file};

use super::checklist_modal::{ChecklistModal, ChecklistOrigin};
use super::dropdown::{self, Menu};
use super::widgets::{
    button, card, field, icon_button, labelled, ltr_field, primary, tab_button, tile_button,
};
use super::{State, Status, Tab};

const BAR_H: f32 = 22.0;
const PANEL_W: f32 = 280.0;

#[derive(Default)]
pub struct Editor {
    /// Sidebar section
    section: Section,
    /// The watermark fields; its other options are in Settings.
    logo: TextEdit,
    caption: TextEdit,
    /// Rotation applied to the clip.
    rotation: Rotation,
    /// The intro (start) frame image and its duration.
    intro_frame: TextEdit,
    intro_duration: TextEdit,
    /// The intro frame image shown on the player.
    intro_sprite: Option<SpriteView>,
    intro_sprite_id: u64,
    /// The watermark image that is shown and dragged on the player.
    sprite: Option<SpriteView>,
    sprite_id: u64,
    /// The watermark's position and corner at the moment dragging starts
    drag_from: Option<(Position, (i32, i32))>,
    video: Option<Video>,
    /// Videos in the videos folder, newest first
    library: Vec<PathBuf>,
    start: TextEdit,
    end: TextEdit,
    name: TextEdit,
    position: f64,
    preview: Pixels,
    has_preview: bool,
    /// The number of the latest request; old replies are discarded.
    open_id: u64,
    frame_id: u64,
    frame_busy: bool,
    /// `Some` means playing.
    playing: Option<playback::Playback>,
    play_id: u64,
    /// End of the range playback; `None` means until the end of the video.
    play_until: Option<f64>,
    resume_after_drag: bool,
    /// `Some` while a video is being made.
    export: Option<Export>,
    /// The layers. Empty means an ordinary cut.
    timeline: Timeline,
    /// Earlier states of the layers, for undo.
    undo: Vec<Timeline>,
    selected: Option<u64>,
    /// The time on the layers; `position` is the time in the source video.
    playhead: f64,
    on_timeline: bool,
    snap_off: bool,
    zoom: u32,
    /// The first second the lanes show.
    view_start: f64,
    grab: Option<layers::Grab>,
    /// Moving or scaling a picture layer on the player.
    player_grab: Option<layers::PlayerGrab>,
    /// First visible pixel of the lane rows, and where a scrollbar drag began.
    lanes_scroll: f32,
    lanes_drag: Option<f32>,
    fields: layers::Fields,
    /// How long a GIF added next should repeat, in seconds.
    gif_seconds: TextEdit,
}

pub struct Export {
    pub progress: f32,
    pub cancel: Arc<AtomicBool>,
    pub started: Instant,
    /// Checklist lines, each with the progress at which it is done.
    pub steps: Vec<(String, f32)>,
}

struct SpriteView {
    pixels: Pixels,
    /// Dimensions in video pixels
    size: (u32, u32),
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Section {
    #[default]
    Clip,
    Watermark,
    Timeline,
}

impl Editor {
    pub fn new(mark: &Watermark) -> Self {
        Editor {
            logo: TextEdit::new(mark.image.as_str()),
            caption: TextEdit::new(mark.text.as_str()),
            ..Default::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.video.is_some()
    }

    pub fn is_exporting(&self) -> bool {
        self.export.is_some()
    }

    pub fn export(&self) -> Option<&Export> {
        self.export.as_ref()
    }

    pub fn rotation(&self) -> Rotation {
        self.rotation
    }

    pub fn library(&self) -> &[PathBuf] {
        &self.library
    }

    /// The size of the output picture: the video's size after rotation.
    fn output_size(&self) -> Option<(u32, u32)> {
        let size = self.video.as_ref()?.size?;
        Some(self.rotation.rotated_size(size))
    }
}

/// Videos in a folder, newest first.
fn videos_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut videos: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| is_video_file(p) && p.is_file())
        .map(|p| (p.metadata().and_then(|m| m.modified()).ok(), p))
        .collect();
    videos.sort_by_key(|b| std::cmp::Reverse(b.0));
    videos.into_iter().map(|(_, p)| p).collect()
}

impl State {
    /// Rotating changes the preview, the picture's size and so the watermark and intro.
    pub fn set_rotation(&mut self, rotation: Rotation) {
        self.editor.rotation = rotation;
        self.refresh_frame();
        self.refresh_sprite();
        self.refresh_intro();
    }

    pub fn refresh_library(&mut self) {
        self.editor.library = videos_in(&self.settings.download_dir);
    }

    pub fn dropped(&mut self, paths: &[PathBuf]) {
        // An image dropped onto an open editor is the watermark logo.
        let image = paths.iter().find(|p| is_image_file(p));
        if let (Some(image), true) = (image, self.editor.is_open()) {
            self.switch_tab(Tab::Editor);
            return self.set_logo(image);
        }
        match paths.iter().find(|p| is_video_file(p)) {
            Some(path) => {
                let path = path.clone();
                self.switch_tab(Tab::Editor);
                self.open_video(path);
            }
            None => self.fail(tr!("editor.no_video_file_was_dropped")),
        }
    }

    fn set_logo(&mut self, path: &Path) {
        self.editor.logo = TextEdit::new(&*path.to_string_lossy());
        self.editor.section = Section::Watermark;
        self.settings.watermark.kind = Kind::Image;
        self.watermark_changed();
    }

    fn browse_logo(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: tr!("watermark.choose_title").into(),
            ..Default::default()
        }
        .filter("Image", IMAGE_EXTENSIONS);
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.set_logo(&path),
            Ok(None) => {}
            Err(e) => s.fail(trf!("editor.could_not_open_the_file", e = e)),
        });
    }

    fn browse_intro(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: tr!("editor.choose_intro_frame").into(),
            ..Default::default()
        }
        .filter("Image", IMAGE_EXTENSIONS);
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => {
                s.editor.intro_frame = TextEdit::new(&*path.to_string_lossy());
                if s.editor.intro_duration.text.trim().is_empty() {
                    s.editor.intro_duration = TextEdit::new("3");
                }
                s.refresh_intro();
            }
            Ok(None) => {}
            Err(e) => s.fail(trf!("editor.could_not_open_the_file", e = e)),
        });
    }

    /// Saves the options and refreshes the watermark image.
    pub fn watermark_changed(&mut self) {
        self.settings.watermark.image = self.editor.logo.text.trim().to_owned();
        self.settings.watermark.text = self.editor.caption.text.trim().to_owned();
        if !self.save_settings() {
            return;
        }
        self.status = Status::Idle;
        self.refresh_sprite();
    }

    /// Removes the watermark entirely and resets the options to their initial state.
    pub fn remove_watermark(&mut self) {
        self.settings.watermark = Watermark::default();
        self.editor.logo = TextEdit::new("");
        self.editor.caption = TextEdit::new("");
        self.editor.drag_from = None;
        self.menu = None;
        self.watermark_changed();
    }

    /// Builds the watermark image in the background. Incomplete input means no image.
    fn refresh_sprite(&mut self) {
        self.editor.sprite_id += 1;
        let id = self.editor.sprite_id;
        let mark = self.settings.watermark.clone();
        let size = self.editor.output_size();
        let (Some(size), Some(handle), Ok(true)) = (size, self.handle.clone(), mark.validate())
        else {
            self.editor.sprite = None;
            return;
        };
        std::thread::spawn(move || {
            let result = mark.render(size, &cache_dir());
            handle.update(move |s, _| {
                if s.editor.sprite_id != id {
                    return;
                }
                s.editor.sprite = None;
                match result {
                    Ok(Some(sprite)) => {
                        let size = (sprite.width, sprite.height);
                        s.editor.sprite = Some(SpriteView {
                            pixels: Pixels::from_rgba(size.0, size.1, sprite.rgba),
                            size,
                        });
                    }
                    Ok(None) => {}
                    Err(e) => s.fail(e),
                }
            });
        });
    }

    /// Loads the intro image for the player. A missing file means no image.
    fn refresh_intro(&mut self) {
        self.editor.intro_sprite_id += 1;
        let id = self.editor.intro_sprite_id;
        let path = PathBuf::from(self.editor.intro_frame.text.trim());
        let (Some(video), Some(handle), true) = (
            self.editor.output_size(),
            self.handle.clone(),
            path.is_file(),
        ) else {
            self.editor.intro_sprite = None;
            return;
        };
        // The part of the player the video covers.
        let fit =
            (jobs::PREVIEW_W as f32 / video.0 as f32).min(jobs::PREVIEW_H as f32 / video.1 as f32);
        let size = (
            (video.0 as f32 * fit).round() as u32,
            (video.1 as f32 * fit).round() as u32,
        );
        std::thread::spawn(move || {
            let result = jobs::still(&path, size);
            handle.update(move |s, _| {
                if s.editor.intro_sprite_id != id {
                    return;
                }
                s.editor.intro_sprite = None;
                match result {
                    Ok(rgba) => {
                        s.editor.intro_sprite = Some(SpriteView {
                            pixels: Pixels::from_rgba(size.0, size.1, rgba),
                            size: video,
                        });
                    }
                    Err(e) => s.fail(trf!("editor.preview", e = e)),
                }
            });
        });
    }

    /// Seconds from the start of the clip to the playhead.
    fn clip_time(&self) -> f64 {
        if self.editor.shows_timeline() {
            return self.editor.playhead;
        }
        self.editor.position - parse_time(&self.editor.start.text).unwrap_or(0.0)
    }

    /// "Custom" in the menu: starts from the current position.
    pub fn custom_position(&self) -> Position {
        let current = self.settings.watermark.position;
        let size = self.editor.output_size();
        match (current, size, &self.editor.sprite) {
            (Position::Custom { .. }, ..) => current,
            (_, Some(video), Some(sprite)) => {
                let (x, y) = current.place(video, sprite.size);
                Position::at((x as f32, y as f32), video, sprite.size)
            }
            _ => Position::Custom { x: 500, y: 500 },
        }
    }

    /// Dragging the watermark with the mouse; `scale` is screen points per video pixel.
    fn drag_watermark(&mut self, d: &Drag, scale: f32) {
        let size = self.editor.output_size();
        let (Some(video), Some(sprite)) = (size, &self.editor.sprite) else {
            return;
        };
        let item = sprite.size;
        if d.phase == Phase::Down {
            let position = self.settings.watermark.position;
            self.editor.drag_from = Some((position, position.place(video, item)));
            return;
        }
        let Some((before, corner)) = self.editor.drag_from else {
            return;
        };
        // A click without movement doesn't turn a preset position into a custom one.
        if d.dx != 0.0 || d.dy != 0.0 {
            let to = (
                corner.0 as f32 + d.dx / scale,
                corner.1 as f32 + d.dy / scale,
            );
            self.settings.watermark.position = Position::at(to, video, item);
        }
        if d.phase == Phase::Up {
            self.editor.drag_from = None;
            if d.cancelled() {
                self.settings.watermark.position = before;
            } else if self.settings.watermark.position != before {
                self.save_settings();
            }
        }
    }

    pub fn open_video(&mut self, path: PathBuf) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.close_video();
        let id = self.editor.open_id;
        self.status = Status::Busy(tr!("editor.opening_video").into());
        std::thread::spawn(move || {
            let result = jobs::open_local(&path);
            handle.update(move |s, _| {
                if s.editor.open_id != id {
                    return;
                }
                match result {
                    Ok(video) => {
                        s.editor.video = Some(video);
                        s.status = Status::Idle;
                        s.refresh_frame();
                        s.refresh_sprite();
                        s.refresh_intro();
                    }
                    Err(e) => s.fail(e),
                }
            });
        });
    }

    fn close_video(&mut self) {
        self.pause();
        let e = &mut self.editor;
        e.open_id += 1;
        e.frame_id += 1;
        e.video = None;
        e.has_preview = false;
        e.sprite = None;
        e.sprite_id += 1;
        e.drag_from = None;
        e.position = 0.0;
        e.on_timeline = false;
        e.playhead = 0.0;
        e.grab = None;
        e.player_grab = None;
        e.lanes_scroll = 0.0;
        e.lanes_drag = None;
        e.start = TextEdit::new("");
        e.end = TextEdit::new("");
        e.name = TextEdit::new("");
        e.rotation = Rotation::None;
        e.intro_frame = TextEdit::new("");
        e.intro_duration = TextEdit::new("");
        e.intro_sprite = None;
        e.intro_sprite_id += 1;
        self.status = Status::Idle;
        self.refresh_library();
    }

    fn duration(&self) -> f64 {
        self.editor.video.as_ref().map_or(0.0, |v| v.duration)
    }

    /// Both fields empty and the picture is changed (watermark, rotation or intro): the whole
    /// video.
    fn whole_video(&self) -> bool {
        (self.settings.watermark.kind != Kind::None
            || self.editor.rotation != Rotation::None
            || !self.editor.intro_frame.text.trim().is_empty())
            && self.editor.start.text.trim().is_empty()
            && self.editor.end.text.trim().is_empty()
    }

    /// A valid range, or the reason it is invalid.
    fn range(&self) -> Result<(f64, f64), &'static str> {
        if self.whole_video() && self.duration() > 0.0 {
            return Ok((0.0, self.duration()));
        }
        let start = parse_time(&self.editor.start.text).ok_or(tr!("editor.set_the_start_time"))?;
        let end = parse_time(&self.editor.end.text).ok_or(tr!("editor.set_the_end_time"))?;
        let duration = self.duration();
        if end <= start {
            Err(tr!("editor.end_must_be_after_start"))
        } else if duration > 0.0 && end > duration + 1.0 {
            Err(tr!("editor.end_is_beyond_the_end"))
        } else {
            Ok((start, end))
        }
    }

    fn seek(&mut self, to: f64) {
        if self.editor.video.is_some() {
            let end = (self.editor.total() - 0.1).max(0.0);
            self.editor.set_now(to.clamp(0.0, end));
        }
    }

    pub fn step(&mut self, delta: f64) {
        self.seek(self.editor.now() + delta);
        self.refresh_frame();
    }

    /// Only one ffmpeg runs at a time for the still image; after it finishes,
    /// it is requested again if the position has changed.
    fn refresh_frame(&mut self) {
        if self.editor.playing.is_some() {
            let e = &mut self.editor;
            if e.play_until.is_some_and(|end| e.now() >= end) {
                e.play_until = None;
            }
            return self.start_playback();
        }
        self.editor.frame_id += 1;
        if !self.editor.frame_busy {
            self.fetch_frame();
        }
    }

    fn fetch_frame(&mut self) {
        let (Some(video), Some(handle)) = (&self.editor.video, self.handle.clone()) else {
            return;
        };
        let (stream, at, id) = (
            video.preview.clone(),
            self.editor.now(),
            self.editor.frame_id,
        );
        let pixels = self.editor.preview.clone();
        self.editor.frame_busy = true;
        let rotation = self.editor.rotation;
        let layers = self.editor.shows_timeline().then(|| {
            (
                self.editor.timeline.clone(),
                jobs::preview_canvas(self.editor.output_size().unwrap_or((16, 9))),
                PathBuf::from(&video.best.url),
            )
        });
        std::thread::spawn(move || {
            let result = match layers {
                Some((timeline, canvas, source)) => {
                    let render = Render {
                        timeline: &timeline,
                        canvas,
                        fps: 30.0,
                        rotation,
                        source: Some(&source),
                    };
                    jobs::timeline_frame(&render, at)
                }
                None => jobs::frame(&stream, at, rotation),
            };
            handle.update(move |s, _| {
                s.editor.frame_busy = false;
                if s.editor.playing.is_some() {
                    return;
                }
                if s.editor.frame_id != id {
                    return s.fetch_frame();
                }
                match result {
                    Ok(rgba) => {
                        pixels.set(jobs::PREVIEW_W, jobs::PREVIEW_H, rgba);
                        s.editor.has_preview = true;
                    }
                    Err(e) => s.fail(trf!("editor.preview", e = e)),
                }
            });
        });
    }

    pub fn mark_start(&mut self) {
        if self.editor.video.is_some() && !self.editor.shows_timeline() {
            self.editor.start = TextEdit::new(fmt_time(self.editor.position));
        }
    }

    pub fn mark_end(&mut self) {
        if self.editor.video.is_some() && !self.editor.shows_timeline() {
            self.editor.end = TextEdit::new(fmt_time(self.editor.position));
        }
    }

    /// The play/pause button: from the current time.
    pub fn toggle_play(&mut self) {
        if self.editor.playing.is_some() {
            return self.pause();
        }
        let margin = if self.editor.shows_timeline() {
            0.15
        } else {
            1.0
        };
        if self.editor.now() >= self.editor.total() - margin {
            self.editor.set_now(0.0);
        }
        self.editor.play_until = None;
        self.start_playback();
    }

    /// Plays only the selected range, from its start.
    fn play_range(&mut self) {
        self.editor.on_timeline = false;
        match self.range() {
            Ok((start, end)) => {
                self.seek(start);
                self.editor.play_until = Some(end);
                self.start_playback();
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn pause(&mut self) {
        self.editor.play_id += 1;
        self.editor.playing = None;
    }

    fn start_playback(&mut self) {
        self.pause();
        let (Some(video), Some(handle)) = (&self.editor.video, self.handle.clone()) else {
            return;
        };
        let e = &self.editor;
        let from = e.now();
        let until = e.play_until.or(e.shows_timeline().then(|| e.total()));
        let source = if e.shows_timeline() {
            playback::Source::Timeline {
                timeline: e.timeline.clone(),
                canvas: jobs::preview_canvas(e.output_size().unwrap_or((16, 9))),
                rotation: e.rotation,
                source: Some(PathBuf::from(&video.best.url)),
            }
        } else {
            playback::Source::Video {
                stream: video.preview.clone(),
                rotation: e.rotation,
            }
        };
        let request = playback::Request {
            source,
            from,
            length: until.map(|end| end - from).filter(|length| *length > 0.0),
        };
        // An in-flight still-image reply must not land on top of playback.
        self.editor.frame_id += 1;
        self.editor.has_preview = true;
        let id = self.editor.play_id;
        let (on_time, on_end) = (handle.clone(), handle);
        self.editor.playing = Some(playback::start(
            request,
            self.editor.preview.clone(),
            move |at| {
                on_time.update(move |s, _| {
                    if s.editor.play_id == id {
                        s.editor.set_now(at.min(s.editor.total()));
                    }
                });
            },
            move |result| {
                on_end.update(move |s, _| {
                    if s.editor.play_id != id {
                        return;
                    }
                    s.pause();
                    if let Err(e) = result {
                        s.fail(trf!("editor.playback", e = e));
                    }
                });
            },
        ));
    }

    /// Dragging the timeline during playback: pause, then resume from the new position after release.
    fn scrub(&mut self, to: f64, phase: Phase) {
        if phase == Phase::Down {
            self.editor.resume_after_drag = self.editor.playing.is_some();
            self.pause();
        }
        self.seek(to);
        if phase == Phase::Up {
            if std::mem::take(&mut self.editor.resume_after_drag) {
                self.editor.play_until = None;
                self.start_playback();
            } else {
                self.refresh_frame();
            }
        }
    }

    fn export_clip(&mut self) {
        if self.editor.export.is_some() {
            return;
        }
        if self.batch.is_exporting() {
            return self.fail(tr!("app.export_busy"));
        }
        self.settings.watermark.image = self.editor.logo.text.trim().to_owned();
        self.settings.watermark.text = self.editor.caption.text.trim().to_owned();
        self.save_settings();
        let layered = !self.editor.timeline.is_empty();
        let (start, end) = if layered {
            (0.0, self.editor.timeline.duration())
        } else {
            match self.range() {
                Ok(range) => range,
                Err(e) => return self.fail(e),
            }
        };
        let mark = self.settings.watermark.clone();
        let watermark_error = mark.validate().err();
        let Some(video) = &self.editor.video else {
            return;
        };
        let name = match self.editor.name.text.trim() {
            "" => format!("{} {}", video.title, fmt_time(start)),
            name => name.to_owned(),
        };
        let intro_text = self.editor.intro_frame.text.trim();
        let intro_enabled = !intro_text.is_empty();
        let intro_error = if intro_enabled {
            let image = PathBuf::from(intro_text);
            if !image.is_file() {
                Some(tr!("editor.intro_frame_not_found").into())
            } else if parse_time(&self.editor.intro_duration.text).unwrap_or(0.0) <= 0.0 {
                Some(tr!("editor.intro_duration_required").into())
            } else {
                None
            }
        } else {
            None
        };
        // Layers are always re-encoded.
        let quality = if self.settings.exact || layered {
            Quality::Balanced
        } else {
            Quality::FastCopy
        };
        let source_path = PathBuf::from(&video.best.url);
        let source_bytes = std::fs::metadata(&source_path)
            .ok()
            .map(|m| m.len())
            .filter(|_| !layered);
        let missing_source = self
            .editor
            .timeline
            .items
            .iter()
            .flat_map(|i| &i.segments)
            .any(|part| !part.path.is_file());
        let plan = ExportPlan {
            items: vec![PlannedItem {
                source: Some(source_path),
                output_name: name,
                duration: (end - start).max(0.0),
                source_duration: (video.duration > 0.0).then_some(video.duration),
                source_size: video.size,
                source_bytes,
                duplicate_in_batch: false,
                exists_on_disk: false,
                missing_source,
            }],
            dir: self.settings.clip_dir.clone(),
            format: OutputFormat::Mp4,
            quality,
            scale: ScaleSize::Original,
            rotation: self.editor.rotation,
            watermark_enabled: mark.kind != Kind::None,
            watermark_error,
            intro_enabled,
            intro_error,
            free_bytes: free_disk_space(&self.settings.clip_dir),
            bitrate_bps: None,
        };
        let checklist = build_checklist(&plan);
        let settings_summary = format!(
            "{} • {} • {}",
            OutputFormat::Mp4.label(),
            quality.label(),
            ScaleSize::Original.label()
        );
        self.checklist = Some(ChecklistModal {
            origin: ChecklistOrigin::Editor,
            checklist,
            settings_summary,
            output_dir: self.settings.clip_dir.display().to_string(),
        });
    }

    pub fn start_editor_export(&mut self) {
        if self.editor.export.is_some() {
            return;
        }
        if self.batch.is_exporting() {
            return self.fail(tr!("app.export_busy"));
        }
        if !self.editor.timeline.is_empty() {
            return self.start_timeline_export();
        }
        let (start, end) = match self.range() {
            Ok(range) => range,
            Err(e) => return self.fail(e),
        };
        let mark = self.settings.watermark.clone();
        if let Err(e) = mark.validate() {
            self.editor.section = Section::Watermark;
            return self.fail(e);
        }
        let (Some(video), Some(handle)) = (&self.editor.video, self.handle.clone()) else {
            return;
        };
        let name = match self.editor.name.text.trim() {
            "" => format!("{} {}", video.title, fmt_time(start)),
            name => name.to_owned(),
        };
        let size = video.size;
        if mark.kind != Kind::None && size.is_none() {
            return self.fail(tr!("watermark.no_size"));
        }
        let intro = match self.editor.intro_frame.text.trim() {
            "" => None,
            path => {
                let image = PathBuf::from(path);
                if !image.is_file() {
                    return self.fail(tr!("editor.intro_frame_not_found"));
                }
                let Some(size) = self.editor.output_size() else {
                    return self.fail(tr!("watermark.no_size"));
                };
                let duration = parse_time(&self.editor.intro_duration.text).unwrap_or(0.0);
                if duration <= 0.0 {
                    return self.fail(tr!("editor.intro_duration_required"));
                }
                Some(Intro {
                    image,
                    duration,
                    size,
                })
            }
        };
        let quality = if self.settings.exact {
            Quality::Balanced
        } else {
            Quality::FastCopy
        };
        let mut request = jobs::ClipRequest {
            stream: video.best.clone(),
            start,
            end,
            format: OutputFormat::Mp4,
            quality,
            scale: ScaleSize::Original,
            rotation: self.editor.rotation,
            dir: self.settings.clip_dir.clone(),
            name,
            watermark: None,
            intro,
            custom: None,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.pause();
        self.editor.export = Some(Export {
            progress: 0.0,
            cancel: cancel.clone(),
            started: Instant::now(),
            steps: export_steps(&[(tr!("progress.render").into(), 1.0)]),
        });
        self.status = Status::Busy(tr!("editor.creating_clip").into());
        std::thread::spawn(move || {
            let progress = handle.clone();
            let mut shown = 0.0;
            let overlay = match size {
                Some(size) => mark.overlay(request.rotation.rotated_size(size), &cache_dir()),
                None => Ok(None),
            };
            let result = overlay.and_then(|overlay| {
                request.watermark = overlay;
                jobs::export(&request, &cancel, move |p| {
                    if p - shown >= 0.01 {
                        shown = p;
                        progress.update(move |s, _| {
                            if let Some(export) = &mut s.editor.export {
                                export.progress = p;
                            }
                        });
                    }
                })
            });
            handle.update(move |s, _| {
                s.editor.export = None;
                match result {
                    Ok(path) => {
                        s.status = Status::Idle;
                        s.notify(tr!("editor.clip_saved"), Some(path), 4);
                    }
                    Err(e) => s.fail(e),
                }
            });
        });
    }
}

impl State {
    fn start_timeline_export(&mut self) {
        let mark = self.settings.watermark.clone();
        if let Err(e) = mark.validate() {
            self.editor.section = Section::Watermark;
            return self.fail(e);
        }
        let (Some(video), Some(handle)) = (&self.editor.video, self.handle.clone()) else {
            return;
        };
        let Some(size) = self.editor.output_size() else {
            return self.fail(tr!("watermark.no_size"));
        };
        let intro = match self.editor.intro_frame.text.trim() {
            "" => None,
            path => {
                let image = PathBuf::from(path);
                let duration = parse_time(&self.editor.intro_duration.text).unwrap_or(0.0);
                if !image.is_file() {
                    return self.fail(tr!("editor.intro_frame_not_found"));
                }
                if duration <= 0.0 {
                    return self.fail(tr!("editor.intro_duration_required"));
                }
                Some(Intro {
                    image,
                    duration,
                    size,
                })
            }
        };
        let name = match self.editor.name.text.trim() {
            "" => trf!("timeline.default_name", title = video.title),
            name => name.to_owned(),
        };
        let source = video.best.url.clone();
        let timeline = self.editor.timeline.clone();
        let total = timeline.duration().max(0.001);
        // One step per layer, in the order the rendering reaches their ends.
        let mut ends: Vec<f64> = timeline.items.iter().map(|i| i.end()).collect();
        ends.sort_by(f64::total_cmp);
        let steps: Vec<(String, f32)> = ends
            .iter()
            .enumerate()
            .map(|(i, end)| {
                (
                    trf!("progress.part", current = i + 1, total = ends.len()),
                    (end / total) as f32,
                )
            })
            .collect();
        let mut request = jobs::TimelineRequest {
            timeline,
            source: Some(PathBuf::from(&source)),
            size,
            fps: 30.0,
            rotation: self.editor.rotation,
            quality: Quality::Balanced,
            dir: self.settings.clip_dir.clone(),
            name,
            watermark: None,
            intro,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.pause();
        self.editor.export = Some(Export {
            progress: 0.0,
            cancel: cancel.clone(),
            started: Instant::now(),
            steps: export_steps(&steps),
        });
        self.status = Status::Busy(tr!("editor.creating_clip").into());
        std::thread::spawn(move || {
            let progress = handle.clone();
            let mut shown = 0.0;
            // The result keeps the frame rate of the open video.
            if let Ok((_, Some(fps))) = jobs::streams(&source) {
                request.fps = fps;
            }
            let result = mark.overlay(size, &cache_dir()).and_then(|overlay| {
                request.watermark = overlay;
                jobs::export_timeline(&request, &cancel, move |p| {
                    if p - shown >= 0.01 {
                        shown = p;
                        progress.update(move |s, _| {
                            if let Some(export) = &mut s.editor.export {
                                export.progress = p;
                            }
                        });
                    }
                })
            });
            handle.update(move |s, _| {
                s.editor.export = None;
                match result {
                    Ok(path) => {
                        s.status = Status::Idle;
                        s.notify(tr!("editor.clip_saved"), Some(path), 4);
                    }
                    Err(e) => s.fail(e),
                }
            });
        });
    }
}

/// Preparing, the rendering steps, then saving. Saving is done when the pop-up closes.
fn export_steps(render: &[(String, f32)]) -> Vec<(String, f32)> {
    let mut steps = vec![(tr!("progress.prepare").to_string(), 0.0)];
    steps.extend_from_slice(render);
    steps.push((tr!("progress.save").to_string(), 2.0));
    steps
}

// ---------------------------------------------------------------- view

fn timeline(s: &State, width: f32) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let duration = s.editor.total().max(1.0);
    let x = |secs: f64| ((secs / duration).clamp(0.0, 1.0) as f32) * width;
    let mut bar = el()
        .key("timeline")
        // Video time runs left to right in both languages.
        .dir(Direction::Ltr)
        .role("slider")
        .label("Timeline")
        .w(width)
        .h(BAR_H)
        .radius(5.0)
        .fill(t.control_off)
        .on_drag(|s: &mut State, d: &mut Drag, _| {
            let ratio = f64::from((d.x / d.w.max(1.0)).clamp(0.0, 1.0));
            s.scrub(ratio * s.editor.total(), d.phase);
        });
    // The selected range is highlighted on the bar.
    if let (Ok((a, b)), false, false) = (s.range(), s.whole_video(), s.editor.shows_timeline()) {
        bar = bar.child(
            el().key("range")
                .absolute(x(a), 0.0)
                .size((x(b) - x(a)).max(2.0), BAR_H)
                .fill(tok::accent(0, s.settings.dark_mode).alpha(0.45)),
        );
    }
    bar.child(
        el().key("head")
            .absolute((x(s.editor.now()) - 1.5).max(0.0), 0.0)
            .size(3.0, BAR_H)
            .fill(t.text),
    )
}

fn controls(s: &State, width: f32) -> El {
    let playing = s.editor.playing.is_some();
    let dark_mode = s.settings.dark_mode;
    let source = !s.editor.shows_timeline();
    // The bar keeps every button inside the player width, shrinking them when narrow.
    let icon_count = if source { 7.0 } else { 4.0 };
    let gap = if width < 340.0 {
        3.0
    } else if width < 460.0 {
        5.0
    } else {
        8.0
    };
    let play_w = if width < 340.0 { 48.0 } else { 64.0 };
    let icon_w = ((width - play_w - gap * icon_count) / icon_count).clamp(22.0, 42.0);
    let step = |key: &str, label: &str, glyph, delta: f64| {
        icon_button(key, label, glyph, dark_mode)
            .w(icon_w)
            .on_press(move |s: &mut State| s.step(delta))
    };
    let (play_label, play_icon) = match playing {
        true => (tr!("editor.pause_space"), &icons::PAUSE),
        false => (tr!("editor.play_space"), &icons::PLAY),
    };
    row()
        .dir(Direction::Ltr)
        .w_full()
        .gap(gap)
        .center()
        .children(source.then(|| {
            icon_button("mark-in", tr!("editor.start_i"), &icons::MARK_IN, dark_mode)
                .w(icon_w)
                .on_press(State::mark_start)
        }))
        .child(step(
            "back5",
            tr!("editor.back_5_seconds"),
            &icons::BACK5,
            -5.0,
        ))
        .child(step(
            "back1",
            tr!("editor.back_1_second"),
            &icons::BACK1,
            -1.0,
        ))
        .child(
            primary("play", "", play_icon, dark_mode)
                .label(play_label)
                .help(play_label)
                .w(play_w)
                .on_press(State::toggle_play),
        )
        .child(step(
            "fwd1",
            tr!("editor.forward_1_second"),
            &icons::FWD1,
            1.0,
        ))
        .child(step(
            "fwd5",
            tr!("editor.forward_5_seconds"),
            &icons::FWD5,
            5.0,
        ))
        .children(source.then(|| {
            icon_button("mark-out", tr!("editor.end_o"), &icons::MARK_OUT, dark_mode)
                .w(icon_w)
                .on_press(State::mark_end)
        }))
        .children(source.then(|| {
            icon_button(
                "play-range",
                tr!("editor.play_selected_range"),
                &icons::RANGE,
                dark_mode,
            )
            .w(icon_w)
            .on_press(State::play_range)
        }))
}

/// The watermark on the player, where it lands in the output.
fn watermark_layer(s: &State, width: f32) -> Option<El> {
    let video = s.editor.output_size()?;
    let sprite = s.editor.sprite.as_ref()?;
    if !s.editor.has_preview {
        return None;
    }
    // Fits the video preview in a 16:9 frame with black bars.
    let (frame_w, frame_h) = (jobs::PREVIEW_W as f32, jobs::PREVIEW_H as f32);
    let fit = (frame_w / video.0 as f32).min(frame_h / video.1 as f32);
    let zoom = width / frame_w;
    let scale = fit * zoom;
    let left = (frame_w - video.0 as f32 * fit) / 2.0 * zoom;
    let top = (frame_h - video.1 as f32 * fit) / 2.0 * zoom;
    let mark = &s.settings.watermark;
    let (x, y) = mark
        .position_at(s.clip_time(), video, sprite.size)
        .place(video, sprite.size);
    let layer = el()
        .key("watermark")
        .label(tr!("tab.watermark"))
        .absolute(left + x as f32 * scale, top + y as f32 * scale)
        .size(sprite.size.0 as f32 * scale, sprite.size.1 as f32 * scale)
        .pixels_fit(&sprite.pixels, SurfaceFit::Fit);
    // A watermark that moves by itself can't be dragged.
    if mark.interval > 0.0 {
        return Some(layer);
    }
    let dragging = s.editor.drag_from.is_some();
    Some(
        layer
            .cursor(if dragging {
                Cursor::Grabbing
            } else {
                Cursor::Grab
            })
            .on_drag(move |s: &mut State, d: &mut Drag, _| s.drag_watermark(d, scale)),
    )
}

/// The intro image, while the playhead is in the part of the clip it covers.
fn intro_layer(s: &State, width: f32) -> Option<El> {
    let sprite = s.editor.intro_sprite.as_ref()?;
    let duration = parse_time(&s.editor.intro_duration.text)?;
    if !s.editor.has_preview || !(0.0..duration).contains(&s.clip_time()) {
        return None;
    }
    let (frame_w, frame_h) = (jobs::PREVIEW_W as f32, jobs::PREVIEW_H as f32);
    let fit = (frame_w / sprite.size.0 as f32).min(frame_h / sprite.size.1 as f32);
    let zoom = width / frame_w;
    let (w, h) = (
        sprite.size.0 as f32 * fit * zoom,
        sprite.size.1 as f32 * fit * zoom,
    );
    Some(
        el().key("intro")
            .absolute((width - w) / 2.0, (frame_h * zoom - h) / 2.0)
            .size(w, h)
            .pixels_fit(&sprite.pixels, SurfaceFit::Fit),
    )
}

fn player(s: &State, width: f32, window_h: f32) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let height = width * jobs::PREVIEW_H as f32 / jobs::PREVIEW_W as f32;
    let mut screen = el()
        .key("screen")
        // The watermark coordinates are physical and are not mirrored in Persian.
        .dir(Direction::Ltr)
        .size(width, height)
        .center()
        .radius(radius::SM)
        .fill(rune::oklch(0.0, 0.0, 0.0))
        .on_press(State::toggle_play);
    if s.editor.has_preview {
        screen = screen.pixels_fit(&s.editor.preview, SurfaceFit::Fit);
    }
    screen = screen
        .children(watermark_layer(s, width))
        .children(intro_layer(s, width));
    for layer in layers::player_layers(s, width) {
        screen = screen.child(layer);
    }
    let clock = format!(
        "{} / {}",
        fmt_time(s.editor.now()),
        fmt_time(s.editor.total())
    );
    col()
        .w(width)
        .gap(10.0)
        .children(layers::preview_tabs(s))
        .child(screen)
        .child(timeline(s, width))
        .child(
            row()
                .dir(Direction::Ltr)
                .w_full()
                .justify_center()
                .child(text(clock).font(type_::BODY.mono()).color(t.text)),
        )
        .child(controls(s, width))
        .children(layers::lanes(
            s,
            width,
            (window_h * 0.34).clamp(90.0, 300.0),
        ))
}

/// The time field and the "Insert current time" button next to it.
fn time_row(input: El, set: El) -> El {
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(input.grow(1.0).shrink())
        .child(set)
}

fn clip_section(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let e = &s.editor;
    let summary = match s.range() {
        Ok((a, b)) if s.whole_video() => trf!("editor.whole_video", value = fmt_time(b - a)),
        Ok((a, b)) => trf!("editor.clip_length", value = fmt_time(b - a)),
        Err(e) => e.to_owned(),
    };
    col()
        .key("clip-section")
        .w_full()
        .gap(12.0)
        .child(labelled(
            tr!("editor.start"),
            time_row(
                ltr_field(
                    &e.start,
                    "start",
                    "00:00:00",
                    |s| &mut s.editor.start,
                    dark_mode,
                ),
                icon_button(
                    "set-start",
                    tr!("editor.use_current_video_time"),
                    &icons::MARK_IN,
                    dark_mode,
                )
                .on_press(State::mark_start),
            ),
            dark_mode,
        ))
        .child(labelled(
            tr!("editor.end"),
            time_row(
                ltr_field(&e.end, "end", "00:00:00", |s| &mut s.editor.end, dark_mode),
                icon_button(
                    "set-end",
                    tr!("editor.use_current_video_time"),
                    &icons::MARK_OUT,
                    dark_mode,
                )
                .on_press(State::mark_end),
            ),
            dark_mode,
        ))
        .child(text(summary).font(type_::LABEL).color(t.text_secondary))
        .child(labelled(
            tr!("editor.clip_name_optional"),
            field(&e.name, "name", "", |s| &mut s.editor.name, dark_mode).dir(Direction::Auto),
            dark_mode,
        ))
        .child(labelled(
            tr!("rotation.rotation"),
            dropdown::trigger(s, Menu::Rotation),
            dark_mode,
        ))
        .child(labelled(
            tr!("editor.intro_frame"),
            time_row(
                ltr_field(
                    &e.intro_frame,
                    "intro-frame",
                    "/path/intro.png",
                    |s| &mut s.editor.intro_frame,
                    dark_mode,
                )
                .on_submit(|s: &mut State, _| s.refresh_intro())
                .on_focus_change(|s: &mut State, focused, _| {
                    if !focused {
                        s.refresh_intro();
                    }
                }),
                icon_button(
                    "browse-intro",
                    tr!("editor.choose_intro_frame"),
                    &icons::FOLDER,
                    dark_mode,
                )
                .on_press_tx(State::browse_intro),
            ),
            dark_mode,
        ))
        .child(labelled(
            tr!("editor.intro_duration"),
            ltr_field(
                &e.intro_duration,
                "intro-duration",
                "3",
                |s| &mut s.editor.intro_duration,
                dark_mode,
            ),
            dark_mode,
        ))
}

fn watermark_section(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let e = &s.editor;
    let kind = s.settings.watermark.kind;
    // The text is applied to the preview on Enter or when the field loses focus.
    let commit = |input: El| {
        input
            .on_submit(|s: &mut State, _| s.watermark_changed())
            .on_focus_change(|s: &mut State, focused, _| {
                if !focused {
                    s.watermark_changed();
                }
            })
    };
    let choice = |label: &str, menu| labelled(label, dropdown::trigger(s, menu), dark_mode);
    let mut section = col()
        .key("watermark-section")
        .w_full()
        .gap(12.0)
        .child(labelled(
            tr!("watermark.type"),
            time_row(
                dropdown::trigger(s, Menu::WatermarkKind),
                icon_button(
                    "remove-watermark",
                    tr!("watermark.remove"),
                    &icons::CANCEL,
                    dark_mode,
                )
                .on_press(State::remove_watermark),
            ),
            dark_mode,
        ));
    section = match kind {
        Kind::None => return section,
        Kind::Image => section.child(labelled(
            tr!("watermark.logo_file"),
            time_row(
                commit(ltr_field(
                    &e.logo,
                    "logo",
                    "/path/logo.png",
                    |s| &mut s.editor.logo,
                    dark_mode,
                )),
                icon_button(
                    "browse-logo",
                    tr!("watermark.choose_title"),
                    &icons::FOLDER,
                    dark_mode,
                )
                .on_press_tx(State::browse_logo),
            ),
            dark_mode,
        )),
        Kind::Text => section.child(labelled(
            tr!("watermark.your_text"),
            commit(field(
                &e.caption,
                "caption",
                "@channel",
                |s| &mut s.editor.caption,
                dark_mode,
            ))
            .dir(Direction::Auto),
            dark_mode,
        )),
    };
    section
        .child(choice(tr!("watermark.position"), Menu::WatermarkPosition))
        .child(choice(tr!("watermark.size"), Menu::WatermarkSize))
        .child(choice(tr!("watermark.opacity"), Menu::WatermarkOpacity))
        .child(choice(tr!("watermark.interval"), Menu::WatermarkInterval))
        .child(
            text(tr!("watermark.note"))
                .font(type_::LABEL)
                .color(t.text_secondary)
                .w_full()
                .wrap(),
        )
}

fn section_tabs(s: &State) -> El {
    let dark_mode = s.settings.dark_mode;
    let tab = |key: &str, label: &str, glyph, section: Section| {
        tile_button(
            key,
            label,
            glyph,
            s.editor.section == section,
            dark_mode,
            56.0,
        )
        .grow(1.0)
        .on_press(move |s: &mut State| s.editor.section = section)
    };
    row()
        .w_full()
        .gap(6.0)
        .child(tab(
            "section-clip",
            tr!("tab.clip"),
            &icons::SCISSORS,
            Section::Clip,
        ))
        .child(tab(
            "section-watermark",
            tr!("tab.watermark"),
            &icons::STAMP,
            Section::Watermark,
        ))
        .child(tab(
            "section-timeline",
            tr!("tab.timeline"),
            &icons::LAYERS,
            Section::Timeline,
        ))
}

fn panel(s: &State, width: f32) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let e = &s.editor;
    let title = e.video.as_ref().map_or(String::new(), |v| v.title.clone());
    // Cancelling is done in the progress pop-up.
    let label = if e.timeline.is_empty() {
        tr!("editor.create_clip")
    } else {
        tr!("timeline.export")
    };
    let action = primary("export", label, &icons::SCISSORS, dark_mode)
        .w_full()
        .h(42.0)
        .on_press(State::export_clip);
    let panel = card("panel", dark_mode)
        .w(width)
        .child(
            text(title)
                .font(type_::LABEL)
                .color(t.text)
                .w_full()
                .truncate()
                .dir(Direction::Auto),
        )
        .child(section_tabs(s))
        .child(match e.section {
            Section::Clip => clip_section(s),
            Section::Watermark => watermark_section(s),
            Section::Timeline => layers::section(s),
        })
        .child(action);
    // Side by side, so the panel is visible without scrolling even in the smallest window.
    panel.child(
        row()
            .w_full()
            .gap(6.0)
            .child(
                button(
                    "open-clips",
                    tr!("editor.clips_folder"),
                    &icons::FOLDER,
                    dark_mode,
                )
                .px(6.0)
                .grow(1.0)
                .on_press(|s: &mut State| s.open_folder(s.settings.clip_dir.clone())),
            )
            .child(
                button(
                    "close",
                    tr!("editor.close_video"),
                    &icons::CANCEL,
                    dark_mode,
                )
                .px(6.0)
                .grow(1.0)
                .on_press(State::close_video),
            ),
    )
}

/// When no video is open: a drop zone and the videos in the videos folder.
fn library(s: &State, window_w: f32) -> El {
    let t = tok::theme(s.settings.dark_mode);
    // The drop zone scales down on narrow windows.
    let narrow = window_w < 640.0;
    let mut list = col().key("library").w_full().gap(6.0);
    for (index, path) in s.editor.library.iter().enumerate() {
        let name = path
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let path = path.clone();
        list = list.child(
            row()
                .key(format!("file-{index}"))
                .role("button")
                .focusable(true)
                .w_full()
                .gap(10.0)
                .padding(12.0)
                .center_y()
                .radius(radius::SM)
                .fill(t.card)
                .press_scale(0.99)
                .child(icon(&icons::FILM, 18.0).color(t.text_secondary))
                .child(
                    text(name)
                        .font(type_::BODY)
                        .color(t.text)
                        .shrink()
                        .truncate()
                        .dir(Direction::Auto),
                )
                .on_press(move |s: &mut State| s.open_video(path.clone())),
        );
    }
    let hint = if s.editor.library.is_empty() {
        tr!("editor.drop_the_file")
    } else {
        tr!("editor.videos_folder")
    };

    let drop_zone = col()
        .key("drop-zone")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .padding(if narrow { 16.0 } else { 30.0 })
        .radius(radius::MD)
        .border(2.0, t.separator)
        .border_dash(6.0, 6.0)
        .center()
        .child(icon(&icons::ADD, if narrow { 72.0 } else { 128.0 }).color(t.text_secondary))
        .child(
            text(hint)
                .font(tok::TextStyle::new(if narrow { 22.0 } else { 30.0 }, 600.0))
                .color(t.text_secondary)
                .align(Align::Center)
                .w_full()
                .wrap(),
        );

    col()
        .key("library-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(drop_zone)
        .child(
            col()
                .key("library-scroll")
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
}

pub fn view(s: &State, (window_w, window_h): (f32, f32)) -> El {
    if s.editor.video.is_none() {
        return library(s, window_w);
    }
    // The page adapts to the window: the panel narrows and the player fills the rest, and when
    // the window is too narrow for both the panel moves under the player.
    let available_w = (window_w - 32.0).max(240.0);
    let side_by_side = available_w >= 760.0;
    let panel_w = if side_by_side { PANEL_W } else { available_w };
    let room_w = if side_by_side {
        (available_w - panel_w - 16.0).max(200.0)
    } else {
        available_w
    };
    // Keep the controls in view by not letting the picture grow past the window height.
    let by_height = ((window_h - 240.0).max(120.0)) * 16.0 / 9.0;
    let width = room_w.min(by_height).max(200.0);
    let body = if side_by_side {
        row()
            .key("editor-body")
            .w_full()
            .gap(16.0)
            .justify_center()
            .items_start()
            .child(player(s, width, window_h))
            .child(panel(s, panel_w))
    } else {
        col()
            .key("editor-body")
            .w_full()
            .gap(16.0)
            .child(
                row()
                    .w_full()
                    .justify_center()
                    .child(player(s, width, window_h)),
            )
            .child(panel(s, panel_w))
    };
    col()
        .key("editor-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body)
}

pub fn demo(s: &mut State) {
    s.tab = Tab::Editor;
    let stream = crate::logic::Stream {
        url: String::new(),
        headers: vec![],
    };
    s.editor.video = Some(Video {
        title: "Sample: Counter Strike stream".into(),
        duration: 7919.0,
        best: stream.clone(),
        preview: stream,
        size: Some((1920, 1080)),
    });
    s.editor.position = 1529.0;
    s.editor.start = TextEdit::new("00:20:00");
    s.editor.end = TextEdit::new("00:32:00");
}

pub fn demo_watermark(s: &mut State) {
    s.editor.section = Section::Watermark;
    s.settings.watermark.kind = Kind::Text;
    s.editor.caption = TextEdit::new("@raycode");
}
