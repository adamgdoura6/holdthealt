#![windows_subsystem = "windows"]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod languages;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
fn main() {
    use holdthealt_windows::system;

    if !system::start() {
        return;
    }
    let background = std::env::args().any(|a| a == system::BACKGROUND);
    if let Err(e) = app::run(background) {
        files::log(&format!("stopped: {e}"));
        system::error(&format!("HoldTheAlt could not start.\n\n{e}"));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("HoldTheAlt runs on Windows. Here you can test its core: cargo test -p holdthealt-core --release");
}
