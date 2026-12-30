//! Watches for the hold-to-talk shortcut. `RegisterHotKey` cannot report a release, so this is a low-level hook.
//! It has a thread of its own, because Windows delays all typing until the hook answers.
use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, AtomicUsize, Ordering},
    thread,
};

use undertone_core::shortcut::{Detector, KeyEvent, Shortcut};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::*,
};

use super::keys::{self, OURS};
use crate::ui::window::WM_KEY;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SHORTCUT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static DETECTOR: RefCell<Option<(usize, Detector)>> = const { RefCell::new(None) };
}

pub fn set_shortcut(shortcut: Shortcut) {
    let index = Shortcut::ALL.iter().position(|&s| s == shortcut).unwrap_or(0);
    SHORTCUT.store(index, Ordering::Relaxed);
}

/// Sends shortcut events to `window` until the app ends.
pub fn watch(window: HWND, on_error: impl FnOnce(String) + Send + 'static) {
    WINDOW.store(window.0 as isize, Ordering::Relaxed);
    thread::spawn(move || unsafe {
        if let Err(e) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) {
            return on_error(e.to_string());
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
    });
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows passes a KBDLLHOOKSTRUCT with HC_ACTION.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if key.dwExtraInfo != OURS {
            let pressed = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if let Some(event) = detect(key.vkCode, pressed) {
                let window = HWND(WINDOW.load(Ordering::Relaxed) as _);
                let _ = unsafe { PostMessageW(Some(window), WM_KEY, WPARAM(event as usize), LPARAM(0)) };
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn detect(key: u32, pressed: bool) -> Option<KeyEvent> {
    DETECTOR.with_borrow_mut(|slot| {
        let wanted = SHORTCUT.load(Ordering::Relaxed);
        if slot.as_ref().is_none_or(|(index, _)| *index != wanted) {
            *slot = Some((wanted, Detector::new(Shortcut::ALL[wanted])));
        }
        let (_, detector) = slot.as_mut()?;
        if pressed {
            detector.retain_down(|k| k == key || keys::is_down(k as u16));
        }
        detector.key(key, pressed)
    })
}

pub(crate) fn decode(value: usize) -> Option<KeyEvent> {
    [KeyEvent::Press, KeyEvent::Release, KeyEvent::Cancel, KeyEvent::Input].into_iter().find(|&e| e as usize == value)
}
