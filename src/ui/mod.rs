//! Shared state and overall layout: three tabs.

mod dropdown;
mod editor;
mod settings_tab;
mod widgets;

use rune::tok::{self, type_};
use rune::{AppHandle, Cx, El, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::i18n::{self, Lang};
use crate::icons;
use crate::settings::Settings;
use crate::ytdlp;

use self::widgets::{error_color, tab_button};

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

pub struct State {
    pub tab: Tab,
    pub status: Status,
    pub settings: Settings,
    pub editor: editor::Editor,
    pub form: settings_tab::Form,
    /// yt-dlp download percentage, while in progress.
    pub ytdlp_progress: Option<u8>,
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
            ytdlp_progress: None,
            handle,
            menu: None,
        }
    }

    pub fn started(&mut self) {
        self.refresh_library();
        if std::env::var_os("YTDLP").is_none() && ytdlp::installed().is_none() {
            self.fetch_ytdlp();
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

    /// Downloads (or updates) yt-dlp in the background.
    pub fn fetch_ytdlp(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.ytdlp_progress.is_some() {
            return;
        }
        self.ytdlp_progress = Some(0);
        std::thread::spawn(move || {
            let result = ytdlp::update(None, report_ytdlp(handle.clone()));
            handle.update(move |s, _| {
                s.ytdlp_progress = None;
                s.status = match result {
                    Ok(_) => Status::Done(tr!("app.yt_dlp_is_ready").into()),
                    Err(e) => Status::Error(e),
                };
            });
        });
    }
}

/// Sends yt-dlp's download progress to the UI.
fn report_ytdlp(handle: AppHandle<State>) -> impl FnMut(u8) {
    move |percent| {
        handle.update(move |s, _| s.ytdlp_progress = Some(percent));
    }
}

fn header(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(icon(&icons::LOGO, 32.0).color(t.text_secondary))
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
            "tab-settings",
            tr!("app.settings"),
            &icons::SETTINGS,
            Tab::Settings,
        ))
}

fn status_line(s: &State) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let (message, color) = match (&s.ytdlp_progress, &s.status) {
        (Some(percent), _) => (
            trf!("app.downloading_yt_dlp", percent = percent),
            t.text_secondary,
        ),
        (None, Status::Idle) => (String::new(), t.text_secondary),
        (None, Status::Busy(m)) => (m.clone(), t.text_secondary),
        (None, Status::Done(m)) => (m.clone(), tok::accent(0, s.settings.dark_mode)),
        (None, Status::Error(m)) => (m.clone(), error_color()),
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
        .on_drop_files(|s: &mut State, paths, _| s.dropped(paths))
        // Space always toggles play/pause in the editor, even when a button has focus.
        .on_key_preview(|s: &mut State, ev, tx| {
            let space = matches!(&ev.key, Key::Text(k) if k == " ");
            space && s.editor.is_open() && on_key(s, ev, tx)
        })
        .child(header(s))
        .child(status_line(s))
        .child(body)
        .children(dropdown::overlay(s))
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
