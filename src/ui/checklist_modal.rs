//! Pre-export preview & checklist modal, shared by single-clip and batch export.

use rune::tok::{self, radius, type_};
use rune::{Color, Direction, El, ScrollSpec, col, el, icon, row, text};

use crate::checklist::{CheckLevel, Checklist, format_bytes};
use crate::icons;
use crate::logic::fmt_time;

use super::State;
use super::widgets::{button, error_color, icon_button, primary};

const DIALOG_W: f32 = 520.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChecklistOrigin {
    Editor,
    Batch,
}

pub struct ChecklistModal {
    pub origin: ChecklistOrigin,
    pub checklist: Checklist,
    pub settings_summary: String,
    pub output_dir: String,
}

fn warning_color() -> Color {
    rune::oklch(0.75, 0.16, 70.0)
}

impl State {
    pub fn close_checklist(&mut self) {
        self.checklist = None;
    }

    pub fn confirm_checklist(&mut self) {
        let Some(modal) = self.checklist.take() else {
            return;
        };
        if modal.checklist.has_errors() {
            self.checklist = Some(modal);
            return;
        }
        match modal.origin {
            ChecklistOrigin::Editor => self.start_editor_export(),
            ChecklistOrigin::Batch => self.start_batch_export(),
        }
    }
}

fn metric_tile(label: &str, value: String, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    col()
        .grow(1.0)
        .gap(2.0)
        .padding(10.0)
        .radius(radius::SM)
        .fill(t.control_off)
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            text(value)
                .font(tok::TextStyle::new(14.0, 600.0))
                .color(t.text)
                .dir(Direction::Ltr),
        )
}

pub fn view(s: &State) -> Option<El> {
    let modal = s.checklist.as_ref()?;
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let accent = tok::accent(0, dark_mode);
    let c = &modal.checklist;

    let metrics = row()
        .w_full()
        .gap(8.0)
        .child(metric_tile(
            tr!("checklist.metric_videos"),
            c.item_count.to_string(),
            dark_mode,
        ))
        .child(metric_tile(
            tr!("checklist.metric_duration"),
            fmt_time(c.total_duration),
            dark_mode,
        ))
        .child(metric_tile(
            tr!("checklist.metric_est_size"),
            format!("~{}", format_bytes(c.estimated_bytes)),
            dark_mode,
        ))
        .child(metric_tile(
            tr!("checklist.metric_free_space"),
            c.free_bytes.map_or_else(|| "?".into(), format_bytes),
            dark_mode,
        ));

    let mut checks_col = col().w_full().gap(6.0);
    for item in &c.checks {
        let (glyph, color) = match item.level {
            CheckLevel::Ok => (&icons::CHECK, accent),
            CheckLevel::Warning => (&icons::ALERT, warning_color()),
            CheckLevel::Error => (&icons::CANCEL, error_color()),
        };
        checks_col = checks_col.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(icon(glyph, 16.0).color(color))
                .child(
                    text(item.message.clone())
                        .font(type_::LABEL)
                        .color(if item.level == CheckLevel::Ok {
                            t.text
                        } else {
                            color
                        })
                        .grow(1.0)
                        .shrink()
                        .wrap(),
                ),
        );
    }

    let mut files_col = col().w_full().gap(4.0);
    for item in &c.items {
        let badge = if item.missing_source {
            Some((tr!("checklist.badge_missing"), error_color()))
        } else if item.duplicate_in_batch {
            Some((tr!("checklist.badge_duplicate"), warning_color()))
        } else if item.exists_on_disk {
            Some((tr!("checklist.badge_exists"), warning_color()))
        } else {
            None
        };
        let mut line = row()
            .w_full()
            .gap(8.0)
            .px(8.0)
            .py(6.0)
            .radius(radius::SM)
            .fill(t.control_off)
            .center_y()
            .child(icon(&icons::FILM, 14.0).color(t.text_secondary))
            .child(
                text(item.output_name.clone())
                    .font(type_::LABEL)
                    .color(t.text)
                    .grow(1.0)
                    .shrink()
                    .truncate()
                    .dir(Direction::Auto),
            );
        if let Some((label, color)) = badge {
            line = line.child(text(label.to_owned()).font(type_::LABEL).color(color));
        }
        files_col = files_col.child(line);
    }

    let has_errors = c.has_errors();
    let start_btn = if has_errors {
        button(
            "checklist-start",
            tr!("checklist.fix_errors"),
            &icons::ALERT,
            dark_mode,
        )
        .grow(1.0)
    } else {
        primary(
            "checklist-start",
            tr!("checklist.start_export"),
            &icons::SCISSORS,
            dark_mode,
        )
        .grow(1.0)
        .on_press(State::confirm_checklist)
    };

    let dialog = col()
        .key("checklist-dialog")
        .role("dialog")
        .w(DIALOG_W)
        .max_h(640.0)
        .padding(20.0)
        .gap(12.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(1.0, t.separator)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(tr!("checklist.title"))
                        .font(tok::TextStyle::new(20.0, 600.0))
                        .color(t.text)
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    icon_button(
                        "checklist-close",
                        tr!("update.close"),
                        &icons::CANCEL,
                        dark_mode,
                    )
                    .on_press(State::close_checklist),
                ),
        )
        .child(metrics)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(trf!(
                        "checklist.required_space",
                        required = format_bytes(c.required_bytes)
                    ))
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                )
                .child(
                    text(modal.settings_summary.clone())
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(modal.output_dir.clone())
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .w_full()
                        .truncate()
                        .dir(Direction::Ltr),
                ),
        )
        .child(checks_col)
        .child(
            col()
                .w_full()
                .max_h(160.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(files_col),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    button(
                        "checklist-back",
                        tr!("checklist.back"),
                        &icons::CANCEL,
                        dark_mode,
                    )
                    .grow(1.0)
                    .on_press(State::close_checklist),
                )
                .child(start_btn),
        );

    Some(
        el().key("checklist-scrim")
            .dir(s.settings.language.direction())
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .fill(rune::oklch(0.0, 0.0, 0.0).alpha(0.6))
            .modal_trap()
            .child(dialog),
    )
}
