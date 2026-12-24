//! Minimal compile-only stub for the `rune` GUI framework.
//! This allows `cutlet` to compile without the actual `rune` crate.
//! Replace this crate with the real `rune` when available.

pub mod tok {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Theme {
        pub text: crate::Color,
        pub text_secondary: crate::Color,
        pub control_off: crate::Color,
        pub card: crate::Color,
        pub bg: crate::Color,
        pub knob: crate::Color,
    }

    pub fn theme(_: bool) -> Theme {
        Theme {
            text: crate::Color(0.0, 0.0, 0.0),
            text_secondary: crate::Color(0.0, 0.0, 0.0),
            control_off: crate::Color(0.0, 0.0, 0.0),
            card: crate::Color(0.0, 0.0, 0.0),
            bg: crate::Color(0.0, 0.0, 0.0),
            knob: crate::Color(0.0, 0.0, 0.0),
        }
    }

    pub fn accent(_: u8, _: bool) -> crate::Color {
        crate::Color(0.0, 0.0, 0.0)
    }

    pub mod type_ {
        pub const LABEL: &str = "label";
        pub const BODY: &str = "body";
        pub const TITLE: &str = "title";
    }

    pub mod radius {
        pub const SM: f32 = 4.0;
    }

    pub mod motion {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Spring;
        pub const SNAPPY: Spring = Spring;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub f64, pub f64, pub f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icon {
    pub name: &'static str,
    pub view: f64,
    pub body: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileDialogOptions {
    pub title: String,
    pub directory: Option<std::path::PathBuf>,
}

impl FileDialogOptions {
    pub fn filter(self, _: &str, _: &[&str]) -> Self {
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextEdit {
    pub text: String,
}

impl TextEdit {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }
}

impl Color {
    pub fn alpha(self, _: f32) -> Color {
        self
    }
}

pub fn oklch(_: f64, _: f64, _: f64) -> Color {
    Color(0.0, 0.0, 0.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Pixels {
    pub fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            data: Vec::new(),
        }
    }

    pub fn from_rgba(_: u32, _: u32, _: Vec<u8>) -> Self {
        Self::new()
    }

    pub fn set(&mut self, width: u32, height: u32, data: Vec<u8>) {
        self.width = width;
        self.height = height;
        self.data = data;
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

impl Default for Pixels {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Auto,
    Ltr,
    Rtl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Grab,
    Grabbing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceFit {
    Fit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub dx: f32,
    pub dy: f32,
    pub phase: Phase,
}

impl Drag {
    pub fn cancelled(&self) -> bool {
        false
    }
}

pub mod labels {
    pub fn set_locale(_: &str) {}
    pub fn set_direction(_: crate::Direction) {}
}

/// Extension trait for text styling helpers.
pub trait Mono {
    fn mono(self) -> &'static str;
}

impl Mono for &'static str {
    fn mono(self) -> &'static str {
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollSpec {
    pub stick_bottom: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Text(String),
    Left,
    Right,
    Up,
    Down,
    Escape,
    Return,
    Backspace,
    Delete,
    Space,
    Tab,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Mods,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mods {
    pub cmd: bool,
    pub alt: bool,
    pub shift: bool,
}

pub struct Tx<S> {
    _marker: std::marker::PhantomData<S>,
}

impl<S> Tx<S> {
    pub fn text_focused(&self) -> bool {
        false
    }

    pub fn open_file<F>(&mut self, _options: FileDialogOptions, _callback: F)
    where
        F: FnMut(&mut S, Result<Option<std::path::PathBuf>, String>, ()),
    {
    }

    pub fn open_folder<F>(&mut self, _options: FileDialogOptions, _callback: F)
    where
        F: FnMut(&mut S, Result<Option<std::path::PathBuf>, String>, ()),
    {
    }
}

pub struct AppHandle<S> {
    _marker: std::marker::PhantomData<S>,
}

impl<S> Clone for AppHandle<S> {
    fn clone(&self) -> Self {
        Self {
            _marker: std::marker::PhantomData,
        }
    }
}

impl<S> AppHandle<S> {
    pub fn update<F>(&self, _f: F)
    where
        F: FnOnce(&mut S, &mut Tx<S>),
    {
    }
}

pub struct App<S> {
    state: Option<S>,
    view: fn(&S, &mut Cx<S>) -> El<S>,
    handle: AppHandle<S>,
    _marker: std::marker::PhantomData<S>,
}

impl<S> App<S> {
    pub fn new(spec: AppSpec<'_, S>) -> Self {
        Self {
            state: None,
            view: spec.view,
            handle: AppHandle {
                _marker: std::marker::PhantomData,
            },
            _marker: std::marker::PhantomData,
        }
    }

    pub fn handle(&self) -> AppHandle<S> {
        AppHandle {
            _marker: std::marker::PhantomData,
        }
    }

    pub fn init<F>(mut self, f: F) -> Self
    where
        F: FnOnce() -> S,
    {
        self.state = Some(f());
        self
    }

    pub fn on_ready<F>(self, mut f: F) -> Self
    where
        F: FnMut(&AppHandle<S>),
    {
        f(&self.handle);
        self
    }

    pub fn run(self) {
        if let Some(ref state) = self.state {
            let mut cx = Cx {
                _marker: std::marker::PhantomData,
            };
            (self.view)(state, &mut cx);
        }
        println!("Cutlet is running (stub mode: real rune GUI not available)");
    }
}

pub struct AppSpec<'a, S> {
    pub min_size: Option<(f64, f64)>,
    pub fonts: &'a [&'a [u8]],
    pub families: (&'a str, &'a str),
    pub scenes: &'a [(&'a str, fn(&mut S))],
    pub on_key: Option<fn(&mut S, &KeyEvent, &mut Tx<S>) -> bool>,
    pub view: fn(&S, &mut Cx<S>) -> El<S>,
    _marker: std::marker::PhantomData<S>,
}

impl<'a, S> AppSpec<'a, S> {
    pub fn new(
        _name: &str,
        _size: (f64, f64),
        _init: impl FnMut() -> S,
        view: fn(&S, &mut Cx<S>) -> El<S>,
    ) -> Self {
        Self {
            min_size: None,
            fonts: &[],
            families: ("", ""),
            scenes: &[],
            on_key: None,
            view,
            _marker: std::marker::PhantomData,
        }
    }
}

pub struct Cx<S> {
    _marker: std::marker::PhantomData<S>,
}

impl<S> Cx<S> {
    pub fn window_size(&self) -> (f32, f32) {
        (0.0, 0.0)
    }
}

pub struct El<S> {
    _marker: std::marker::PhantomData<S>,
}

impl<S> El<S> {
    pub fn key(self, _: impl Into<String>) -> Self {
        self
    }

    pub fn role(self, _: impl Into<String>) -> Self {
        self
    }

    pub fn label(self, _: impl Into<String>) -> Self {
        self
    }

    pub fn focusable(self, _: bool) -> Self {
        self
    }

    pub fn h(self, _: f32) -> Self {
        self
    }

    pub fn w(self, _: f32) -> Self {
        self
    }

    pub fn size(self, _: f32, _: f32) -> Self {
        self
    }

    pub fn px(self, _: f32) -> Self {
        self
    }

    pub fn py(self, _: f32) -> Self {
        self
    }

    pub fn padding(self, _: f32) -> Self {
        self
    }

    pub fn gap(self, _: f32) -> Self {
        self
    }

    pub fn fill(self, _: Color) -> Self {
        self
    }

    pub fn radius(self, _: f32) -> Self {
        self
    }

    pub fn center(self) -> Self {
        self
    }

    pub fn justify_center(self) -> Self {
        self
    }

    pub fn press_scale(self, _: f32) -> Self {
        self
    }

    pub fn child(self, _: El<S>) -> Self {
        self
    }

    pub fn children(self, _: Option<El<S>>) -> Self {
        self
    }

    pub fn font(self, _: &str) -> Self {
        self
    }

    pub fn color(self, _: Color) -> Self {
        self
    }

    pub fn placeholder(self, _: String, _: Color) -> Self {
        self
    }

    pub fn single_line(self) -> Self {
        self
    }

    pub fn w_full(self) -> Self {
        self
    }

    pub fn h_full(self) -> Self {
        self
    }

    pub fn min_h(self, _: f32) -> Self {
        self
    }

    pub fn wrap(self) -> Self {
        self
    }

    pub fn dir(self, _: Direction) -> Self {
        self
    }

    pub fn help(self, _: impl Into<String>) -> Self {
        self
    }

    pub fn checked(self, _: bool) -> Self {
        self
    }

    pub fn motion(self, _: tok::motion::Spring) -> Self {
        self
    }

    pub fn grow(self, _: f32) -> Self {
        self
    }

    pub fn shrink(self) -> Self {
        self
    }

    pub fn center_y(self) -> Self {
        self
    }

    pub fn justify_end(self) -> Self {
        self
    }

    pub fn scroll(self, _: ScrollSpec) -> Self {
        self
    }

    pub fn absolute(self, _: f32, _: f32) -> Self {
        self
    }

    pub fn pixels_fit(self, _: &Pixels, _: SurfaceFit) -> Self {
        self
    }

    pub fn cursor(self, _: Cursor) -> Self {
        self
    }

    pub fn on_drag<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S, &mut Drag, &mut Tx<S>) -> R + 'static,
    {
        self
    }

    pub fn anchored(self, _: impl Into<String>, _: Side, _: Align, _: f64) -> Self {
        self
    }

    pub fn modal(self, _: bool, _: impl FnMut(&mut S)) -> Self {
        self
    }

    pub fn hover(self, _: Color) -> Self {
        self
    }

    pub fn on_press<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S) -> R + 'static,
    {
        self
    }

    pub fn on_press_tx<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S, &mut Tx<S>) -> R + 'static,
    {
        self
    }

