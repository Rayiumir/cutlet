//! Shared components: icon button, text field, progress bar.

use rune::tok::{self, radius, type_};
use rune::{Align, Color, Direction, El, Icon, TextEdit, col, el, icon, row, text, text_input};

use super::State;

pub fn error_color() -> Color {
    rune::oklch(0.68, 0.18, 25.0)
}

pub fn white() -> Color {
    rune::oklch(1.0, 0.0, 0.0)
}

fn base(key: &str, label: &str, fill: Color) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .center()
        .radius(radius::SM)
        .fill(fill)
        .press_scale(0.97)
}

fn content(mut button: El, label: &str, glyph: &'static Icon, color: Color) -> El {
    // Logical order (icon, then text); in Persian, Rune mirrors it by itself.
    button = button.child(icon(glyph, 16.0).color(color));
    if !label.is_empty() {
        button = button.child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(color)
                // Persian text should also be laid out correctly inside left-to-right islands.
                .dir(Direction::Auto),
        );
    }
    button
}

pub fn button(key: &str, label: &str, glyph: &'static Icon, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    content(base(key, label, t.control_off), label, glyph, t.text)
}

pub fn primary(key: &str, label: &str, glyph: &'static Icon, dark_mode: bool) -> El {
    content(
        base(key, label, tok::accent(0, dark_mode)),
        label,
        glyph,
        white(),
    )
}

/// Icon-only button; `label` is for screen readers and the tooltip.
pub fn icon_button(key: &str, label: &str, glyph: &'static Icon, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    base(key, label, t.control_off)
        .help(label.to_owned())
        .w(42.0)
        .px(0.0)
        .child(icon(glyph, 18.0).color(t.text))
}

pub fn tab_button(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    active: bool,
    dark_mode: bool,
) -> El {
    let t = tok::theme(dark_mode);
    let (fill, color) = match active {
        true => (tok::accent(0, dark_mode), white()),
        false => (t.card, t.text_secondary),
    };
    content(base(key, label, fill).h(40.0).px(18.0), label, glyph, color)
}

/// A grid tile: the glyph above its label, so three or more can sit in equal columns.
pub fn tile_button(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    active: bool,
    dark_mode: bool,
    height: f32,
) -> El {
    let t = tok::theme(dark_mode);
    let (fill, color) = match active {
        true => (tok::accent(0, dark_mode), white()),
        false => (t.control_off, t.text),
    };
    col()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .w_full()
        .h(height)
        .gap(4.0)
        .padding(4.0)
        .center()
        .radius(radius::SM)
        .fill(fill)
        .press_scale(0.97)
        .child(icon(glyph, 16.0).color(color))
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(color)
                .align(Align::Center)
                .dir(Direction::Auto)
                .wrap(),
        )
}

pub fn field(
    edit: &TextEdit,
    key: &str,
    hint: &str,
    get: fn(&mut State) -> &mut TextEdit,
    dark_mode: bool,
) -> El {
    let t = tok::theme(dark_mode);
    text_input(edit, type_::BODY)
        .key(key.to_owned())
        .label(key.to_owned())
        .placeholder(hint.to_owned(), t.text_secondary)
        .color(t.text)
        .single_line()
        .w_full()
        .h(38.0)
        .px(10.0)
        .py(9.0)
        .radius(radius::SM)
        .fill(t.control_off)
        .on_edit(get)
}

/// Path, link or time field: stays left-to-right in the Persian UI too.
pub fn ltr_field(
    edit: &TextEdit,
    key: &str,
    hint: &str,
    get: fn(&mut State) -> &mut TextEdit,
    dark_mode: bool,
) -> El {
    field(edit, key, hint, get, dark_mode).dir(Direction::Ltr)
}

pub fn labelled(label: &str, child: El, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(child)
}

pub fn card(key: &str, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    col()
        .key(key.to_owned())
        .gap(12.0)
        .padding(16.0)
        .radius(radius::SM)
        .fill(t.card)
}

/// Progress bar; `width` is the bar's fixed width.
pub fn progress_bar(ratio: f32, width: f32, dark_mode: bool) -> El {
    let t = tok::theme(dark_mode);
    el().w(width).h(6.0).radius(3.0).fill(t.control_off).child(
        el().key("done")
            .size(width * ratio.clamp(0.0, 1.0), 6.0)
            .radius(3.0)
            .fill(tok::accent(0, dark_mode)),
    )
}
