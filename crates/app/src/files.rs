//! Where HoldTheAlt keeps things.
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use holdthealt_core::text::vocabulary;

fn folder(variable: &str) -> PathBuf {
    env::var_os(variable).map_or_else(env::temp_dir, PathBuf::from).join("HoldTheAlt")
}

pub fn settings() -> PathBuf {
    folder("APPDATA").join("settings.json")
}

/// Made on first use, with a note on how to fill it in.
pub fn vocabulary() -> PathBuf {
    let path = folder("APPDATA").join("vocabulary.txt");
    if !path.exists() {
        let _ = fs::create_dir_all(folder("APPDATA"));
        let _ = fs::write(&path, vocabulary::TEMPLATE);
    }
    path
}

/// The models that came with the program, or in the working folder during development; else a downloaded one.
pub fn model(name: &str) -> PathBuf {
    let beside = env::current_exe().unwrap_or_default().with_file_name("models").join(name);
    let here = PathBuf::from("models").join(name);
    [beside, here].into_iter().find(|path| path.exists()).unwrap_or_else(|| downloaded_model(name))
}

pub fn downloaded_model(name: &str) -> PathBuf {
    folder("LOCALAPPDATA").join("models").join(name)
}

/// What WebView2 keeps for the settings page.
pub fn web_view() -> PathBuf {
    folder("LOCALAPPDATA").join("webview")
}

/// Never pass anything the user said or that was on screen.
pub fn log(line: &str) {
    const LARGEST: u64 = 1 << 20;
    let path = folder("LOCALAPPDATA").join("holdthealt.log");
    let _ = fs::create_dir_all(folder("LOCALAPPDATA"));
    if fs::metadata(&path).is_ok_and(|m| m.len() > LARGEST) {
        let _ = fs::remove_file(&path);
    }
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{seconds} {line}");
    }
}
