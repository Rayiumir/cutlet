//! Dropdown menu built from Rune's own components (its native menu isn't supported on Linux).

use rune::tok::{self, radius, type_};
use rune::{Align, Direction, El, Side, col, el, icon, row, text};

use crate::convert::{
    AudioCodec, Channels, RateMode, SampleRate, SpeedPreset, VideoCodec, VideoProfile,
};
use crate::i18n::Lang;
use crate::icons;
use crate::logic::Rotation;
use crate::preset::{OutputFormat, Quality, ScaleSize};
use crate::settings::Appearance;
use crate::watermark::{Kind, OPACITIES, Position, Size};

use super::State;
use super::batch;

/// Each app menu; the options, current value and effect of choosing are all here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Language,
    WatermarkKind,
    WatermarkPosition,
    WatermarkSize,
    WatermarkOpacity,
    WatermarkInterval,
    Rotation,
    Appearance,
    BatchPreset,
    BatchFormat,
    BatchQuality,
    BatchSize,
    BatchRotation,
    VideoCodec,
    AudioCodec,
    VideoProfile,
    SpeedPreset,
    RateMode,
    Channels,
    SampleRate,
}

impl Menu {
    fn key(self) -> &'static str {
        match self {
            Menu::Language => "menu-language",
            Menu::WatermarkKind => "menu-wm-kind",
            Menu::WatermarkPosition => "menu-wm-position",
            Menu::WatermarkSize => "menu-wm-size",
            Menu::WatermarkOpacity => "menu-wm-opacity",
            Menu::WatermarkInterval => "menu-wm-interval",
            Menu::Rotation => "menu-rotation",
            Menu::Appearance => "menu-appearance",
            Menu::BatchPreset => "menu-batch-preset",
            Menu::BatchFormat => "menu-batch-format",
            Menu::BatchQuality => "menu-batch-quality",
            Menu::BatchSize => "menu-batch-size",
            Menu::BatchRotation => "menu-batch-rotation",
            Menu::VideoCodec => "menu-video-codec",
            Menu::AudioCodec => "menu-audio-codec",
            Menu::VideoProfile => "menu-video-profile",
            Menu::SpeedPreset => "menu-speed-preset",
            Menu::RateMode => "menu-rate-mode",
            Menu::Channels => "menu-channels",
            Menu::SampleRate => "menu-sample-rate",
        }
    }

    fn width(self) -> f32 {
        match self {
            Menu::Language => 688.0,
            Menu::BatchPreset
            | Menu::BatchFormat
            | Menu::BatchQuality
            | Menu::BatchSize
            | Menu::BatchRotation
            | Menu::VideoCodec
            | Menu::AudioCodec
            | Menu::VideoProfile
            | Menu::SpeedPreset
            | Menu::RateMode
            | Menu::Channels
            | Menu::SampleRate => 268.0,
            _ => 248.0,
        }
    }

    fn options(self, s: &State) -> Vec<String> {
        let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
        match self {
            Menu::Language => Lang::all().map(|l| l.name().to_owned()).collect(),
            Menu::WatermarkKind => owned(&[
                tr!("watermark.none"),
                tr!("watermark.image"),
                tr!("watermark.text"),
            ]),
            Menu::WatermarkPosition => owned(&[
                tr!("watermark.top_left"),
                tr!("watermark.top_right"),
                tr!("watermark.bottom_left"),
                tr!("watermark.bottom_right"),
                tr!("watermark.center"),
                tr!("watermark.custom"),
            ]),
            Menu::WatermarkSize => owned(&[
                tr!("watermark.small"),
                tr!("watermark.medium"),
                tr!("watermark.large"),
            ]),
            Menu::WatermarkOpacity => OPACITIES.iter().map(|o| format!("{o}%")).collect(),
            Menu::WatermarkInterval => owned(&[
                tr!("watermark.interval_off"),
                tr!("watermark.interval_5_seconds"),
                tr!("watermark.interval_10_seconds"),
                tr!("watermark.interval_15_seconds"),
                tr!("watermark.interval_30_seconds"),
                tr!("watermark.interval_60_seconds"),
            ]),
            Menu::Rotation | Menu::BatchRotation => owned(&[
                tr!("rotation.none"),
                tr!("rotation.clockwise_90"),
                tr!("rotation.counter_clockwise_90"),
                tr!("rotation.half_turn"),
            ]),
            Menu::Appearance => owned(&[
                tr!("settings_tab.appearance_system"),
                tr!("settings_tab.appearance_light"),
                tr!("settings_tab.appearance_dark"),
            ]),
            Menu::BatchPreset => batch::all_presets(s).into_iter().map(|p| p.name).collect(),
            Menu::BatchFormat => OutputFormat::ALL
                .into_iter()
                .map(|f| f.label().to_owned())
                .collect(),
            Menu::BatchQuality => Quality::ALL
                .into_iter()
                .map(|q| q.label().to_owned())
                .collect(),
            Menu::BatchSize => ScaleSize::ALL
                .into_iter()
                .map(|sz| sz.label().to_owned())
                .collect(),
            Menu::VideoCodec => VideoCodec::ALL
                .iter()
                .map(|v| v.label().to_owned())
                .collect(),
            Menu::AudioCodec => AudioCodec::ALL
                .iter()
                .map(|v| v.label().to_owned())
                .collect(),
            Menu::VideoProfile => VideoProfile::ALL
                .iter()
                .map(|v| v.label().to_owned())
                .collect(),
            Menu::SpeedPreset => SpeedPreset::MENU
                .iter()
                .map(|v| v.label().to_owned())
                .collect(),
            Menu::RateMode => owned(&[tr!("custom.rate_crf"), tr!("custom.rate_average")]),
            Menu::Channels => Channels::ALL.iter().map(|v| v.label().to_owned()).collect(),
            Menu::SampleRate => SampleRate::ALL
                .iter()
                .map(|v| v.label().to_owned())
                .collect(),
        }
    }

    fn selected(self, s: &State) -> usize {
        let mark = &s.settings.watermark;
        let found = match self {
            Menu::Language => Some(s.settings.language.index()),
            Menu::WatermarkKind => Kind::ALL.iter().position(|k| *k == mark.kind),
            Menu::WatermarkPosition => Some(
                Position::PRESETS
                    .iter()
                    .position(|p| *p == mark.position)
                    .unwrap_or(Position::PRESETS.len()),
            ),
            Menu::WatermarkSize => Size::ALL.iter().position(|v| *v == mark.size),
            Menu::WatermarkOpacity => Some(
                OPACITIES
                    .iter()
                    .position(|o| *o == mark.opacity)
                    .unwrap_or(0),
            ),
            Menu::WatermarkInterval => {
                let interval = mark.interval;
                [0.0, 5.0, 10.0, 15.0, 30.0, 60.0]
                    .iter()
                    .position(|v| (*v - interval).abs() < f64::EPSILON)
            }
            Menu::Rotation => Rotation::ALL.iter().position(|r| *r == s.editor.rotation()),
            Menu::Appearance => Appearance::ALL
                .iter()
                .position(|a| *a == s.settings.appearance),
            Menu::BatchPreset => batch::all_presets(s)
                .iter()
                .position(|p| p.id == s.batch.selected_preset_id),
            Menu::BatchFormat => OutputFormat::ALL.iter().position(|f| *f == s.batch.format),
            Menu::BatchQuality => Quality::ALL.iter().position(|q| *q == s.batch.quality),
            Menu::BatchSize => ScaleSize::ALL.iter().position(|sz| *sz == s.batch.scale),
            Menu::BatchRotation => Rotation::ALL.iter().position(|r| *r == s.batch.rotation),
            Menu::VideoCodec => VideoCodec::ALL
                .iter()
                .position(|v| *v == s.batch.form.video_codec),
            Menu::AudioCodec => AudioCodec::ALL
                .iter()
                .position(|v| *v == s.batch.form.audio_codec),
            Menu::VideoProfile => VideoProfile::ALL
                .iter()
                .position(|v| *v == s.batch.form.profile),
            Menu::SpeedPreset => SpeedPreset::MENU
                .iter()
                .position(|v| *v == s.batch.form.speed),
            Menu::RateMode => RateMode::ALL
                .iter()
                .position(|v| *v == s.batch.form.rate_mode),
            Menu::Channels => Channels::ALL
                .iter()
                .position(|v| *v == s.batch.form.channels),
            Menu::SampleRate => SampleRate::ALL
                .iter()
                .position(|v| *v == s.batch.form.sample_rate),
        };
        found.unwrap_or(0)
    }

    fn choose(self, s: &mut State, index: usize) {
        s.menu = None;
        let custom = s.custom_position();
        let mark = &mut s.settings.watermark;
        let mut save_watermark = true;
        match self {
            Menu::Language => {
                if let Some(language) = Lang::all().nth(index) {
                    s.set_language(language);
                }
                return;
            }
            Menu::WatermarkKind => mark.kind = Kind::ALL[index],
            Menu::WatermarkPosition => {
                mark.position = Position::PRESETS.get(index).copied().unwrap_or(custom);
            }
            Menu::WatermarkSize => mark.size = Size::ALL[index],
            Menu::WatermarkOpacity => mark.opacity = OPACITIES[index],
            Menu::WatermarkInterval => {
                mark.interval = [0.0, 5.0, 10.0, 15.0, 30.0, 60.0][index];
            }
            Menu::Rotation => {
                s.set_rotation(Rotation::ALL[index]);
                return;
            }
            Menu::Appearance => {
                s.settings.appearance = Appearance::ALL[index];
                match Appearance::ALL[index] {
                    Appearance::Light => s.settings.dark_mode = false,
                    Appearance::Dark => s.settings.dark_mode = true,
                    Appearance::System => {}
                }
                s.save_settings();
                save_watermark = false;
            }
            Menu::BatchPreset => {
                s.select_batch_preset(index);
                return;
            }
            Menu::BatchFormat => {
                s.batch.format = OutputFormat::ALL[index];
                return;
            }
            Menu::BatchQuality => {
                s.batch.quality = Quality::ALL[index];
                return;
            }
            Menu::BatchSize => {
                s.batch.scale = ScaleSize::ALL[index];
                return;
            }
            Menu::BatchRotation => {
                s.batch.rotation = Rotation::ALL[index];
                return;
            }
            Menu::VideoCodec => {
                s.batch.form.video_codec = VideoCodec::ALL[index];
                return;
            }
            Menu::AudioCodec => {
                s.batch.form.audio_codec = AudioCodec::ALL[index];
                return;
            }
            Menu::VideoProfile => {
                s.batch.form.profile = VideoProfile::ALL[index];
                return;
            }
            Menu::SpeedPreset => {
                s.batch.form.speed = SpeedPreset::MENU[index];
                return;
            }
            Menu::RateMode => {
                s.batch.form.rate_mode = RateMode::ALL[index];
                return;
            }
            Menu::Channels => {
                s.batch.form.channels = Channels::ALL[index];
                return;
            }
            Menu::SampleRate => {
                s.batch.form.sample_rate = SampleRate::ALL[index];
                return;
            }
        }
        if save_watermark {
            s.watermark_changed();
        }
    }
}

