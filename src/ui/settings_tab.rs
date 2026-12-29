//! Settings tab: folders, language, cut type, appearance and shortcuts.

use std::path::{Path, PathBuf};

use rune::tok::{self, radius, type_};
use rune::{El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, icon, row, text};

use crate::ffmpeg_setup::{self, Health, Source, System};
use crate::icons;
use crate::jobs;
use crate::settings::{self, Settings};

use super::dropdown::{self, Menu};
use super::widgets::{button, card, labelled, ltr_field, primary, progress_bar, white};
use super::{State, Tab};

/// The fields' text before saving
pub struct Form {
    download_dir: TextEdit,
    clip_dir: TextEdit,
    exact: bool,
}

impl Form {
    pub fn new(settings: &Settings) -> Self {
        Form {
            download_dir: TextEdit::new(&*settings.download_dir.to_string_lossy()),
            clip_dir: TextEdit::new(&*settings.clip_dir.to_string_lossy()),
            exact: settings.exact,
        }
    }

    /// Language and watermark are not in the form and come from `current`.
    fn settings(&self, current: &Settings) -> Result<Settings, &'static str> {
        let dir = |edit: &TextEdit| {
            Some(PathBuf::from(edit.text.trim()))
                .filter(|p| p.is_absolute())
                .ok_or(tr!("settings_tab.the_folder_path_must_be"))
        };
        Ok(Settings {
            download_dir: dir(&self.download_dir)?,
            clip_dir: dir(&self.clip_dir)?,
            exact: self.exact,
            language: current.language,
            appearance: current.appearance,
            dark_mode: current.dark_mode,
            watermark: current.watermark.clone(),
            presets: current.presets.clone(),
            remind_after: current.remind_after,
        })
    }
}

