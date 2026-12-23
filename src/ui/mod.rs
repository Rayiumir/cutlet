//! Shared state and overall layout: three tabs.

mod download;
mod dropdown;
mod editor;
mod settings_tab;
mod widgets;

use rune::tok::{self, type_};
use rune::{AppHandle, Cx, El, Key, KeyEvent, Tx, col, el, row, text};

use crate::i18n::{self, Lang};
use crate::icons;
use crate::logic::parse_proxy;
use crate::settings::Settings;
use crate::ytdlp;

use self::widgets::{error_color, tab_button};

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Editor,
    Download,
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
    pub download: download::Download,
    pub editor: editor::Editor,
    #[expect(dead_code)]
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
            download: download::Download::default(),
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
    #[expect(dead_code)]
    pub fn set_language(&mut self, language: Lang) {
        self.settings.language = language;
        i18n::set(language);
        self.status = Status::Idle;
        self.save_settings();
    }

    pub fn fail(&mut self, error: impl Into<String>) {
        self.status = Status::Error(error.into());
    }

    /// A valid proxy (or none). If it is wrong, an error is shown and `None` is returned.
    pub fn checked_proxy(&mut self) -> Option<Option<String>> {
        match parse_proxy(&self.settings.proxy) {
            Ok(proxy) => Some(proxy),
            Err(e) => {
                self.fail(e);
                None
            }
        }
    }

    /// Downloads (or updates) yt-dlp in the background.
    pub fn fetch_ytdlp(&mut self) {
        let (Some(proxy), Some(handle)) = (self.checked_proxy(), self.handle.clone()) else {
            return;
        };
        if self.ytdlp_progress.is_some() {
            return;
        }
        self.ytdlp_progress = Some(0);
        std::thread::spawn(move || {
            let result = ytdlp::update(proxy.as_deref(), report_ytdlp(handle.clone()));
            handle.update(move |s, _| {
                s.ytdlp_progress = None;
                s.status = match &result {
                    Ok(_) => Status::Done(tr!("app.yt_dlp_is_ready").into()),
                    Err(e) => Status::Error(e.clone()),
                }
            });
        });
    }

    pub fn refresh_library(&mut self) {}
    pub fn apply_settings(&mut self) -> bool {
        true
    }
    pub fn pause(&mut self) {}
    pub fn save_settings(&mut self) {}
    pub fn dropped(&mut self, _paths: Vec<std::path::PathBuf>) {}
    pub fn mark_start(&mut self) {}
    pub fn mark_end(&mut self) {}
    pub fn toggle_play(&mut self) {}
    pub fn step(&mut self, _seconds: f64) {}
    pub fn open_folder(&mut self, _dir: std::path::PathBuf) {}
}

/// Sends yt-dlp's download progress to the UI.
fn report_ytdlp(handle: AppHandle<State>) -> impl FnMut(u8) {
    move |percent| {
        handle.update(move |s, _| s.ytdlp_progress = Some(percent));
    }
}

/// Downloads yt-dlp (if it is missing) and then runs the job.
fn with_ytdlp<T>(
    handle: &AppHandle<State>,
    proxy: Option<&str>,
    work: impl FnOnce(&std::path::Path) -> Result<T, String>,
) -> Result<T, String> {
    let bin = ytdlp::ensure(proxy, report_ytdlp(handle.clone()));
    handle.update(|s, _| s.ytdlp_progress = None);
    work(&bin?)
}

fn tabs(s: &State) -> El<State> {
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
            "tab-download",
            tr!("app.download_video"),
            &icons::DOWNLOAD,
            Tab::Download,
        ))
        .child(tab(
            "tab-settings",
            tr!("app.settings"),
            &icons::SETTINGS,
            Tab::Settings,
        ))
}

fn status_line(s: &State) -> El<State> {
    let t = tok::theme(true);
    let (message, color) = match (&s.ytdlp_progress, &s.status) {
        (Some(percent), _) => (
            trf!("app.downloading_yt_dlp", percent = percent),
            t.text_secondary,
        ),
        (None, Status::Idle) => (String::new(), t.text_secondary),
        (None, Status::Busy(m)) => (m.clone(), t.text_secondary),
        (None, Status::Done(m)) => (m.clone(), tok::accent(0, true)),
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

pub fn view(s: &State, cx: &mut Cx<State>) -> El<State> {
    let t = tok::theme(true);
    let body = match s.tab {
        Tab::Editor => editor::view(s, cx.window_size()),
        Tab::Download => download::view(s),
        Tab::Settings => settings_tab::view(s),
    };
    col()
        .w_full()
        .h_full()
        .padding(16.0)
        .gap(10.0)
        .fill(t.bg)
        .dir(if s.settings.language.direction() == i18n::Direction::Rtl {
            rune::Direction::Rtl
        } else {
            rune::Direction::Ltr
        })
        // Dragging and dropping a video file onto the window
        .on_drop_files(|s: &mut State, paths, _| s.dropped(paths))
        // Space always toggles play/pause in the editor, even when a button has focus.
        .on_key_preview(|s: &mut State, ev, tx| {
            let space = matches!(&ev.key, Key::Text(k) if k == " ");
            space && s.editor.is_open() && on_key(s, ev, tx)
        })
        .child(tabs(s))
        .child(status_line(s))
        .child(body)
        .children(Some(dropdown::overlay(s)))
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

/// Sample scenes for headless rendering: `--snap out.png --scene download`
pub const SCENES: &[(&str, Scene)] = &[
    ("download", download::demo),
    ("editor", editor::demo),
    ("settings", settings_tab::demo),
    ("download-fa", |s| {
        persian(s);
        download::demo(s);
    }),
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
