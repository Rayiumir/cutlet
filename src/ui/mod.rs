//! Shared state and overall layout: two tabs.

mod batch;
mod checklist_modal;
mod dropdown;
mod editor;
mod notices;
mod progress_modal;
mod settings_tab;
mod widgets;

use rune::tok::{self, type_};
use rune::{AppHandle, Cx, El, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::i18n::{self, Lang};
use crate::icons;
use crate::settings::{Appearance, Settings};

use self::widgets::{error_color, tab_button};

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Editor,
    Batch,
    Settings,
}

#[derive(Clone, PartialEq)]
pub enum Status {
    Idle,
    Busy(String),
    Error(String),
}

pub struct State {
    pub tab: Tab,
    pub status: Status,
    pub settings: Settings,
    pub editor: editor::Editor,
    pub batch: batch::Batch,
    pub checklist: Option<checklist_modal::ChecklistModal>,
    pub form: settings_tab::Form,
    /// The card in the corner, e.g. after saving a file.
    pub toast: Option<notices::Toast>,
    toast_id: u64,
    /// The "new update" pop-up
    pub update: Option<notices::Update>,
    /// `None` in headless rendering
    pub handle: Option<AppHandle<State>>,
    /// The open dropdown menu
    pub menu: Option<dropdown::Menu>,
    pub ffmpeg: settings_tab::Ffmpeg,
    pub ffmpeg_prompt_open: bool,
    pub ffmpeg_prompt_dismissed: bool,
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
            batch: batch::Batch::default(),
            checklist: None,
            toast: None,
            toast_id: 0,
            update: None,
            handle,
            menu: None,
            ffmpeg: settings_tab::Ffmpeg::default(),
            ffmpeg_prompt_open: false,
            ffmpeg_prompt_dismissed: false,
        }
    }

    /// While true, the progress pop-up covers the window.
    pub fn is_rendering(&self) -> bool {
        self.editor.is_exporting() || self.batch.is_exporting()
    }

    pub fn started(&mut self) {
        self.refresh_library();
        self.check_ffmpeg();
        self.check_for_update();
        if self.settings.appearance == Appearance::System {
            let handle = self.handle.clone();
            let last = rune::Appearance {
                dark: Some(self.settings.dark_mode),
                reduced_motion: false,
            };
            std::thread::spawn(move || {
                rune::last_appearance(Some(last), move |app| {
                    let dark = app.dark.unwrap_or(false);
                    if let Some(handle) = &handle {
                        handle.update(move |s, _| {
                            if s.settings.appearance == Appearance::System {
                                s.settings.dark_mode = dark;
                            }
                        });
                    }
                });
            });
        }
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
        if tab == Tab::Settings {
            self.check_ffmpeg();
        }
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

fn header(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let mut logo = icon(&icons::LOGO, 32.0).color(t.text_secondary);
    // macOS: shift the logo down so it clears the window's traffic-light buttons.
    if cfg!(target_os = "macos") {
        logo = logo.px(0.0).py(10.0);
    }
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(logo)
        .child(tabs(s).grow(1.0))
}

fn tabs(s: &State) -> El {
    let dark_mode = s.settings.dark_mode;
    let tab = |key: &str, label: &str, icon, which: Tab| {
        tab_button(key, label, icon, s.tab == which, dark_mode)
            .on_press(move |s: &mut State| s.switch_tab(which))
    };
    row()
        .gap(8.0)
        .justify_center()
        .child(tab(
            "tab-editor",
            tr!("app.edit_clip"),
            &icons::SCISSORS,
            Tab::Editor,
        ))
        .child(tab(
            "tab-batch",
            tr!("app.batch"),
            &icons::LAYERS,
            Tab::Batch,
        ))
        .child(tab(
            "tab-settings",
            tr!("app.settings"),
            &icons::SETTINGS,
            Tab::Settings,
        ))
}

fn status_line(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let (message, color) = match &s.status {
        Status::Idle => (String::new(), t.text_secondary),
        Status::Busy(m) => (m.clone(), t.text_secondary),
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

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let body = match s.tab {
        Tab::Editor => editor::view(s, cx.window_size()),
        Tab::Batch => batch::view(s),
        Tab::Settings => settings_tab::view(s),
    };
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(10.0)
        .fill(t.bg)
        .dir(s.settings.language.direction())
        // Dragging and dropping a video file onto the window
        .on_drop_files(|s: &mut State, paths, _| {
            if s.update.is_none()
                && s.checklist.is_none()
                && !s.ffmpeg_prompt_open
                && !s.is_rendering()
            {
                if s.tab == Tab::Batch {
                    s.add_batch_files(paths);
                } else {
                    s.dropped(paths);
                }
            }
        })
        // Space always toggles play/pause in the editor, even when a button has focus.
        .on_key_preview(|s: &mut State, ev, tx| {
            let space = matches!(&ev.key, Key::Text(k) if k == " ");
            space
                && s.update.is_none()
                && s.checklist.is_none()
                && !s.ffmpeg_prompt_open
                && !s.is_rendering()
                && s.editor.is_open()
                && on_key(s, ev, tx)
        })
        .child(header(s))
        .child(status_line(s))
        .child(body)
        .children(dropdown::overlay(s))
        .children(checklist_modal::view(s))
        .children(progress_modal::view(s))
        .children(notices::toast(s))
        .children(notices::ffmpeg_dialog(s))
        .children(notices::update_dialog(s))
}

/// Shortcuts apply only in the editor and when no field has focus.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.tab != Tab::Editor
        || s.menu.is_some()
        || s.update.is_some()
        || s.checklist.is_some()
        || s.ffmpeg_prompt_open
        || s.is_rendering()
        || tx.text_focused()
    {
        return false;
    }
    if ev.mods.cmd || ev.mods.alt {
        return false;
    }
    if let Key::Text(k) = &ev.key
        && s.timeline_key(k, ev.mods.shift)
    {
        return true;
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
    ("batch", batch::demo),
    ("settings", settings_tab::demo),
    ("watermark", |s| {
        editor::demo(s);
        editor::demo_watermark(s);
    }),
    ("editor-fa", |s| {
        persian(s);
        editor::demo(s);
    }),
    ("batch-fa", |s| {
        persian(s);
        batch::demo(s);
    }),
    ("settings-fa", |s| {
        persian(s);
        settings_tab::demo(s);
    }),
];
