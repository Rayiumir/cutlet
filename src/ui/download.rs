//! Download tab stub.

use super::State;
use rune::{El, col, text};

#[derive(Default)]
pub struct Download;

pub fn demo(_s: &mut State) {}

pub fn view(_s: &State) -> El<State> {
    col().child(text("Download".to_owned()))
}
