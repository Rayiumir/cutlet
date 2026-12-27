//! The "file saved" card in the corner and the "new update" pop-up.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::tok::{self, radius, type_};
use rune::{Direction, El, col, el, icon, row, text};

use crate::ffmpeg_setup::{Health, System};
use crate::icons;
use crate::settings::{cache_dir, now};
use crate::update::{self, Install, Release};

use super::State;
use super::widgets::{button, error_color, icon_button, primary, progress_bar};

/// "Remind me later" hides the pop-up for a day.
const REMIND_SECONDS: u64 = 24 * 60 * 60;
const TOAST_W: f32 = 380.0;
const DIALOG_W: f32 = 420.0;

pub struct Toast {
    title: String,
    /// `Some` for a saved file.
    file: Option<PathBuf>,
}

pub struct Update {
    release: Release,
    phase: Phase,
}

enum Phase {
    Offer,
    Downloading(u8),
    Installing,
    Failed(String),
}

fn update_dir() -> PathBuf {
    cache_dir().join("update")
}

impl State {
    /// Shows a card for `seconds`; a saved file stays longer so it can be opened.
    pub fn notify(&mut self, title: impl Into<String>, file: Option<PathBuf>, seconds: u64) {
        self.toast = Some(Toast {
            title: title.into(),
            file,
        });
        self.toast_id += 1;
        let id = self.toast_id;
        let Some(handle) = self.handle.clone() else {
            return;
        };
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(seconds));
            handle.update(move |s, _| {
                if s.toast_id == id {
                    s.toast = None;
                }
            });
        });
    }

    /// Asks GitHub for a newer version. Being offline is not worth an error message.
    pub fn check_for_update(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if now() < self.settings.remind_after {
            return;
        }
        std::thread::spawn(move || {
            update::clean_up(&update_dir());
            if let Ok(Some(release)) = update::check() {
                handle.update(move |s, _| {
                    s.update = Some(Update {
                        release,
                        phase: Phase::Offer,
                    });
                });
            }
        });
    }

    fn remind_later(&mut self) {
        self.update = None;
        self.settings.remind_after = now() + REMIND_SECONDS;
        self.save_settings();
    }

    fn start_update(&mut self) {
        let busy = self.editor.is_exporting() || self.batch.is_exporting();
        let (Some(update), Some(handle)) = (&mut self.update, self.handle.clone()) else {
            return;
        };
        if busy {
            update.phase = Phase::Failed(tr!("update.finish_the_clip_first").into());
            return;
        }
        let kind = update::install_kind();
        if kind == Install::Manual {
            self.update = None;
            return self.open_path(Path::new(update::RELEASES_PAGE));
        }
        update.phase = Phase::Downloading(0);
        let release = update.release.clone();
        self.save_settings();
        std::thread::spawn(move || {
            let progress = handle.clone();
            let result = update::download(&release, &update_dir(), move |percent| {
                progress.update(move |s, _| s.set_phase(Phase::Downloading(percent)));
            })
            .and_then(|file| {
                handle.update(|s, _| s.set_phase(Phase::Installing));
                update::install(&file, kind)
            })
            .and_then(|program| {
                std::process::Command::new(program)
                    .spawn()
                    .map_err(|e| trf!("update.restart_by_hand", e = e))
            });
            handle.update(move |s, tx| match result {
                Ok(_) => tx.quit(),
                Err(e) => s.set_phase(Phase::Failed(e)),
            });
        });
    }

    fn set_phase(&mut self, phase: Phase) {
        if let Some(update) = &mut self.update {
            update.phase = phase;
        }
    }
}

pub fn toast(s: &State) -> Option<El> {
    let toast = s.toast.as_ref()?;
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let accent = tok::accent(0, dark_mode);
    let mut card = col()
        .key("toast")
        .dir(s.settings.language.direction())
        .pin(None, None, Some(16.0), Some(16.0))
        .w(TOAST_W)
        .padding(14.0)
        .gap(10.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(1.0, accent)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(icon(&icons::CHECK, 22.0).color(accent))
                .child(
                    text(toast.title.clone())
                        .font(type_::TITLE)
                        .color(t.text)
                        .grow(1.0)
                        .shrink()
                        .wrap(),
                )
                .child(
                    icon_button(
                        "toast-close",
                        tr!("update.close"),
                        &icons::CANCEL,
                        dark_mode,
                    )
                    .on_press(|s: &mut State| s.toast = None),
                ),
        );
    if let Some(file) = &toast.file {
        let part = |p: Option<&std::ffi::OsStr>| {
            p.map_or(String::new(), |p| p.to_string_lossy().into_owned())
        };
        let folder = file.parent().map_or(PathBuf::new(), Path::to_path_buf);
        let file = file.clone();
        card = card
            .child(
                text(part(file.file_name()))
                    .font(type_::BODY)
                    .color(t.text)
                    .w_full()
                    .truncate()
                    .dir(Direction::Auto),
            )
            .child(
                text(folder.display().to_string())
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .w_full()
                    .truncate()
                    .dir(Direction::Ltr),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        primary("toast-play", tr!("update.play"), &icons::PLAY, dark_mode)
                            .grow(1.0)
                            .on_press(move |s: &mut State| s.open_path(&file)),
                    )
                    .child(
                        button(
                            "toast-folder",
                            tr!("update.open_folder"),
                            &icons::FOLDER,
                            dark_mode,
                        )
                        .grow(1.0)
                        .on_press(move |s: &mut State| s.open_path(&folder)),
                    ),
            );
    }
    Some(card)
}

