#![windows_subsystem = "windows"]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
fn main() {
    use undertone_windows::system;

    if !system::start() {
        return;
    }
    if let Err(e) = app::run() {
        files::log(&format!("stopped: {e}"));
        system::error(&format!("Undertone could not start.\n\n{e}"));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Undertone runs on Windows. Here you can test its core: cargo test -p undertone-core --release");
}
