#![allow(dead_code)]

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Overlay;

impl Overlay {
    pub fn args(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Watermark {
    pub text: String,
}

impl Watermark {
    pub fn from_json(_mark: &Value) -> Self {
        Self::default()
    }

    pub fn to_json(&self) -> Value {
        json!({ "text": self.text })
    }
}
