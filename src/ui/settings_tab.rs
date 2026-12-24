//! Settings tab: proxy, folders, cut type, yt-dlp and shortcuts.

use std::path::PathBuf;

use rune::tok::{self, type_};
use rune::{El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, row, text};

use crate::icons;
use crate::logic::parse_proxy;
use crate::settings::Settings;
use crate::ytdlp;

use super::dropdown::{self, Menu};
use super::widgets::{button, card, labelled, ltr_field, primary};
use super::{State, Status, Tab};

/// The fields' text before saving
pub struct Form {
    pub proxy: TextEdit,
    download_dir: TextEdit,
    clip_dir: TextEdit,
    exact: bool,
}

impl Form {
    pub fn new(settings: &Settings) -> Self {
        Form {
            proxy: TextEdit::new(settings.proxy.as_str()),
            download_dir: TextEdit::new(&*settings.download_dir.to_string_lossy()),
            clip_dir: TextEdit::new(&*settings.clip_dir.to_string_lossy()),
            exact: settings.exact,
        }
    }

    /// Language and watermark are not in the form and come from `current`.
    fn settings(&self, current: &Settings) -> Result<Settings, &'static str> {
        parse_proxy(&self.proxy.text)?;
        let dir = |edit: &TextEdit| {
            Some(PathBuf::from(edit.text.trim()))
                .filter(|p| p.is_absolute())
                .ok_or(tr!("settings_tab.the_folder_path_must_be"))
        };
        Ok(Settings {
            proxy: self.proxy.text.trim().to_owned(),
            download_dir: dir(&self.download_dir)?,
            clip_dir: dir(&self.clip_dir)?,
            exact: self.exact,
            language: current.language,
            watermark: current.watermark.clone(),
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
        let opener = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let result = std::fs::create_dir_all(&dir)
            .and_then(|()| std::process::Command::new(opener).arg(&dir).spawn());
        match result {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(e) => self.fail(trf!("settings_tab.could_not_open_the_folder", e = e)),
        }
    }

    fn browse(&mut self, tx: &mut Tx<State>, set: fn(&mut Form) -> &mut TextEdit) {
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

pub fn view(s: &State) -> El<State> {
    let t = tok::theme(true);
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
                  set: fn(&mut Form) -> &mut TextEdit| {
        row()
            .w_full()
            .gap(8.0)
            .child(ltr_field(edit, key, "", get).grow(1.0).shrink())
            .child(
                button(
                    &format!("browse-{key}"),
                    tr!("settings_tab.browse"),
                    &icons::FOLDER,
                )
                .h(38.0)
                .on_press_tx(move |s: &mut State, tx| s.browse(tx, set)),
            )
    };

    let languages = card("language")
        .w_full()
        .child(heading("Language / زبان"))
        .child(dropdown::trigger(s, Menu::Language));

    let network = card("network")
        .w_full()
        .child(heading(tr!("settings_tab.network")))
        .child(labelled(
            tr!("settings_tab.http_proxy_empty_system_setting"),
            ltr_field(&s.form.proxy, "proxy", "http://127.0.0.1:2080", |s| {
                &mut s.form.proxy
            }),
        ));

    let folders = card("folders")
        .w_full()
        .child(heading(tr!("settings_tab.folders")))
        .child(labelled(
            tr!("editor.downloaded_videos"),
            folder(
                "download-dir",
                &s.form.download_dir,
                |s| &mut s.form.download_dir,
                |f| &mut f.download_dir,
            ),
        ))
        .child(labelled(
            tr!("settings_tab.created_clips"),
            folder(
                "clip-dir",
                &s.form.clip_dir,
                |s| &mut s.form.clip_dir,
                |f| &mut f.clip_dir,
            ),
        ));

    let mode = if s.form.exact {
        tr!("settings_tab.exact_cut_re_encodes_slower")
    } else {
        tr!("settings_tab.fast_cut_no_quality_loss")
    };
    let ytdlp_state = match ytdlp::installed() {
        Some(path) => format!("yt-dlp: \u{2066}{}\u{2069}", path.display()),
        None => tr!("settings_tab.yt_dlp_has_not_been").into(),
    };
    let tools = card("tools")
        .w_full()
        .child(heading(tr!("settings_tab.cutting_and_tools")))
        .child(
            button("mode", mode, &icons::SCISSORS)
                .w_full()
                .on_press(|s: &mut State| s.form.exact = !s.form.exact),
        )
        .child(
            button(
                "ytdlp",
                tr!("settings_tab.download_update_yt_dlp"),
                &icons::REFRESH,
            )
            .w_full()
            .on_press(|s: &mut State| {
                // A newly entered proxy should be applied here as well.
                if s.apply_settings() {
                    s.fetch_ytdlp();
                }
            }),
        )
        .child(note(ytdlp_state))
        .child(note(
            tr!("settings_tab.editor_shortcuts_space_play_pause").into(),
        ));

    let save = primary("save", tr!("settings_tab.save_settings"), &icons::SAVE)
        .w(720.0)
        .h(42.0)
        .on_press(|s: &mut State| {
            if s.apply_settings() {
                s.status = Status::Done(tr!("settings_tab.settings_saved").into());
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
                            .child(languages)
                            .child(network)
                            .child(folders)
                            .child(tools),
                    ),
                ),
        )
        .child(row().w_full().justify_center().child(save))
}

pub fn demo(s: &mut State) {
    s.tab = Tab::Settings;
    s.form.proxy = TextEdit::new("http://127.0.0.1:2080");
}
