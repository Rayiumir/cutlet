//! Batch tab: queue multiple videos and export them with a saved preset.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use rune::tok::{self, radius, type_};
use rune::{
    Align, Direction, El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, icon, row, text,
};

use crate::checklist::{ExportPlan, PlannedItem, build_checklist, format_bytes, free_disk_space};
use crate::icons;
use crate::jobs;
use crate::logic::{Rotation, VIDEO_EXTENSIONS, fmt_time, is_video_file};
use crate::preset::{OutputFormat, Preset, Quality, ScaleSize, slug_id};
use crate::settings::cache_dir;
use crate::watermark::Kind;

use super::checklist_modal::{ChecklistModal, ChecklistOrigin};
use super::dropdown::{self, Menu};
use super::widgets::{
    button, card, error_color, field, icon_button, labelled, primary, progress_bar,
};
use super::{State, Status, Tab};

const PANEL_W: f32 = 300.0;
/// ffprobe runs for newly added files, at most this many at once.
const MAX_PROBES: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum ItemStatus {
    Probing,
    Ready,
    Running(f32),
    Done(PathBuf),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct BatchItem {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub duration: f64,
    pub size: Option<(u32, u32)>,
    pub file_bytes: Option<u64>,
    pub status: ItemStatus,
}

pub struct BatchRun {
    pub current: usize,
    pub total: usize,
    pub overall: f32,
    pub cancel: Arc<AtomicBool>,
    pub started: Instant,
}

pub struct Batch {
    pub items: Vec<BatchItem>,
    next_id: u64,
    pub selected_preset_id: String,
    pub preset_name: TextEdit,
    pub format: OutputFormat,
    pub quality: Quality,
    pub scale: ScaleSize,
    pub rotation: Rotation,
    pub apply_watermark: bool,
    pub run: Option<BatchRun>,
    /// Limits how many ffprobe runs look at newly added files at once.
    probe_slots: Arc<(Mutex<usize>, Condvar)>,
}

impl Default for Batch {
    fn default() -> Self {
        let first = Preset::builtin_list().into_iter().next().unwrap();
        Batch {
            items: Vec::new(),
            next_id: 1,
            selected_preset_id: first.id,
            preset_name: TextEdit::new(""),
            format: first.format,
            quality: first.quality,
            scale: first.size,
            rotation: first.rotation,
            apply_watermark: first.apply_watermark,
            run: None,
            probe_slots: Arc::new((Mutex::new(0), Condvar::new())),
        }
    }
}

impl Batch {
    pub fn is_exporting(&self) -> bool {
        self.run.is_some()
    }

    pub fn apply_preset(&mut self, preset: &Preset) {
        self.selected_preset_id = preset.id.clone();
        self.format = preset.format;
        self.quality = preset.quality;
        self.scale = preset.size;
        self.rotation = preset.rotation;
        self.apply_watermark = preset.apply_watermark;
        if !preset.builtin {
            self.preset_name = TextEdit::new(preset.name.as_str());
        }
    }
}

pub fn all_presets(s: &State) -> Vec<Preset> {
    let mut list = Preset::builtin_list();
    list.extend(s.settings.presets.iter().cloned());
    list
}

pub fn selected_preset_is_custom(s: &State) -> bool {
    s.settings
        .presets
        .iter()
        .any(|p| p.id == s.batch.selected_preset_id)
}

impl State {
    pub fn select_batch_preset(&mut self, index: usize) {
        let presets = all_presets(self);
        if let Some(preset) = presets.get(index) {
            self.batch.apply_preset(preset);
        }
    }

    pub fn save_batch_preset(&mut self) {
        let name = self.batch.preset_name.text.trim().to_owned();
        if name.is_empty() {
            return self.fail(tr!("batch.preset_name_required"));
        }
        let id = slug_id(&name);
        let preset = Preset {
            id: id.clone(),
            name,
            format: self.batch.format,
            quality: self.batch.quality,
            size: self.batch.scale,
            rotation: self.batch.rotation,
            apply_watermark: self.batch.apply_watermark,
            builtin: false,
        };
        if let Some(existing) = self.settings.presets.iter_mut().find(|p| p.id == id) {
            *existing = preset;
        } else {
            self.settings.presets.push(preset);
        }
        self.batch.selected_preset_id = id;
        if self.save_settings() {
            self.notify(tr!("batch.preset_saved"), None, 3);
        }
    }

    pub fn delete_batch_preset(&mut self) {
        let id = self.batch.selected_preset_id.clone();
        let before = self.settings.presets.len();
        self.settings.presets.retain(|p| p.id != id);
        if self.settings.presets.len() != before {
            let fallback = Preset::builtin_list().into_iter().next().unwrap();
            self.batch.apply_preset(&fallback);
            self.batch.preset_name = TextEdit::new("");
            self.save_settings();
        }
    }

    pub fn browse_batch_files(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: tr!("batch.add_videos").into(),
            ..Default::default()
        }
        .filter("Video", VIDEO_EXTENSIONS);
        tx.open_files(options, |s: &mut State, result, _| match result {
            Ok(Some(paths)) => s.add_batch_files(&paths),
            Ok(None) => {}
            Err(e) => s.fail(trf!("editor.could_not_open_the_file", e = e)),
        });
    }

    pub fn add_library_to_batch(&mut self) {
        self.refresh_library();
        let paths = self.editor.library().to_vec();
        self.add_batch_files(&paths);
    }

    pub fn add_batch_files(&mut self, paths: &[PathBuf]) {
        let mut added = 0usize;
        for path in paths {
            if !is_video_file(path) {
                continue;
            }
            if self.batch.items.iter().any(|it| it.path == *path) {
                continue;
            }
            let id = self.batch.next_id;
            self.batch.next_id += 1;
            let title = path
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            let file_bytes = std::fs::metadata(path).ok().map(|m| m.len());
            self.batch.items.push(BatchItem {
                id,
                path: path.clone(),
                title,
                duration: 0.0,
                size: None,
                file_bytes,
                status: ItemStatus::Probing,
            });
            added += 1;
            if let Some(handle) = self.handle.clone() {
                let probe_path = path.clone();
                let slots = self.batch.probe_slots.clone();
                std::thread::spawn(move || {
                    // Adding a whole folder must not run one ffprobe per file all at once.
                    {
                        let (open, slot_free) = &*slots;
                        let mut running = open.lock().unwrap_or_else(|e| e.into_inner());
                        while *running >= MAX_PROBES {
                            running = slot_free.wait(running).unwrap_or_else(|e| e.into_inner());
                        }
                        *running += 1;
                    }
                    let result = jobs::probe_file(&probe_path);
                    {
                        let (open, slot_free) = &*slots;
                        let mut running = open.lock().unwrap_or_else(|e| e.into_inner());
                        *running -= 1;
                        slot_free.notify_all();
                    }
                    handle.update(move |s, _| {
                        if let Some(item) = s.batch.items.iter_mut().find(|it| it.id == id) {
                            match result {
                                Ok(probed) => {
                                    item.duration = probed.video.duration;
                                    item.size = probed.video.size;
                                    item.file_bytes = probed.file_size.or(item.file_bytes);
                                    item.status = ItemStatus::Ready;
                                }
                                Err(e) => item.status = ItemStatus::Failed(e),
                            }
                        }
                    });
                });
            }
        }
        if added == 0 && !paths.is_empty() && self.batch.items.is_empty() {
            self.fail(tr!("editor.no_video_file_was_dropped"));
        } else {
            self.status = Status::Idle;
        }
    }

    pub fn remove_batch_item(&mut self, id: u64) {
        if self.batch.is_exporting() {
            return;
        }
        self.batch.items.retain(|it| it.id != id);
    }

    pub fn clear_batch(&mut self) {
        if self.batch.is_exporting() {
            return;
        }
        self.batch.items.clear();
        self.status = Status::Idle;
    }

    pub fn open_batch_checklist(&mut self) {
        if self.batch.is_exporting() {
            return;
        }
        if self.editor.is_exporting() {
            return self.fail(tr!("app.export_busy"));
        }
        let watermark_enabled =
            self.batch.apply_watermark && self.settings.watermark.kind != Kind::None;
        let watermark_error = if watermark_enabled {
            self.settings.watermark.validate().err()
        } else {
            None
        };
        let items: Vec<PlannedItem> = self
            .batch
            .items
            .iter()
            .map(|it| PlannedItem {
                source: Some(it.path.clone()),
                output_name: it.title.clone(),
                duration: it.duration,
                source_duration: (it.duration > 0.0).then_some(it.duration),
                source_size: it.size,
                source_bytes: it.file_bytes,
                duplicate_in_batch: false,
                exists_on_disk: false,
                missing_source: !it.path.is_file(),
            })
            .collect();
        let plan = ExportPlan {
            items,
            dir: self.settings.clip_dir.clone(),
            format: self.batch.format,
            quality: self.batch.quality,
            scale: self.batch.scale,
            rotation: self.batch.rotation,
            watermark_enabled,
            watermark_error,
            intro_enabled: false,
            intro_error: None,
            free_bytes: free_disk_space(&self.settings.clip_dir),
        };
        let checklist = build_checklist(&plan);
        let settings_summary = format!(
            "{} • {} • {}",
            self.batch.format.label(),
            self.batch.quality.label(),
            self.batch.scale.label()
        );
        self.checklist = Some(ChecklistModal {
            origin: ChecklistOrigin::Batch,
            checklist,
            settings_summary,
            output_dir: self.settings.clip_dir.display().to_string(),
        });
    }

    pub fn start_batch_export(&mut self) {
        if self.batch.is_exporting() || self.batch.items.is_empty() {
            return;
        }
        if self.editor.is_exporting() {
            return self.fail(tr!("app.export_busy"));
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        struct JobEntry {
            id: u64,
            path: PathBuf,
            name: String,
            duration: f64,
            size: Option<(u32, u32)>,
        }
        let jobs_list: Vec<JobEntry> = self
            .batch
            .items
            .iter()
            .map(|it| JobEntry {
                id: it.id,
                path: it.path.clone(),
                name: it.title.clone(),
                duration: it.duration,
                size: it.size,
            })
            .collect();
        let total = jobs_list.len();
        let format = self.batch.format;
        let quality = self.batch.quality;
        let scale = self.batch.scale;
        let rotation = self.batch.rotation;
        let dir = self.settings.clip_dir.clone();
        let watermark = self
            .batch
            .apply_watermark
            .then(|| self.settings.watermark.clone())
            .filter(|m| m.kind != Kind::None);
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch.run = Some(BatchRun {
            current: 0,
            total,
            overall: 0.0,
            cancel: cancel.clone(),
            started: Instant::now(),
        });
        for it in &mut self.batch.items {
            it.status = ItemStatus::Ready;
        }
        self.status = Status::Busy(trf!("batch.running", current = 1, total = total));

        std::thread::spawn(move || {
            let mut succeeded = 0usize;
            let mut failed = 0usize;
            let mut last_out: Option<PathBuf> = None;

            for (index, entry) in jobs_list.into_iter().enumerate() {
                let JobEntry {
                    id,
                    path,
                    name,
                    mut duration,
                    mut size,
                } = entry;
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let current = index + 1;
                let progress_handle = handle.clone();
                handle.update(move |s, _| {
                    if let Some(run) = &mut s.batch.run {
                        run.current = current;
                        run.overall = index as f32 / total as f32;
                    }
                    if let Some(it) = s.batch.items.iter_mut().find(|it| it.id == id) {
                        it.status = ItemStatus::Running(0.0);
                    }
                    s.status =
                        Status::Busy(trf!("batch.running", current = current, total = total));
                });

                if duration <= 0.0 {
                    match jobs::probe_file(&path) {
                        Ok(probed) => {
                            duration = probed.video.duration;
                            size = probed.video.size;
                        }
                        Err(e) => {
                            failed += 1;
                            handle.update(move |s, _| {
                                if let Some(it) = s.batch.items.iter_mut().find(|it| it.id == id) {
                                    it.status = ItemStatus::Failed(e);
                                }
                            });
                            continue;
                        }
                    }
                }

                let overlay = match (&watermark, size) {
                    (Some(mark), Some(src_size)) => {
                        let out_size = scale.scaled_size(rotation.rotated_size(src_size));
                        mark.overlay(out_size, &cache_dir())
                    }
                    (Some(_), None) => Err(tr!("watermark.no_size").into()),
                    (None, _) => Ok(None),
                };

                let req = overlay.map(|overlay| jobs::ClipRequest {
                    stream: crate::logic::Stream {
                        url: path.to_string_lossy().into_owned(),
                        headers: vec![],
                    },
                    start: 0.0,
                    end: duration,
                    format,
                    quality,
                    scale,
                    rotation,
                    dir: dir.clone(),
                    name,
                    watermark: overlay,
                    intro: None,
                });

                let mut shown = 0.0;
                let result = req.and_then(|req| {
                    jobs::export(&req, &cancel, |p| {
                        if p - shown >= 0.02 {
                            shown = p;
                            progress_handle.update(move |s, _| {
                                if let Some(run) = &mut s.batch.run {
                                    run.overall = (index as f32 + p) / total as f32;
                                }
                                if let Some(it) = s.batch.items.iter_mut().find(|it| it.id == id) {
                                    it.status = ItemStatus::Running(p);
                                }
                            });
                        }
                    })
                });

                match result {
                    Ok(out_path) => {
                        succeeded += 1;
                        last_out = Some(out_path.clone());
                        handle.update(move |s, _| {
                            if let Some(it) = s.batch.items.iter_mut().find(|it| it.id == id) {
                                it.status = ItemStatus::Done(out_path);
                            }
                        });
                    }
                    Err(e) => {
                        failed += 1;
                        let cancelled = cancel.load(Ordering::Relaxed);
                        handle.update(move |s, _| {
                            if let Some(it) = s.batch.items.iter_mut().find(|it| it.id == id) {
                                it.status = ItemStatus::Failed(e);
                            }
                        });
                        if cancelled {
                            break;
                        }
                    }
                }
            }

            let cancelled = cancel.load(Ordering::Relaxed);
            handle.update(move |s, _| {
                s.batch.run = None;
                if cancelled {
                    s.status = if succeeded > 0 {
                        Status::Error(trf!("batch.cancelled_with_saved", done = succeeded))
                    } else {
                        Status::Error(tr!("jobs.cancelled").into())
                    };
                } else if failed > 0 {
                    s.status = Status::Error(trf!(
                        "batch.finished_with_errors",
                        done = succeeded,
                        failed = failed
                    ));
                } else {
                    s.status = Status::Idle;
                    s.notify(trf!("batch.finished", count = succeeded), last_out, 6);
                }
            });
        });
    }
}

fn queue_item(item: &BatchItem, dark_mode: bool, busy: bool) -> El {
    let t = tok::theme(dark_mode);
    let accent = tok::accent(0, dark_mode);
    let mut meta = Vec::new();
    if item.duration > 0.0 {
        meta.push(fmt_time(item.duration));
    }
    if let Some((w, h)) = item.size {
        meta.push(format!("{w}x{h}"));
    }
    if let Some(bytes) = item.file_bytes {
        meta.push(format_bytes(bytes));
    }
    let meta_text = if meta.is_empty() {
        String::new()
    } else {
        meta.join(" • ")
    };

    let (status_label, status_color) = match &item.status {
        ItemStatus::Probing => (tr!("batch.status_probing").into(), t.text_secondary),
        ItemStatus::Ready => (tr!("batch.status_ready").into(), t.text_secondary),
        ItemStatus::Running(p) => (format!("{}%", (p * 100.0) as u32), accent),
        ItemStatus::Done(_) => (tr!("batch.status_done").into(), accent),
        ItemStatus::Failed(e) => (e.clone(), error_color()),
    };

    let id = item.id;
    let mut r = row()
        .key(format!("batch-item-{id}"))
        .w_full()
        .gap(10.0)
        .padding(12.0)
        .center_y()
        .radius(radius::SM)
        .fill(t.card)
        .child(icon(&icons::FILM, 18.0).color(t.text_secondary))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(
                    text(item.title.clone())
                        .font(type_::BODY)
                        .color(t.text)
                        .w_full()
                        .truncate()
                        .dir(Direction::Auto),
                )
                .child(
                    text(meta_text)
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .dir(Direction::Ltr),
                ),
        )
        .child(
            text(status_label)
                .font(type_::LABEL)
                .color(status_color)
                .dir(Direction::Auto),
        );
    if !busy {
        r = r.child(
            icon_button(
                &format!("batch-rm-{id}"),
                tr!("batch.remove"),
                &icons::CANCEL,
                dark_mode,
            )
            .on_press(move |s: &mut State| s.remove_batch_item(id)),
        );
    }
    r
}

