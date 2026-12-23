#![allow(dead_code)]

use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Text,
    Image,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Overlay;

impl Overlay {
    pub fn args(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Watermark {
    pub kind: Kind,
    pub text: String,
    pub image: String,
}

impl Watermark {
    pub fn from_json(mark: &Value) -> Self {
        let text = mark.get("text").and_then(Value::as_str).unwrap_or_default();
        Self {
            kind: Kind::default(),
            text: text.to_owned(),
            image: String::new(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({ "text": self.text })
    }

    pub fn render(
        &self,
        _size: (u32, u32),
        _cache: &Path,
    ) -> Result<Result<Sprite, String>, String> {
        Ok(Ok(Sprite::default()))
    }

    pub fn overlay(&self, _size: (u32, u32), _cache: &Path) -> Result<Overlay, String> {
        Ok(Overlay)
    }
}
