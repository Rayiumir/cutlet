//! Dropdown menu built from Rune's own components (its native menu isn't supported on Linux).

use rune::tok::{self, radius, type_};
use rune::{Align, Direction, El, Side, col, el, icon, row, text};

use crate::i18n::Lang;
use crate::icons;
use crate::watermark::{Kind, OPACITIES, Position, Size};

use super::State;

/// Each app menu; the options, current value and effect of choosing are all here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Language,
    WatermarkKind,
    WatermarkPosition,
    WatermarkSize,
    WatermarkOpacity,
}

impl Menu {
    fn key(self) -> &'static str {
        match self {
            Menu::Language => "menu-language",
            Menu::WatermarkKind => "menu-wm-kind",
            Menu::WatermarkPosition => "menu-wm-position",
            Menu::WatermarkSize => "menu-wm-size",
            Menu::WatermarkOpacity => "menu-wm-opacity",
        }
    }

    fn width(self) -> f32 {
        match self {
            Menu::Language => 688.0,
            _ => 248.0,
        }
    }

    fn options(self) -> Vec<String> {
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
            Menu::WatermarkOpacity => OPACITIES.iter().position(|o| *o == mark.opacity),
        };
        found.unwrap_or(0)
    }

    fn choose(self, s: &mut State, index: usize) {
        s.menu = None;
        let custom = s.custom_position();
        let mark = &mut s.settings.watermark;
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
        }
        s.watermark_changed();
    }
}

/// The closed-menu button: the current value and an arrow.
pub fn trigger(s: &State, menu: Menu) -> El {
    let t = tok::theme(s.settings.dark_mode);
    let current = menu.options().swap_remove(menu.selected(s));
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
        // The theme colors are semi-transparent; the list must cover the content beneath it.
        .fill(rune::oklch(0.29, 0.004, 260.0));
    for (index, option) in menu.options().into_iter().enumerate() {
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
