//! Sending keys and asking which are held.
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Marks the keys we send, so our own hook ignores them.
pub(crate) const OURS: usize = 0x554E_4454;
/// A key code no keyboard has and no app reacts to.
const NO_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

pub(crate) fn is_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key.into()) < 0 }
}

/// While one of these is held, Ctrl+V would arrive as another shortcut. Ctrl+Win+V opens Windows' sound panel.
pub fn modifier_held() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| is_down(k.0))
}

/// Windows opens Start when Win is released with nothing pressed in between, and apps open their menus after Alt.
/// This counts as something.
pub fn keep_menus_closed() {
    send(&[(NO_KEY, false), (NO_KEY, true)]);
}

/// Presses Ctrl+V. False if Windows refused.
pub fn paste() -> bool {
    send(&[(VK_CONTROL, false), (VK_V, false), (VK_V, true), (VK_CONTROL, true)])
}

fn send(keys: &[(VIRTUAL_KEY, bool)]) -> bool {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(key, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: OURS,
                },
            },
        })
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}
