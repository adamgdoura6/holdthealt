//! Sending keys and asking which are held.
use holdthealt_core::text::edit::Edit;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Marks the keys we send, so our own hook ignores them.
pub(crate) const OURS: usize = 0x4841_4C54;
/// A key code no keyboard has and no app reacts to.
const NO_KEY: u16 = 0xE8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub(crate) code: u16,
    /// Tells e.g. the arrow keys from those on the number pad.
    pub(crate) extended: bool,
}

impl Key {
    pub(crate) fn pack(self) -> isize {
        self.code as isize | (self.extended as isize) << 16
    }

    pub(crate) fn unpack(value: isize) -> Option<Key> {
        (value != 0).then_some(Key { code: value as u16, extended: value >> 16 != 0 })
    }
}

pub(crate) fn is_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key.into()) < 0 }
}

/// While one of these is held, Ctrl+V would arrive as another shortcut. Ctrl+Win+V opens Windows' sound panel.
pub fn modifier_held() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| is_down(k.0))
}

/// Windows opens Start when Win is released with nothing pressed in between, and apps open their menus after Alt.
/// The extra key counts as something.
pub(crate) fn let_go(keys: &[u16]) {
    let mut inputs = vec![press(modifier(NO_KEY), false), press(modifier(NO_KEY), true)];
    inputs.extend(keys.iter().map(|&k| press(modifier(k), true)));
    send(&inputs);
}

pub(crate) fn hold(keys: &[u16]) {
    send(&keys.iter().map(|&k| press(modifier(k), false)).collect::<Vec<_>>());
}

pub(crate) fn release(keys: &[u16]) {
    send(&keys.iter().map(|&k| press(modifier(k), true)).collect::<Vec<_>>());
}

pub(crate) fn tap(key: Key) {
    send(&[press(key, false), press(key, true)]);
}

/// Presses Ctrl+V. False if Windows refused.
pub fn paste() -> bool {
    let (control, v) = (modifier(VK_CONTROL.0), modifier(VK_V.0));
    send(&[press(control, false), press(v, false), press(v, true), press(control, true)])
}

/// Deletes and types at the caret, whatever the keyboard layout. False if Windows refused.
pub fn type_edit(edit: &Edit) -> bool {
    let back = modifier(VK_BACK.0);
    let mut inputs = Vec::with_capacity(2 * (edit.erase + edit.insert.len()));
    for _ in 0..edit.erase {
        inputs.extend([press(back, false), press(back, true)]);
    }
    for unit in edit.insert.encode_utf16() {
        inputs.extend([input(0, unit, KEYEVENTF_UNICODE), input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
    }
    send(&inputs)
}

fn modifier(code: u16) -> Key {
    Key { code, extended: [VK_RCONTROL, VK_LWIN, VK_RWIN].contains(&VIRTUAL_KEY(code)) }
}

fn press(key: Key, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if key.extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    input(key.code, unsafe { MapVirtualKeyW(key.code.into(), MAPVK_VK_TO_VSC) } as u16, flags)
}

fn input(code: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let key = KEYBDINPUT { wVk: VIRTUAL_KEY(code), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OURS };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: key } }
}

fn send(inputs: &[INPUT]) -> bool {
    inputs.is_empty() || unsafe { SendInput(inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}
