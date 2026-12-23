//! Download tab stub.

use rune::{col, text, El};
use super::State;

#[derive(Default)]
pub struct Download;

pub fn demo(_s: &mut State) {}

pub fn view(_s: &State) -> El<State> {
    col().child(text("Download".to_owned()))
}
