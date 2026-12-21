#![allow(dead_code)]

#[derive(Clone, Debug, PartialEq)]
pub struct Overlay;

impl Overlay {
    pub fn args(&self) -> Vec<String> {
        Vec::new()
    }
}