impl State {
    /// Validates and saves; `false` means something needs fixing.
    pub fn apply_settings(&mut self) -> bool {
        match self.form.settings(&self.settings) {
            Ok(settings) => {
                self.settings = settings;
                self.save_settings()
            }
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    /// Written only in a real run on disk; `false` means the write failed.
    pub fn save_settings(&mut self) -> bool {
        if self.handle.is_some()
            && let Err(e) = self.settings.save()
        {
            self.fail(trf!("settings_tab.could_not_save_settings", e = e));
            return false;
        }
        true
    }

    pub fn open_folder(&mut self, dir: PathBuf) {
        match std::fs::create_dir_all(&dir) {
            Ok(()) => self.open_path(&dir),
            Err(e) => self.fail(trf!("settings_tab.could_not_open_the_folder", e = e)),
        }
    }

    /// Opens a folder, file or web page with the system's default program.
    pub fn open_path(&mut self, target: &Path) {
        let opener = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        match std::process::Command::new(opener).arg(target).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(e) => self.fail(trf!("settings_tab.could_not_open_the_folder", e = e)),
        }
    }

    fn browse(&mut self, tx: &mut Tx, set: fn(&mut Form) -> &mut TextEdit) {
        let options = FileDialogOptions {
            title: tr!("settings_tab.choose_folder").into(),
            ..Default::default()
        };
        tx.open_folder(options, move |s: &mut State, result, _| match result {
            Ok(Some(path)) => *set(&mut s.form) = TextEdit::new(&*path.to_string_lossy()),
            Ok(None) => {}
            Err(e) => s.fail(trf!("settings_tab.could_not_choose_a_folder", e = e)),
        });
    }
}

pub fn view(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let note = |message: String| {
        text(message)
            .font(type_::LABEL)
            .color(t.text_secondary)
            .w_full()
            .wrap()
    };
    let heading = |title: &str| text(title.to_owned()).font(type_::TITLE).color(t.text);
    let folder = |key: &str,
                  edit: &TextEdit,
                  get: fn(&mut State) -> &mut TextEdit,
                  set: fn(&mut Form) -> &mut TextEdit,
                  dark_mode: bool| {
        row()
            .w_full()
            .gap(8.0)
            .child(ltr_field(edit, key, "", get, dark_mode).grow(1.0).shrink())
            .child(
                button(
                    &format!("browse-{key}"),
                    tr!("settings_tab.browse"),
                    &icons::FOLDER,
                    dark_mode,
                )
                .h(38.0)
                .on_press_tx(move |s: &mut State, tx| s.browse(tx, set)),
            )
    };

    let folders = card("folders", s.settings.dark_mode)
        .w_full()
        .child(heading(tr!("settings_tab.folders")))
        .child(labelled(
            tr!("editor.videos_folder"),
            folder(
                "download-dir",
                &s.form.download_dir,
                |s| &mut s.form.download_dir,
                |f| &mut f.download_dir,
                s.settings.dark_mode,
            ),
            s.settings.dark_mode,
        ))
        .child(labelled(
            tr!("settings_tab.created_clips"),
            folder(
                "clip-dir",
                &s.form.clip_dir,
                |s| &mut s.form.clip_dir,
                |f| &mut f.clip_dir,
                s.settings.dark_mode,
            ),
            s.settings.dark_mode,
        ));

    let mode = if s.form.exact {
        tr!("settings_tab.exact_cut_re_encodes_slower")
    } else {
        tr!("settings_tab.fast_cut_no_quality_loss")
    };

    let grid = row()
        .w_full()
        .gap(10.0)
        .child(
            labelled(
                tr!("settings_tab.interface_language"),
                dropdown::trigger(s, Menu::Language),
                s.settings.dark_mode,
            )
            .grow(1.0),
        )
        .child(
            labelled(
                tr!("settings_tab.quick_cut"),
                button("mode", mode, &icons::SCISSORS, s.settings.dark_mode)
                    .w_full()
                    .on_press(|s: &mut State| s.form.exact = !s.form.exact),
                s.settings.dark_mode,
            )
            .grow(1.0),
        )
        .child(
            labelled(
                tr!("settings_tab.appearance"),
                dropdown::trigger(s, Menu::Appearance),
                s.settings.dark_mode,
            )
            .grow(1.0),
        );

    let shortcuts = note(tr!("settings_tab.editor_shortcuts_space_play_pause").into());

    let save = primary(
        "save",
        tr!("settings_tab.save_settings"),
        &icons::SAVE,
        s.settings.dark_mode,
    )
    .w(720.0)
    .h(42.0)
    .on_press(|s: &mut State| {
        if s.apply_settings() {
            s.notify(tr!("settings_tab.settings_saved"), None, 4);
        }
    });

    // The save button sits outside the scroll area so it is always visible.
    col()
        .key("settings-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    row().w_full().justify_center().child(
                        col()
                            .w(720.0)
                            .gap(10.0)
                            .child(folders)
                            .child(grid)
                            .child(ffmpeg_info(s))
                            .child(shortcuts),
                    ),
                ),
        )
        .child(row().w_full().justify_center().child(save))
}

/// What the settings know about FFmpeg.
#[derive(Default)]
pub struct Ffmpeg {
    /// The last status check; `None` until it has finished.
    health: Option<Health>,
    checking: bool,
    /// `Some` while installing: how far it is, from 0 to 1.
    progress: Option<f32>,
    /// How the last installation ended.
    result: Option<Result<(), String>>,
}

impl Ffmpeg {
    pub fn health(&self) -> Option<&Health> {
        self.health.as_ref()
    }

    pub fn progress(&self) -> Option<f32> {
        self.progress
    }

    pub fn result(&self) -> Option<&Result<(), String>> {
        self.result.as_ref()
    }

    pub fn busy(&self) -> bool {
        self.checking || self.progress.is_some()
    }

    /// Installing is for a missing or defective FFmpeg only, as found by a finished check.
    pub fn may_install(&self) -> bool {
        !self.busy() && matches!(self.health, Some(Health::Missing | Health::Defective(_)))
    }
}

/// One cell of the install grid.
fn install_tile(system: System, enabled: bool, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    let label = trf!("settings_tab.ffmpeg_install_on", system = system.name());
    let fill = match enabled {
        true => tok::accent(0, dark_mode),
        false => t.control_off,
    };
    let color = if enabled { white() } else { t.text };
    let tile = col()
        .key(format!("ffmpeg-install-{}", system.name()))
        .role("button")
        .label(label.clone())
        .focusable(true)
        .grow(1.0)
        .h(84.0)
        .gap(8.0)
        .center()
        .radius(radius::SM)
        .fill(fill)
        .disabled(!enabled)
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(icon(&icons::SAVE, 20.0).color(color))
        .child(text(label).font(type_::LABEL).color(color));
    match enabled {
        true => tile
            .press_scale(0.97)
            .on_press(|s: &mut State| s.auto_install_ffmpeg()),
        false => tile,
    }
}