fn queue_column(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let busy = s.batch.is_exporting();

    let toolbar = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            primary("batch-add", tr!("batch.add_videos"), &icons::ADD, dark_mode)
                .on_press_tx(State::browse_batch_files),
        )
        .child(
            button(
                "batch-add-folder",
                tr!("batch.add_from_folder"),
                &icons::FOLDER,
                dark_mode,
            )
            .on_press(State::add_library_to_batch),
        )
        .child(
            button("batch-clear", tr!("batch.clear"), &icons::TRASH, dark_mode)
                .on_press(State::clear_batch),
        );

    let body = if s.batch.items.is_empty() {
        col()
            .key("batch-empty")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(12.0)
            .padding(30.0)
            .radius(radius::MD)
            .border(2.0, t.separator)
            .border_dash(6.0, 6.0)
            .center()
            .child(icon(&icons::LAYERS, 72.0).color(t.text_secondary))
            .child(
                text(tr!("batch.empty_hint"))
                    .font(tok::TextStyle::new(20.0, 600.0))
                    .color(t.text_secondary)
                    .align(Align::Center)
                    .w_full()
                    .wrap(),
            )
    } else {
        let mut list = col().key("batch-list").w_full().gap(6.0);
        for item in &s.batch.items {
            list = list.child(queue_item(item, dark_mode, busy));
        }
        col()
            .key("batch-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list)
    };

    col()
        .grow(1.0)
        .shrink()
        .h_full()
        .min_h(0.0)
        .gap(10.0)
        .child(toolbar)
        .child(body)
}

