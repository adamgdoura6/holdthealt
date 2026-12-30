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

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("HoldTheAlt");

/// Call once, first. False if HoldTheAlt is already running.
pub fn start() -> bool {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // Held until the app ends.
        let mutex = CreateMutexW(None, false, w!(r"Local\HoldTheAlt"));
        mutex.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS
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
        let program = std::env::current_exe().unwrap_or_default();
        let value: Vec<u16> = format!("\"{}\"", program.display()).encode_utf16().chain([0]).collect();
        let bytes = value.len() as u32 * 2;
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(value.as_ptr() as _), bytes).ok()
    }
}