/// The status of FFmpeg, one install button for each system and the progress.
fn ffmpeg_info(s: &State) -> El {
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let note = |message: String| {
        text(message)
            .font(type_::LABEL)
            .color(t.text_secondary)
            .w_full()
            .wrap()
    };
    let state = match &s.ffmpeg.health {
        _ if s.ffmpeg.checking => tr!("settings_tab.ffmpeg_checking").to_string(),
        None => tr!("settings_tab.ffmpeg_unknown").to_string(),
        Some(Health::Installed(source)) => match source {
            Source::Cutlet => tr!("settings_tab.ffmpeg_installed"),
            Source::Included => tr!("settings_tab.ffmpeg_included"),
            Source::System => tr!("settings_tab.ffmpeg_on_system"),
            Source::Custom => tr!("settings_tab.ffmpeg_custom"),
        }
        .to_string(),
        Some(Health::Missing) => tr!("settings_tab.ffmpeg_missing").to_string(),
        Some(Health::Defective(reason)) => {
            trf!("settings_tab.ffmpeg_defective", reason = reason)
        }
    };
    let mut info = card("ffmpeg-info", dark_mode)
        .w_full()
        .child(text("FFmpeg").font(type_::TITLE).color(t.text))
        .child(note(state));
    // A grid of equal cells, one for each system.
    let mut grid = row().w_full().gap(10.0);
    for system in System::ALL {
        let enabled = system == System::current() && s.ffmpeg.may_install();
        grid = grid.child(install_tile(system, enabled, dark_mode));
    }
    info = info.child(grid);
    info = info.child(note(trf!(
        "settings_tab.ffmpeg_only_here",
        system = System::current().name()
    )));
    if let Some(progress) = s.ffmpeg.progress {
        info = info
            .child(progress_bar(progress, 688.0, dark_mode))
            .child(note(trf!(
                "settings_tab.ffmpeg_installing",
                percent = format!("{:.0}", progress * 100.0)
            )));
    }
    match &s.ffmpeg.result {
        Some(Ok(())) => info = info.child(note(tr!("settings_tab.ffmpeg_success").to_string())),
        Some(Err(e)) => info = info.child(note(trf!("settings_tab.ffmpeg_failed", e = e))),
        None => {}
    }
    let check = button(
        "ffmpeg-check",
        tr!("settings_tab.ffmpeg_check"),
        &icons::FOLDER,
        dark_mode,
    )
    .w_full()
    .h(34.0)
    .disabled(s.ffmpeg.busy())
    .on_press(|s: &mut State| s.check_ffmpeg());
    info = info.child(check);
    if s.ffmpeg.may_install() {
        info = info.child(
            button(
                "ffmpeg-pick-file",
                tr!("settings_tab.ffmpeg_pick_file"),
                &icons::FOLDER,
                dark_mode,
            )
            .w_full()
            .h(34.0)
            .on_press_tx(|s: &mut State, tx| s.install_ffmpeg(tx)),
        );
    }
    // The .deb and the macOS app keep the licence texts elsewhere than the other copies.
    let licences = jobs::installed_dir()
        .or_else(jobs::bundled_dir)
        .and_then(|dir| {
            [
                dir.join("licenses"),
                dir.join("../Resources/ffmpeg"),
                dir.join("../../share/doc/cutlet/ffmpeg"),
            ]
            .into_iter()
            .find(|path| path.is_dir())
        });
    match licences {
        Some(folder) => info.child(
            button(
                "ffmpeg-licences",
                tr!("settings_tab.ffmpeg_licences"),
                &icons::FOLDER,
                dark_mode,
            )
            .w_full()
            .h(34.0)
            .on_press(move |s: &mut State| s.open_folder(folder.clone())),
        ),
        None => info,
    }
}

