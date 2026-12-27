//! Cutlet: a simple offline video editor.

#![forbid(unsafe_code)]

// Before the others, so the `tr!` macros are visible everywhere.
#[macro_use]
mod i18n;

mod checklist;
mod ffmpeg_setup;
mod icons;
mod jobs;
mod logic;
mod playback;
mod preset;
mod settings;
mod ui;
mod update;
mod watermark;

use rune::{App, AppSpec};

use crate::ui::State;

fn main() {
    let mut spec = AppSpec::new("Cutlet", (1180.0, 740.0), || State::new(None), ui::view);
    spec.min_size = Some((960.0, 680.0));
    spec.on_key = Some(ui::on_key);
    // Vazirmatn (OFL) is bundled with the app so Persian shapes correctly on any system.
    spec.fonts = &[
        include_bytes!("../assets/Vazirmatn-Regular.ttf"),
        include_bytes!("../assets/Vazirmatn-Medium.ttf"),
        include_bytes!("../assets/Vazirmatn-SemiBold.ttf"),
    ];
    spec.families = ("Vazirmatn", "ui-monospace");
    spec.scenes = ui::SCENES;
    let app = App::new(spec);
    let handle = app.handle();
    let ready = handle.clone();
    app.init(move || State::new(Some(handle)))
        .on_ready(move |_| {
            ready.update(|s, _| s.started());
        })
        .run();
}
