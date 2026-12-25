//! Shared state and overall layout: two tabs.

mod dropdown;
mod editor;
mod settings_tab;
mod widgets;

use rune::tok::{self, type_};
use rune::{AppHandle, Cx, El, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::i18n::{self, Lang};
use crate::icons;
use crate::settings::Settings;
use crate::update::{self, UpdateInfo};

use self::widgets::{button, error_color, primary, tab_button};

use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Editor,
    Settings,
}

#[derive(Clone, PartialEq)]
pub enum Status {
    Idle,
    Busy(String),
    Done(String),
    Error(String),
}

/// A short-lived confirmation banner for file-saving actions.
pub struct Toast {
    pub message: String,
    pub shown_at: std::time::Instant,
}

pub struct State {
    pub tab: Tab,
    pub status: Status,
    pub settings: Settings,
    pub editor: editor::Editor,
    pub form: settings_tab::Form,
    /// A new update available on GitHub, not yet dismissed.
    pub update: Option<UpdateInfo>,
    /// While the update is being downloaded.
    pub update_downloading: bool,
    /// Update download percentage, while in progress.
    pub update_progress: Option<u8>,
    /// A temporary file-saving confirmation banner.
    pub toast: Option<Toast>,
    /// `None` in headless rendering
    pub handle: Option<AppHandle<State>>,
    /// The open dropdown menu
    pub menu: Option<dropdown::Menu>,
}

impl State {
    pub fn new(handle: Option<AppHandle<State>>) -> Self {
        // Headless rendering and tests don't read the user's settings.
        let settings = match handle {
            Some(_) => Settings::load(),
            None => Settings::default(),
        };
        i18n::set(settings.language);
        let editor = editor::Editor::new(&settings.watermark);
        State {
            tab: Tab::Editor,
            status: Status::Idle,
            form: settings_tab::Form::new(&settings),
            settings,
            editor,
            update: None,
            update_downloading: false,
            update_progress: None,
            toast: None,
            handle,
            menu: None,
        }
    }

    pub fn started(&mut self) {
        self.refresh_library();
        self.check_for_update();
    }

    /// Checks GitHub for a newer release in the background.
    pub fn check_for_update(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.update.is_some() || self.update_downloading {
            return;
        }
        std::thread::spawn(move || {
            let result = update::check_for_update();
            handle.update(move |s, _| {
                s.update = result;
            });
        });
    }

    /// Downloads the update and restarts the application to apply it.
    pub fn apply_update(&mut self) {
        if self.update_downloading {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(update) = self.update.clone() else {
            return;
        };
        self.update_downloading = true;
        self.update_progress = Some(0);
        std::thread::spawn(move || {
            let result = (|| -> Result<std::path::PathBuf, String> {
                let tmp =
                    std::env::temp_dir().join(format!("cutlet-update-{}", std::process::id()));
                update::download_update(&update.download_url, &tmp, |p| {
                    handle.update(move |s, _| {
                        s.update_progress = Some(p);
                    });
                })?;
                Ok(tmp)
            })();
            handle.update(move |s, _| {
                s.update_downloading = false;
                s.update_progress = None;
                match result {
                    Ok(path) => match update::apply_update(&path) {
                        Ok(()) => s.status = Status::Done(tr!("app.update_done").into()),
                        Err(e) => s.fail(trf!("app.update_failed", e = e)),
                    },
                    Err(e) => s.fail(trf!("app.update_failed", e = e)),
                }
            });
        });
    }

    /// Dismisses the update notice ("Remind me later").
    pub fn dismiss_update(&mut self) {
        self.update = None;
    }

    /// Shows a temporary file-saving confirmation banner.
    pub fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast {
            message: message.into(),
            shown_at: std::time::Instant::now(),
        });
    }

    /// Dismisses the toast banner.
    pub fn dismiss_toast(&mut self) {
        self.toast = None;
    }

    pub fn switch_tab(&mut self, tab: Tab) {
        if tab == self.tab {
            return;
        }
        if self.tab == Tab::Settings && !self.apply_settings() {
            // Invalid setting: we stay on the same tab until it is fixed.
            return;
        }
        self.pause();
        self.tab = tab;
        self.status = Status::Idle;
        if tab == Tab::Editor {
            self.refresh_library();
        }
    }

    /// A language change is applied and saved immediately.
    pub fn set_language(&mut self, language: Lang) {
        self.settings.language = language;
        i18n::set(language);
        self.status = Status::Idle;
        self.save_settings();
    }

    pub fn fail(&mut self, error: impl Into<String>) {
        self.status = Status::Error(error.into());
    }
}

fn tabs(s: &State) -> El {
    let tab = |key: &str, label: &str, icon, which: Tab| {
        tab_button(key, label, icon, s.tab == which)
            .on_press(move |s: &mut State| s.switch_tab(which))
    };
    row()
        .w_full()
        .gap(8.0)
        .justify_center()
        .child(tab(
            "tab-editor",
            tr!("app.edit_clip"),
            &icons::SCISSORS,
            Tab::Editor,
        ))
        .child(tab(
            "tab-settings",
            tr!("app.settings"),
            &icons::SETTINGS,
            Tab::Settings,
        ))
}

