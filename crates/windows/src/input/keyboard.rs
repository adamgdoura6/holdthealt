//! Watches for the shortcut being held or tapped twice. `RegisterHotKey` cannot report a release, so this is a low-level hook.
//! It has a thread of its own, because Windows delays all typing until the hook answers.
//!
//! While listening, HoldTheAlt *takes* the shortcut's keys: other apps are told they were let go. Otherwise text typed
//! while Alt is held would arrive as menu shortcuts.
use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, AtomicU32, AtomicUsize, Ordering::SeqCst},
    thread,
};

use holdthealt_core::shortcut::{Detector, KeyEvent, SHORTCUT_KEYS, Shortcut};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::*,
};

use super::keys::{self, Key, OURS};
use crate::ui::window::WM_KEY;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SHORTCUT: AtomicUsize = AtomicUsize::new(0);
static LANGUAGES: AtomicUsize = AtomicUsize::new(0);
/// Bits for the keys of `SHORTCUT_KEYS` that are physically held.
static HELD: AtomicU32 = AtomicU32::new(0);
/// Bits for those that other apps believe were let go.
static TAKEN: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static DETECTOR: RefCell<Option<(usize, Detector)>> = const { RefCell::new(None) };
}

pub fn set_shortcut(shortcut: Shortcut) {
    let index = Shortcut::ALL.iter().position(|&s| s == shortcut).unwrap_or(0);
    SHORTCUT.store(index, SeqCst);
}

/// How many preferred languages Alt and a number switch between.
pub fn set_languages(count: usize) {
    LANGUAGES.store(count, SeqCst);
}

/// Sends shortcut events to `window` until the app ends.
pub fn watch(window: HWND, on_error: impl FnOnce(String) + Send + 'static) {
    WINDOW.store(window.0 as isize, SeqCst);
    thread::spawn(move || unsafe {
        if let Err(e) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) {
            return on_error(e.to_string());
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
    });
}

/// Tells other apps the shortcut's keys were let go. Until they really are, the hook hides them.
pub fn take_keys() {
    let held = HELD.load(SeqCst);
    // First, so a repeat of the key cannot slip in between.
    TAKEN.store(held, SeqCst);
    keys::let_go(&names(held));
    if HELD.load(SeqCst) == 0 {
        TAKEN.store(0, SeqCst);
    }
}

/// Call while Alt is held, after hiding a key pressed with it. Or the app in front would see Alt alone and open its menu.
pub fn keep_menu_closed() {
    keys::let_go(&[]);
}

/// Another key turned this into a different shortcut, such as a slow Alt+Tab. Replays it for the app in front.
pub fn give_keys_back(key: Key) {
    let taken = names(TAKEN.load(SeqCst));
    keys::hold(&taken);
    keys::tap(key);
    TAKEN.store(0, SeqCst);
    let held = names(HELD.load(SeqCst));
    // The user let go of these meanwhile, and the hook hid it.
    keys::release(&taken.into_iter().filter(|k| !held.contains(k)).collect::<Vec<_>>());
}

fn names(bits: u32) -> Vec<u16> {
    SHORTCUT_KEYS.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, &k)| k as u16).collect()
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows passes a KBDLLHOOKSTRUCT with HC_ACTION.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let pressed = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if key.dwExtraInfo != OURS && hides(key, pressed) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Handles a real key. True if other apps must not see it.
fn hides(key: &KBDLLHOOKSTRUCT, pressed: bool) -> bool {
    DETECTOR.with_borrow_mut(|slot| {
        let wanted = SHORTCUT.load(SeqCst);
        if slot.as_ref().is_none_or(|(index, _)| *index != wanted) {
            *slot = Some((wanted, Detector::new(Shortcut::ALL[wanted])));
        }
        let Some((_, detector)) = slot.as_mut() else { return false };
        let taken = TAKEN.load(SeqCst) != 0;
        // Windows believes taken keys are up, so it cannot be asked about them.
        if pressed && !taken {
            detector.retain_down(|k| k == key.vkCode || keys::is_down(k as u16));
        }
        detector.languages = LANGUAGES.load(SeqCst);
        let event = detector.key(key.vkCode, pressed, key.time);
        let held = SHORTCUT_KEYS.iter().enumerate().filter(|&(_, &k)| detector.is_down(k)).map(|(i, _)| 1 << i).sum();
        HELD.store(held, SeqCst);

        let replay = taken && event == Some(KeyEvent::Cancel);
        let language = event == Some(KeyEvent::Language);
        if let Some(event) = event {
            let extended = key.flags.contains(LLKHF_EXTENDED);
            let packed = if replay || language { Key { code: key.vkCode as u16, extended }.pack() } else { 0 };
            let window = HWND(WINDOW.load(SeqCst) as _);
            let _ = unsafe { PostMessageW(Some(window), WM_KEY, WPARAM(event as usize), LPARAM(packed)) };
        }
        let hidden = language || taken && (replay || Shortcut::ALL[wanted].uses(key.vkCode));
        if hidden && !pressed && held == 0 {
            TAKEN.store(0, SeqCst);
        }
        hidden
    })
}

pub(crate) fn decode(value: usize) -> Option<KeyEvent> {
    [KeyEvent::Press, KeyEvent::Release, KeyEvent::DoubleTap, KeyEvent::Cancel, KeyEvent::Language, KeyEvent::Input]
        .into_iter()
        .find(|&e| e as usize == value)
}
