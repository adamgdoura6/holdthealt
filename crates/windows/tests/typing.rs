//! Types into a real text box while the shortcut is held. Needs a desktop, which GitHub's Windows machines have.
#![cfg(windows)]
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use holdthealt_core::{shortcut::Shortcut, text::edit::Edit};
use holdthealt_windows::{
    input::{
        caret::{self, Place},
        clipboard, keyboard, keys,
    },
    ui::window::Window,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

fn pump(milliseconds: u64) {
    let end = Instant::now() + Duration::from_millis(milliseconds);
    let mut message = MSG::default();
    while Instant::now() < end {
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// A key as if from a real keyboard: without HoldTheAlt's mark.
fn real_key(key: VIRTUAL_KEY, up: bool) {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let ki = KEYBDINPUT { wVk: key, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    unsafe { SendInput(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }], size_of::<INPUT>() as i32) };
    pump(60);
}

fn text(edit: HWND) -> String {
    let mut buffer = [0u16; 512];
    let (size, at) = (WPARAM(buffer.len()), LPARAM(buffer.as_mut_ptr() as isize));
    let length = unsafe { SendMessageW(edit, WM_GETTEXT, Some(size), Some(at)) }.0;
    String::from_utf16_lossy(&buffer[..length as usize])
}

fn type_text(typed: &str, wanted: &str) {
    assert!(keys::type_edit(&Edit::between(typed, wanted)));
    pump(150);
}

#[test]
fn types_while_the_shortcut_is_held() {
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(45));
        eprintln!("the typing test is stuck");
        std::process::exit(1);
    });
    let window = Window::new().unwrap();
    let edit = unsafe {
        // Without a system menu: tapping Alt would open it, and Windows would wait there for a choice.
        let style = WS_POPUP | WS_BORDER | WS_VISIBLE;
        CreateWindowExW(WS_EX_TOPMOST, w!("EDIT"), w!(""), style, 50, 50, 500, 200, None, None, None, None).unwrap()
    };
    let _ = unsafe { SetForegroundWindow(edit) };
    pump(300);
    assert_eq!(unsafe { GetForegroundWindow() }, edit, "the text box needs the focus for this test");
    keyboard::set_shortcut(Shortcut::LeftAlt);
    keyboard::watch(window.0, |e| panic!("{e}"));
    pump(300);

    // Alt repeats while it is held, as on a real keyboard.
    real_key(VK_LMENU, false);
    keyboard::take_keys();
    pump(50);
    assert!(!keys::modifier_held(), "apps must believe Alt is up");
    type_text("", "And so my ");
    real_key(VK_LMENU, false);
    assert!(!keys::modifier_held(), "a repeat must stay hidden");
    type_text("And so my ", "And so my друзья, é€");
    assert_eq!(text(edit), "And so my друзья, é€");
    type_text("And so my друзья, é€", "And so my friends.");
    assert_eq!(text(edit), "And so my friends.");
    real_key(VK_LMENU, true);

    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(caret::read()));
    pump(1500);
    let (place, context) = receive.try_recv().expect("reading the caret took too long");
    assert_eq!((place, context.before_caret.as_str()), (Place::Writable, "And so my friends."));

    // Afterwards Alt belongs to other apps again.
    real_key(VK_LMENU, false);
    assert!(keys::modifier_held());
    real_key(VK_LMENU, true);
    assert!(!keys::modifier_held());

    // The clipboard comes back in every format, after a paste.
    clipboard::set_text(window.0, "the user's own").unwrap();
    let saved = clipboard::save(window.0).unwrap();
    clipboard::set_text(window.0, " Pasted.").unwrap();
    assert!(keys::paste());
    pump(200);
    assert_eq!(text(edit), "And so my friends. Pasted.");
    clipboard::restore(window.0, &saved).unwrap();
    assert!(keys::paste());
    pump(200);
    assert_eq!(text(edit), "And so my friends. Pasted.the user's own");
}