fn status_line(s: &State) -> El {
    let t = tok::theme(true);
    let (message, color) = match &s.status {
        Status::Idle => (String::new(), t.text_secondary),
        Status::Busy(m) => (m.clone(), t.text_secondary),
        Status::Done(m) => (m.clone(), tok::accent(0, true)),
        Status::Error(m) => (m.clone(), error_color()),
    };
    el().w_full().min_h(18.0).child(
        text(message)
            .key("status")
            .font(type_::LABEL)
            .color(color)
            .w_full()
            .wrap(),
    )
}

/// A short-lived confirmation banner for file-saving actions (clip saved, download complete).
fn toast(s: &State) -> Option<El> {
    let toast = s.toast.as_ref()?;
    let elapsed = toast.shown_at.elapsed();
    if elapsed > Duration::from_secs(6) {
        return None;
    }
    let t = tok::theme(true);
    Some(
        el().key("toast")
            .w_full()
            .h(34.0)
            .radius(tok::radius::SM)
            .fill(tok::accent(0, true).alpha(0.15))
            .padding(10.0)
            .gap(8.0)
            .center_y()
            .child(icon(&icons::CHECK, 16.0).color(tok::accent(0, true)))
            .child(
                text(toast.message.clone())
                    .font(type_::BODY)
                    .color(t.text)
                    .w_full()
                    .wrap(),
            )
            .child(
                button("toast-dismiss", tr!("toast.dismiss"), &icons::CANCEL)
                    .px(6.0)
                    .on_press(|s: &mut State| s.dismiss_toast()),
            ),
    )
}
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let body = match s.tab {
        Tab::Editor => editor::view(s, cx.window_size()),
        Tab::Settings => settings_tab::view(s),
    };
    let mut root = col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(10.0)
        .fill(t.bg)
        .dir(s.settings.language.direction())
        // Dragging and dropping a video file onto the window
        .on_drop_files(|s: &mut State, paths, _| s.dropped(paths))
        // Space always toggles play/pause in the editor, even when a button has focus.
        .on_key_preview(|s: &mut State, ev, tx| {
            let space = matches!(&ev.key, Key::Text(k) if k == " ");
            space && s.editor.is_open() && on_key(s, ev, tx)
        })
        .child(tabs(s))
        .child(status_line(s));
    if let Some(toast) = toast(s) {
        root = root.child(toast);
    }
    root.child(body)
        .children(dropdown::overlay(s))
        .children(update_dialog(s))
}

fn update_dialog(s: &State) -> Option<El> {
    let update = s.update.as_ref()?;
    let t = tok::theme(true);
    let down = s.update_downloading;
    let title = if down {
        trf!(
            "app.update_downloading",
            percent = s.update_progress.unwrap_or(0)
        )
    } else {
        trf!("app.update_available", version = &update.version)
    };
    let body = if down {
        tr!("app.update_downloading_body").to_owned()
    } else {
        trf!("app.update_body", version = &update.version)
    };
    Some(
        el().key("update-dialog")
            .modal(true, |s: &mut State| s.dismiss_update())
            .dir(s.settings.language.direction())
            .w(520.0)
            .padding(20.0)
            .gap(14.0)
            .radius(tok::radius::SM)
            .fill(t.card)
            .child(
                text(tr!("app.update_title"))
                    .font(type_::TITLE)
                    .color(t.text),
            )
            .child(text(title).font(type_::BODY).color(t.text).w_full().wrap())
            .child(
                text(body)
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .w_full()
                    .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .justify_end()
                    .child(
                        button(
                            "update-remind-later",
                            tr!("app.update_remind_later"),
                            &icons::CANCEL,
                        )
                        .on_press(|s: &mut State| s.dismiss_update()),
                    )
                    .child(
                        if down {
                            button(
                                "update-downloading",
                                tr!("app.update_downloading_btn"),
                                &icons::CANCEL,
                            )
                        } else {
                            primary("update-install", tr!("app.update_btn"), &icons::ADD)
                        }
                        .on_press(|s: &mut State| s.apply_update()),
                    ),
            ),
    )
}

/// Shortcuts apply only in the editor and when no field has focus.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.tab != Tab::Editor || s.menu.is_some() || tx.text_focused() {
        return false;
    }
    if ev.mods.cmd || ev.mods.alt {
        return false;
    }
    let jump = if ev.mods.shift { 30.0 } else { 5.0 };
    match &ev.key {
        Key::Text(k) if k.eq_ignore_ascii_case("i") || k == "ه" => s.mark_start(),
        Key::Text(k) if k.eq_ignore_ascii_case("o") || k == "خ" => s.mark_end(),
        Key::Text(k) if k == " " => s.toggle_play(),
        Key::Left => s.step(-jump),
        Key::Right => s.step(jump),
        _ => return false,
    }
    true
}

type Scene = fn(&mut State);

/// Scenes don't change the user's settings on disk.
fn persian_lang() -> Lang {
    Lang::from_tag("fa").unwrap_or_default()
}

fn persian(s: &mut State) {
    s.settings.language = persian_lang();
    i18n::set(persian_lang());
}

pub const SCENES: &[(&str, Scene)] = &[
    ("editor", editor::demo),
    ("settings", settings_tab::demo),
    ("watermark", |s| {
        editor::demo(s);
        editor::demo_watermark(s);
    }),
    ("editor-fa", |s| {
        persian(s);
        editor::demo(s);
    }),
    ("settings-fa", |s| {
        persian(s);
        settings_tab::demo(s);
    }),
];
