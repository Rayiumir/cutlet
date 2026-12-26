//! Settings tab: folders, language, cut type, appearance and shortcuts.

use std::path::{Path, PathBuf};

use rune::tok::{self, type_};
use rune::{El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, row, text};

use crate::icons;
use crate::jobs;
use crate::settings::Settings;

use super::dropdown::{self, Menu};
use super::widgets::{button, card, labelled, ltr_field, primary};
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

/// Says which FFmpeg is in use, with the licences of the bundled one.
fn ffmpeg_info(s: &State) -> El {
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let bundled = jobs::bundled_dir();
    let note = match bundled {
        Some(_) => tr!("settings_tab.ffmpeg_bundled"),
        None => tr!("settings_tab.ffmpeg_system"),
    };
    let info = col().key("ffmpeg-info").w_full().gap(6.0).child(
        text(note)
            .font(type_::LABEL)
            .color(t.text_secondary)
            .w_full()
            .wrap(),
    );
    // The .deb and the macOS app keep the licence texts elsewhere than the Windows installer.
    let licences = bundled.and_then(|dir| {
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

pub fn demo(s: &mut State) {
    s.tab = Tab::Settings;
}
