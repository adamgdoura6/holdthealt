//! Starting up, starting with Windows, sounds and opening files.
use std::{path::Path, sync::LazyLock};

use holdthealt_core::sounds::{self, Cue};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND},
        Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Registry::*,
            Threading::CreateMutexW,
        },
        UI::{HiDpi::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, Result, w},
};

use crate::ui::window::open_in_running_copy;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("HoldTheAlt");

/// Makes Windows start the app without opening its settings.
pub const BACKGROUND: &str = "--background";

/// Call once, first. False if HoldTheAlt is already running, which then opens its settings.
pub fn start() -> bool {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // Held until the app ends.
        let mutex = CreateMutexW(None, false, w!(r"Local\HoldTheAlt"));
        let first = mutex.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS;
        if !first {
            open_in_running_copy();
        }
        first
    }
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Settings > Accessibility > Visual effects > Animation effects.
pub fn animations_off() -> bool {
    let mut on = windows::core::BOOL(1);
    let asked = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), Default::default())
    };
    asked.is_ok() && !on.as_bool()
}

pub fn play(cue: Cue) {
    // Windows reads these while they play, so they live as long as the app.
    static SOUNDS: LazyLock<[Vec<u8>; 3]> = LazyLock::new(|| [Cue::Start, Cue::Stop, Cue::Error].map(sounds::wav));
    let sound = &SOUNDS[cue as usize];
    let _ = unsafe { PlaySoundW(PCWSTR(sound.as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

/// Opens a file with the user's usual app for it.
pub fn open(path: &Path) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL) };
}

pub fn error(message: &str) {
    unsafe { MessageBoxW(None::<HWND>, &HSTRING::from(message), NAME, MB_OK | MB_ICONERROR) };
}

pub fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_starts_with_windows(on: bool) -> Result<()> {
    unsafe {
        if !on {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME).ok();
        }
        let value: Vec<u16> = format!("{} {BACKGROUND}", quoted_program()).encode_utf16().chain([0]).collect();
        let bytes = value.len() as u32 * 2;
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(value.as_ptr() as _), bytes).ok()
    }
}

/// Versions before 0.1.7 left out `--background`, so the settings would open each time Windows starts.
pub fn renew_start_with_windows() -> Result<()> {
    let mut value = [0u16; 1024];
    let mut bytes = size_of_val(&value) as u32;
    let (to, size) = (Some(value.as_mut_ptr() as _), Some(&mut bytes as *mut u32));
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, to, size) };
    let length = value.iter().position(|&c| c == 0).unwrap_or(value.len());
    if read.is_ok() && String::from_utf16_lossy(&value[..length]) == quoted_program() {
        set_starts_with_windows(true)?;
    }
    Ok(())
}

fn quoted_program() -> String {
    format!("\"{}\"", std::env::current_exe().unwrap_or_default().display())
}