pub fn update_dialog(s: &State) -> Option<El> {
    let update = s.update.as_ref()?;
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let note =
        |message: String, color| text(message).font(type_::BODY).color(color).w_full().wrap();
    let mut dialog = col()
        .key("update-dialog")
        .role("dialog")
        .w(DIALOG_W)
        .padding(22.0)
        .gap(14.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(1.0, t.separator)
        .child(
            text(tr!("update.new_update"))
                .font(tok::TextStyle::new(22.0, 600.0))
                .color(t.text),
        )
        .child(note(
            match update::install_kind() {
                Install::Manual => trf!(
                    "update.version_is_on_the_releases_page",
                    version = update.release.version
                ),
                _ => trf!("update.version_is_ready", version = update.release.version),
            },
            t.text_secondary,
        ));
    dialog = match &update.phase {
        Phase::Downloading(percent) => dialog
            .child(note(trf!("update.downloading", percent = percent), t.text))
            .child(progress_bar(
                f32::from(*percent) / 100.0,
                DIALOG_W - 44.0,
                dark_mode,
            )),
        Phase::Installing => dialog.child(note(tr!("update.installing").into(), t.text)),
        phase => {
            if let Phase::Failed(error) = phase {
                dialog = dialog.child(note(error.clone(), error_color()));
            }
            dialog.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        primary(
                            "update-now",
                            tr!("update.update"),
                            &icons::REFRESH,
                            dark_mode,
                        )
                        .grow(1.0)
                        .on_press(State::start_update),
                    )
                    .child(
                        button(
                            "update-later",
                            tr!("update.remind_me_later"),
                            &icons::CANCEL,
                            dark_mode,
                        )
                        .grow(1.0)
                        .on_press(State::remind_later),
                    ),
            )
        }
    };
    Some(
        el().key("update-scrim")
            .dir(s.settings.language.direction())
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .fill(rune::oklch(0.0, 0.0, 0.0).alpha(0.6))
            // The pop-up is closed only by its own buttons.
            .modal_trap()
            .child(dialog),
    )
}

pub fn ffmpeg_dialog(s: &State) -> Option<El> {
    if !s.ffmpeg_prompt_open || s.update.is_some() {
        return None;
    }
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let note =
        |message: String, color| text(message).font(type_::BODY).color(color).w_full().wrap();
    let (title, message) = match s.ffmpeg.health() {
        Some(Health::Defective(reason)) => (
            tr!("ffmpeg_prompt.defective_title").to_owned(),
            trf!(
                "ffmpeg_prompt.defective_body",
                system = System::current().name(),
                reason = reason
            ),
        ),
        _ => (
            tr!("ffmpeg_prompt.missing_title").to_owned(),
            trf!(
                "ffmpeg_prompt.missing_body",
                system = System::current().name()
            ),
        ),
    };
    let mut dialog = col()
        .key("ffmpeg-dialog")
        .role("dialog")
        .w(DIALOG_W)
        .padding(22.0)
        .gap(14.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(1.0, t.separator)
        .child(
            text(title)
                .font(tok::TextStyle::new(22.0, 600.0))
                .color(t.text),
        )
        .child(note(message, t.text_secondary));

    if let Some(progress) = s.ffmpeg.progress() {
        dialog = dialog
            .child(note(
                trf!(
                    "settings_tab.ffmpeg_installing",
                    percent = format!("{:.0}", progress * 100.0)
                ),
                t.text,
            ))
            .child(progress_bar(progress, DIALOG_W - 44.0, dark_mode));
    } else {
        if let Some(Err(error)) = s.ffmpeg.result() {
            dialog = dialog.child(note(
                trf!("settings_tab.ffmpeg_failed", e = error),
                error_color(),
            ));
        }
        dialog = dialog
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        primary(
                            "ffmpeg-prompt-install",
                            tr!("ffmpeg_prompt.install_now"),
                            &icons::SAVE,
                            dark_mode,
                        )
                        .grow(1.0)
                        .disabled(!s.ffmpeg.may_install())
                        .on_press(State::auto_install_ffmpeg),
                    )
                    .child(
                        button(
                            "ffmpeg-prompt-later",
                            tr!("ffmpeg_prompt.later"),
                            &icons::CANCEL,
                            dark_mode,
                        )
                        .grow(1.0)
                        .on_press(|s: &mut State| {
                            s.ffmpeg_prompt_open = false;
                            s.ffmpeg_prompt_dismissed = true;
                        }),
                    ),
            )
            .child(
                button(
                    "ffmpeg-prompt-settings",
                    tr!("ffmpeg_prompt.open_settings"),
                    &icons::SETTINGS,
                    dark_mode,
                )
                .w_full()
                .on_press(|s: &mut State| {
                    s.ffmpeg_prompt_open = false;
                    s.ffmpeg_prompt_dismissed = true;
                    s.switch_tab(super::Tab::Settings);
                }),
            );
    }

    Some(
        el().key("ffmpeg-scrim")
            .dir(s.settings.language.direction())
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .fill(rune::oklch(0.0, 0.0, 0.0).alpha(0.6))
            .modal_trap()
            .child(dialog),
    )
}
