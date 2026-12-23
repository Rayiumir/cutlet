//! Editor tab stub.

use rune::{col, text, El};
use super::State;
use crate::watermark::Watermark;

pub struct Editor;

impl Editor {
    pub fn new(_watermark: &Watermark) -> Self {
        Self
    }
    pub fn is_open(&self) -> bool {
        false
    }
}

pub fn demo(_s: &mut State) {}
pub fn demo_watermark(_s: &mut State) {}

pub fn view(_s: &State, _size: (f64, f64)) -> El<State> {
    col().child(text("Editor".to_owned()))
}
