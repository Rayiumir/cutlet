//! Shared components: icon button, text field, progress bar.

use rune::tok::{self, Theme, radius, type_};
use rune::{Color, Direction, El, Icon, TextEdit, col, el, icon, row, text, text_input};

use super::State;

pub fn error_color() -> Color {
    rune::oklch(0.68, 0.18, 25.0)
}

fn white() -> Color {
    rune::oklch(1.0, 0.0, 0.0)
}

fn base(key: &str, label: &str, fill: Color) -> El<State> {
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

fn content(mut button: El<State>, label: &str, glyph: &'static Icon, color: Color) -> El<State> {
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

pub fn button(key: &str, label: &str, glyph: &'static Icon) -> El<State> {
    let t = tok::theme(true);
    content(base(key, label, t.control_off), label, glyph, t.text)
}

pub fn primary(key: &str, label: &str, glyph: &'static Icon) -> El<State> {
    content(
        base(key, label, tok::accent(0, true)),
        label,
        glyph,
        white(),
    )
}

/// Icon-only button; `label` is for screen readers and the tooltip.
#[expect(dead_code)]
pub fn icon_button(key: &str, label: &str, glyph: &'static Icon) -> El<State> {
    let t = tok::theme(true);
    base(key, label, t.control_off)
        .help(label.to_owned())
        .w(42.0)
        .px(0.0)
        .child(icon(glyph, 18.0).color(t.text))
}

pub fn tab_button(key: &str, label: &str, glyph: &'static Icon, active: bool) -> El<State> {
    let t = tok::theme(true);
    let (fill, color) = match active {
        true => (tok::accent(0, true), white()),
        false => (t.card, t.text_secondary),
    };
    content(base(key, label, fill).h(40.0).px(18.0), label, glyph, color)
}

pub fn field(
    edit: &TextEdit,
    key: &str,
    hint: &str,
    get: fn(&mut State) -> &mut TextEdit,
) -> El<State> {
    let t: Theme = tok::theme(true);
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
) -> El<State> {
    field(edit, key, hint, get).dir(Direction::Ltr)
}

#[expect(dead_code)]
pub fn labelled(label: &str, child: El<State>) -> El<State> {
    let t = tok::theme(true);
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

pub fn card(key: &str) -> El<State> {
    let t = tok::theme(true);
    col()
        .key(key.to_owned())
        .gap(12.0)
        .padding(16.0)
        .radius(radius::SM)
        .fill(t.card)
}

/// Progress bar; `width` is the bar's fixed width.
pub fn progress_bar(ratio: f32, width: f32) -> El<State> {
    let t = tok::theme(true);
    el().w(width.into())
        .h(6.0)
        .radius(3.0)
        .fill(t.control_off)
        .child(
            el().key("done")
                .size((width * ratio.clamp(0.0, 1.0)).into(), 6.0)
                .radius(3.0)
                .fill(tok::accent(0, true)),
        )
}
