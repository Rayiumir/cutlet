//! Settings tab stub.

use super::State;
use crate::settings::Settings;
use rune::{El, col, text};

pub struct Form;

impl Form {
    pub fn new(_settings: &Settings) -> Self {
        Self
    }
}

pub fn view(_s: &State) -> El<State> {
    col().child(text("Settings".to_owned()))
}

pub fn demo(_s: &mut State) {}
