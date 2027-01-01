//! The pop-up shown while videos are rendered: a checklist, a progress bar and Cancel.

use std::sync::atomic::Ordering;

use rune::tok::{self, radius, type_};
use rune::{Direction, El, ScrollSpec, col, el, icon, row, text};

use crate::icons;
use crate::logic::fmt_time;

use super::State;
use super::batch::ItemStatus;
use super::widgets::{button, error_color, progress_bar};

const DIALOG_W: f32 = 460.0;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Waiting,
    Active,
    Done,
    Failed,
}

/// Each step's text and state, from the progress and the progress at which it ends.
fn states(steps: &[(String, f32)], progress: f32) -> Vec<(String, Step)> {
    let mut active_found = false;
    steps
        .iter()
        .map(|(label, end)| {
            // Preparing ends (at 0) as soon as the first progress report arrives.
            let done = progress > 0.0 && progress >= *end;
            let state = if done {
                Step::Done
            } else if !std::mem::replace(&mut active_found, true) {
                Step::Active
            } else {
                Step::Waiting
            };
            (label.clone(), state)
        })
        .collect()
}

fn cancel(s: &mut State) {
    if let Some(export) = s.editor.export() {
        export.cancel.store(true, Ordering::Relaxed);
    }
    if let Some(run) = &s.batch.run {
        run.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn view(s: &State) -> Option<El> {
    let (steps, progress, started) = if let Some(export) = s.editor.export() {
        (
            states(&export.steps, export.progress),
            export.progress,
            export.started,
        )
    } else {
        let run = s.batch.run.as_ref()?;
        // In a batch every file is one line of the checklist.
        let steps = s
            .batch
            .items
            .iter()
            .map(|item| {
                let state = match item.status {
                    ItemStatus::Running(_) => Step::Active,
                    ItemStatus::Done(_) => Step::Done,
                    ItemStatus::Failed(_) => Step::Failed,
                    ItemStatus::Probing | ItemStatus::Ready => Step::Waiting,
                };
                (item.title.clone(), state)
            })
            .collect();
        (steps, run.overall, run.started)
    };
    let dark_mode = s.settings.dark_mode;
    let t = tok::theme(dark_mode);
    let accent = tok::accent(0, dark_mode);

    let mut list = col().w_full().gap(8.0);
    for (label, state) in steps {
        let (mark, color) = match state {
            Step::Done => (icon(&icons::CHECK, 16.0).color(accent), t.text),
            Step::Active => (icon(&icons::PLAY, 16.0).color(accent), t.text),
            Step::Failed => (
                icon(&icons::CANCEL, 16.0).color(error_color()),
                error_color(),
            ),
            Step::Waiting => (el().size(16.0, 16.0), t.text_secondary),
        };
        list = list.child(
            row().w_full().gap(8.0).center_y().child(mark).child(
                text(label)
                    .font(type_::LABEL)
                    .color(color)
                    .grow(1.0)
                    .shrink()
                    .truncate()
                    .dir(Direction::Auto),
            ),
        );
    }

    let percent = (progress * 100.0) as u32;
    let elapsed = started.elapsed().as_secs_f64();
    let status = if progress > 0.01 && elapsed > 0.0 {
        let left = (1.0 - f64::from(progress)) / (f64::from(progress) / elapsed);
        trf!(
            "editor.export_progress",
            percent = percent,
            remaining = fmt_time(left.max(0.0))
        )
    } else {
        trf!("editor.export_progress_start", percent = percent)
    };

    let dialog = col()
        .key("progress-dialog")
        .role("dialog")
        .w(DIALOG_W)
        .max_h(560.0)
        .padding(20.0)
        .gap(12.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(1.0, t.separator)
        .child(
            text(tr!("progress.title"))
                .font(tok::TextStyle::new(20.0, 600.0))
                .color(t.text),
        )
        .child(
            col()
                .w_full()
                .max_h(320.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
        .child(progress_bar(progress, DIALOG_W - 40.0, dark_mode))
        .child(text(status).font(type_::LABEL).color(t.text_secondary))
        .child(
            button(
                "progress-cancel",
                tr!("editor.cancel"),
                &icons::CANCEL,
                dark_mode,
            )
            .w_full()
            .on_press(cancel),
        );

    Some(
        el().key("progress-scrim")
            .dir(s.settings.language.direction())
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .fill(rune::oklch(0.0, 0.0, 0.0).alpha(0.6))
            .modal_trap()
            .child(dialog),
    )
}