impl State {
    /// Finds out, off the UI thread, whether FFmpeg is missing, complete or defective.
    pub fn check_ffmpeg(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.ffmpeg.busy() {
            return;
        }
        self.ffmpeg.checking = true;
        std::thread::spawn(move || {
            let commands = [
                ("FFMPEG", "ffmpeg"),
                ("FFPROBE", "ffprobe"),
                ("FFPLAY", "ffplay"),
            ];
            let custom = commands.iter().any(|(variable, _)| {
                // A set but empty variable counts as unset, like `tool` treats it.
                std::env::var_os(variable).is_some_and(|value| !value.is_empty())
            });
            let health = ffmpeg_setup::check(
                &settings::ffmpeg_dir(),
                jobs::bundled_dir().as_deref(),
                &commands.map(|(variable, name)| PathBuf::from(jobs::tool(variable, name))),
                custom,
            );
            handle.update(move |s, _| {
                s.ffmpeg.checking = false;
                let missing_or_bad = matches!(health, Health::Missing | Health::Defective(_));
                if missing_or_bad && !s.ffmpeg_prompt_dismissed {
                    s.ffmpeg_prompt_open = true;
                } else if !missing_or_bad {
                    s.ffmpeg_prompt_open = false;
                }
                s.ffmpeg.health = Some(health);
            });
        });
    }

    /// Automatically installs FFmpeg (bundled archive, GitHub release, or OS package manager).
    pub fn auto_install_ffmpeg(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if !self.ffmpeg.may_install() {
            return;
        }
        self.ffmpeg.progress = Some(0.0);
        self.ffmpeg.result = None;
        std::thread::spawn(move || {
            let report = handle.clone();
            let mut shown = 0.0;
            let cache = settings::cache_dir().join("ffmpeg");
            let result = ffmpeg_setup::auto_install(&settings::ffmpeg_dir(), &cache, |done| {
                if done - shown >= 0.01 {
                    shown = done;
                    report.update(move |s, _| s.ffmpeg.progress = Some(done));
                }
            });
            handle.update(move |s, _| {
                s.ffmpeg.progress = None;
                match &result {
                    Ok(()) => {
                        s.ffmpeg_prompt_open = false;
                        s.notify(tr!("settings_tab.ffmpeg_success"), None, 5);
                    }
                    Err(e) => s.fail(trf!("settings_tab.ffmpeg_failed", e = e)),
                }
                s.ffmpeg.result = Some(result);
                s.ffmpeg.health = None;
                s.check_ffmpeg();
            });
        });
    }

    /// Installs from the package in the `ffmpeg` folder; asks for the file if it isn't there.
    fn install_ffmpeg(&mut self, tx: &mut Tx) {
        if !self.ffmpeg.may_install() {
            return;
        }
        if let Some(package) = ffmpeg_setup::find_package() {
            return self.install_ffmpeg_from(package);
        }
        let options = FileDialogOptions {
            title: trf!(
                "settings_tab.ffmpeg_choose",
                package = ffmpeg_setup::package_name()
            ),
            ..Default::default()
        }
        .filter("tar.gz", &["gz"]);
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.install_ffmpeg_from(path),
            Ok(None) => {}
            Err(e) => s.fail(trf!("ffmpeg_setup.could_not_open", e = e)),
        });
    }

    fn install_ffmpeg_from(&mut self, package: PathBuf) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if !self.ffmpeg.may_install() {
            return;
        }
        self.ffmpeg.progress = Some(0.0);
        self.ffmpeg.result = None;
        std::thread::spawn(move || {
            let report = handle.clone();
            let mut shown = 0.0;
            let result = ffmpeg_setup::install(&package, &settings::ffmpeg_dir(), |done| {
                // Not one screen update for every block read.
                if done - shown >= 0.01 {
                    shown = done;
                    report.update(move |s, _| s.ffmpeg.progress = Some(done));
                }
            });
            handle.update(move |s, _| {
                s.ffmpeg.progress = None;
                match &result {
                    Ok(()) => s.notify(tr!("settings_tab.ffmpeg_success"), None, 5),
                    Err(e) => s.fail(trf!("settings_tab.ffmpeg_failed", e = e)),
                }
                s.ffmpeg.result = Some(result);
                // The buttons follow what is really on disk now.
                s.ffmpeg.health = None;
                s.check_ffmpeg();
            });
        });
    }
}

pub fn demo(s: &mut State) {
    s.tab = Tab::Settings;
}