fn preset_panel(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let dark_mode = s.settings.dark_mode;
    let is_custom = selected_preset_is_custom(s);

    let mut save_row = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            field(
                &s.batch.preset_name,
                "batch-preset-name",
                tr!("batch.preset_name_hint"),
                |s| &mut s.batch.preset_name,
                dark_mode,
            )
            .grow(1.0)
            .shrink(),
        )
        .child(
            icon_button(
                "batch-preset-save",
                tr!("batch.save_preset"),
                &icons::SAVE,
                dark_mode,
            )
            .on_press(State::save_batch_preset),
        );
    if is_custom {
        save_row = save_row.child(
            icon_button(
                "batch-preset-delete",
                tr!("batch.delete_preset"),
                &icons::TRASH,
                dark_mode,
            )
            .on_press(State::delete_batch_preset),
        );
    }

    let wm_active = s.batch.apply_watermark;
    let wm_btn = button(
        "batch-watermark-toggle",
        if wm_active {
            tr!("batch.watermark_on")
        } else {
            tr!("batch.watermark_off")
        },
        if wm_active {
            &icons::CHECK
        } else {
            &icons::STAMP
        },
        dark_mode,
    )
    .w_full()
    .on_press(|s: &mut State| s.batch.apply_watermark = !s.batch.apply_watermark);

    let action = match &s.batch.run {
        Some(_) => button(
            "batch-cancel",
            tr!("editor.cancel"),
            &icons::CANCEL,
            dark_mode,
        )
        .w_full()
        .h(42.0)
        .on_press(|s: &mut State| {
            if let Some(run) = &s.batch.run {
                run.cancel.store(true, Ordering::Relaxed);
            }
        }),
        None => primary(
            "batch-preview",
            tr!("batch.preview_and_start"),
            &icons::SCISSORS,
            dark_mode,
        )
        .w_full()
        .h(42.0)
        .on_press(State::open_batch_checklist),
    };

    let mut panel = card("batch-panel", dark_mode)
        .w(PANEL_W)
        .child(labelled(
            tr!("batch.preset"),
            dropdown::trigger(s, Menu::BatchPreset),
            dark_mode,
        ))
        .child(save_row)
        .child(labelled(
            tr!("preset.format"),
            dropdown::trigger(s, Menu::BatchFormat),
            dark_mode,
        ))
        .child(labelled(
            tr!("preset.quality"),
            dropdown::trigger(s, Menu::BatchQuality),
            dark_mode,
        ))
        .child(labelled(
            tr!("preset.size"),
            dropdown::trigger(s, Menu::BatchSize),
            dark_mode,
        ))
        .child(labelled(
            tr!("rotation.rotation"),
            dropdown::trigger(s, Menu::BatchRotation),
            dark_mode,
        ))
        .child(wm_btn)
        .child(action);

    if let Some(run) = &s.batch.run {
        let elapsed = run.started.elapsed().as_secs_f64();
        let percent = (run.overall * 100.0) as u32;
        let label = if run.overall > 0.01 && elapsed > 0.0 {
            let secs = ((1.0 - run.overall as f64) / (run.overall as f64 / elapsed)).max(0.0);
            trf!(
                "batch.progress_eta",
                current = run.current,
                total = run.total,
                percent = percent,
                remaining = fmt_time(secs)
            )
        } else {
            trf!(
                "batch.progress",
                current = run.current,
                total = run.total,
                percent = percent
            )
        };
        panel = panel
            .child(text(label).font(type_::LABEL).color(t.text_secondary))
            .child(progress_bar(run.overall, PANEL_W - 32.0, dark_mode));
    }

    panel.child(
        button(
            "batch-open-folder",
            tr!("editor.clips_folder"),
            &icons::FOLDER,
            dark_mode,
        )
        .w_full()
        .on_press(|s: &mut State| s.open_folder(s.settings.clip_dir.clone())),
    )
}

pub fn view(s: &State) -> El {
    row()
        .key("batch-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .items_start()
        .child(queue_column(s))
        .child(preset_panel(s))
}

pub fn demo(s: &mut State) {
    s.tab = Tab::Batch;
    s.batch.items = vec![
        BatchItem {
            id: 1,
            path: PathBuf::from("/videos/stream-part-1.mp4"),
            title: "stream-part-1".into(),
            duration: 1845.0,
            size: Some((1920, 1080)),
            file_bytes: Some(420 * 1024 * 1024),
            status: ItemStatus::Ready,
        },
        BatchItem {
            id: 2,
            path: PathBuf::from("/videos/stream-part-2.mkv"),
            title: "stream-part-2".into(),
            duration: 920.0,
            size: Some((1280, 720)),
            file_bytes: Some(180 * 1024 * 1024),
            status: ItemStatus::Ready,
        },
    ];
}