/// The closed-menu button: the current value and an arrow.
pub fn trigger(s: &State, menu: Menu) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let current = menu.options(s).swap_remove(menu.selected(s));
    row()
        .key(menu.key())
        .role("button")
        .label(current.clone())
        .focusable(true)
        .w_full()
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(radius::SM)
        .fill(t.control_off)
        .child(
            row().grow(1.0).shrink().child(
                text(current)
                    .font(type_::LABEL)
                    .color(t.text)
                    .dir(Direction::Auto),
            ),
        )
        .child(icon(&icons::CHEVRON_DOWN, 16.0).color(t.text_secondary))
        .on_press(move |s: &mut State| s.menu = Some(menu))
}

/// The open list; it must be placed at the window root.
pub fn overlay(s: &State) -> Option<El> {
    let menu = s.menu?;
    let t = tok::theme(s.settings.dark_mode);
    let selected = menu.selected(s);
    let mut list = col()
        .key("menu-list")
        .role("listbox")
        .anchored(menu.key(), Side::Bottom, Align::Start, 4.0)
        .modal(true, |s: &mut State| s.menu = None)
        .dir(s.settings.language.direction())
        .w(menu.width())
        .padding(4.0)
        .gap(2.0)
        .radius(radius::SM)
        // The window background is opaque, so the list covers the content beneath it.
        .fill(t.bg)
        .border(1.0, t.separator);
    for (index, option) in menu.options(s).into_iter().enumerate() {
        let mark = match index == selected {
            true => icon(&icons::CHECK, 16.0).color(t.text),
            false => el().size(16.0, 16.0),
        };
        list = list.child(
            row()
                .key(format!("option-{index}"))
                .role("option")
                .label(option.clone())
                .focusable(true)
                .w_full()
                .h(32.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(radius::SM)
                .hover(tok::accent(0, s.settings.dark_mode))
                .child(mark)
                .child(
                    text(option)
                        .font(type_::LABEL)
                        .color(t.text)
                        .dir(Direction::Auto),
                )
                .on_press(move |s: &mut State| menu.choose(s, index)),
        );
    }
    Some(list)
}