    pub fn on_drop_files<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S, Vec<std::path::PathBuf>, &mut Tx<S>) -> R + 'static,
    {
        self
    }

    pub fn on_key_preview<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S, &KeyEvent, &mut Tx<S>) -> R + 'static,
    {
        self
    }

    pub fn on_edit<F>(self, _f: F) -> Self
    where
        F: FnMut(&mut S) -> &mut TextEdit,
    {
        self
    }

    pub fn truncate(self) -> Self {
        self
    }

    pub fn on_submit<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S, &mut Tx<S>) -> R + 'static,
    {
        self
    }

    pub fn on_focus_change<F, R>(self, _f: F) -> Self
    where
        F: FnMut(&mut S, bool, &mut Tx<S>) -> R + 'static,
    {
        self
    }
}

pub fn col<S>() -> El<S> {
    El {
        _marker: std::marker::PhantomData,
    }
}

pub fn el<S>() -> El<S> {
    El {
        _marker: std::marker::PhantomData,
    }
}

pub fn row<S>() -> El<S> {
    El {
        _marker: std::marker::PhantomData,
    }
}

pub fn text<S>(_: impl Into<String>) -> El<S> {
    El {
        _marker: std::marker::PhantomData,
    }
}

pub fn icon<S>(_: &'static Icon, _: f64) -> El<S> {
    El {
        _marker: std::marker::PhantomData,
    }
}

pub fn text_input<S>(_: &TextEdit, _: &str) -> El<S> {
    El {
        _marker: std::marker::PhantomData,
    }
}
