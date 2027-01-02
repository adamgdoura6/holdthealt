//! The settings window. It only shows a [`Form`] and reports what was changed.
//!
//! It is a page in WebView2, which comes with Windows 11 and nearly every Windows 10. Where that is missing, a window
//! with ordinary controls takes its place.
use std::{cell::Cell, path::Path};

use serde::{Deserialize, Serialize};
use windows::{Win32::UI::WindowsAndMessaging::MSG, core::Result};

mod frame;
mod plain;
mod web;

/// What the user changed. Numbers are places in the lists of the [`Form`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Instead of the one in use.
    Language(usize),
    AddLanguage(usize),
    /// A place in [`Form::preferred`].
    SwitchLanguage(usize),
    Microphone(usize),
    Shortcut(usize),
    LiveWords(bool),
    Sounds(bool),
    StartWithWindows(bool),
    Vocabulary,
}

/// The choices of one list, and which one is chosen.
#[derive(Clone, Default, Serialize)]
pub struct List {
    pub labels: Vec<String>,
    pub chosen: Option<usize>,
}

#[derive(Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub text: String,
    /// How much of a language has been downloaded.
    pub percent: Option<usize>,
    /// Nothing is loading or downloading.
    pub idle: bool,
}

#[derive(Clone, Default, Serialize)]
pub struct Form {
    pub status: Status,
    pub language: List,
    /// The preferred languages, as places in the list.
    pub preferred: Vec<usize>,
    /// For each language, its code.
    pub codes: Vec<&'static str>,
    /// For each language, how much there is to download, if anything.
    pub downloads: Vec<Option<String>>,
    pub microphone: List,
    pub shortcut: List,
    pub live_words: bool,
    pub sounds: bool,
    pub start_with_windows: bool,
}

thread_local! {
    static PLAIN: Cell<bool> = const { Cell::new(false) };
}

/// Gives up on WebView2 until the app is started again.
pub fn use_plain() {
    PLAIN.set(true);
    web::close();
}

/// Opens the window, or brings it to the front. WebView2 keeps its files in `folder`. If it turns out not to work,
/// [`Event::NoWebView`](super::window::Event::NoWebView) follows.
pub fn open(form: &Form, folder: &Path) -> Result<()> {
    if PLAIN.get() { plain::open(form) } else { web::open(form, folder) }
}

pub fn is_open() -> bool {
    plain::is_open() || web::is_open()
}

/// Shows new values in the open window.
pub fn show(form: &Form) {
    if plain::is_open() {
        plain::show(form);
    }
    web::show(form);
}

pub fn set_status(status: &Status) {
    if plain::is_open() {
        plain::set_status(&status.text);
    }
    web::set_status(status);
}

/// Presses the key in the picture while the user dictates.
pub fn set_listening(on: bool) {
    web::set_listening(on);
}

pub(super) fn handled(message: &MSG) -> bool {
    plain::handled(message)
}
