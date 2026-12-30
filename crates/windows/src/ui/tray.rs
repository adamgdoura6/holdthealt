//! The icon beside the clock and its menu.
use holdthealt_core::capsule::icon;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        Graphics::Gdi::{CreateBitmap, DeleteObject},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, Result},
};

use super::{surface::bitmap, window::WM_TRAY};

/// Short enough for a small laptop screen.
const ROWS: usize = 24;

pub enum Item<T> {
    Action {
        label: String,
        checked: bool,
        enabled: bool,
        value: T,
    },
    Submenu {
        label: String,
        items: Vec<Item<T>>,
    },
    /// A long list, shown in columns so that all of it is in view.
    Columns {
        label: String,
        items: Vec<Item<T>>,
    },
    Separator,
}

impl<T> Item<T> {
    pub fn action(label: impl Into<String>, value: T) -> Item<T> {
        Item::Action { label: label.into(), checked: false, enabled: true, value }
    }

    pub fn choice(label: impl Into<String>, checked: bool, value: T) -> Item<T> {
        Item::Action { label: label.into(), checked, enabled: true, value }
    }
}

pub struct Tray {
    window: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(window: HWND) -> Result<Tray> {
        let tray = Tray { window, icon: make_icon()? };
        tray.show();
        Ok(tray)
    }

    /// Also puts the icon back after Explorer restarts.
    pub fn show(&self) {
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icon;
        copy(&mut data.szTip, "HoldTheAlt");
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    pub fn notify(&self, message: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_NONE | NIIF_NOSOUND;
        copy(&mut data.szInfoTitle, "HoldTheAlt");
        copy(&mut data.szInfo, message);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.window, uID: 1, ..Default::default() }
    }

    /// Opens the menu at the pointer and waits for a choice.
    pub fn menu<T: Clone>(&self, items: &[Item<T>]) -> Result<Option<T>> {
        let mut values = Vec::new();
        unsafe {
            let menu = build(items, &mut values, usize::MAX)?;
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // Without focus the menu would stay open after a click elsewhere.
            let _ = SetForegroundWindow(self.window);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                at.x,
                at.y,
                None,
                self.window,
                None,
            );
            let _ = PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu); // and its submenus
            Ok((chosen.0 as usize).checked_sub(1).and_then(|i| values.get(i).cloned()))
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// Each action's id is its place in `values`, plus one.
fn build<T: Clone>(items: &[Item<T>], values: &mut Vec<T>, rows: usize) -> Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for (i, item) in items.iter().enumerate() {
            match item {
                Item::Action { label, checked, enabled, value } => {
                    values.push(value.clone());
                    let mut flags = MF_STRING;
                    if i > 0 && i % rows == 0 {
                        flags |= MF_MENUBARBREAK;
                    }
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    AppendMenuW(menu, flags, values.len(), &escaped(label))?;
                }
                Item::Submenu { label, items } | Item::Columns { label, items } => {
                    let rows = if matches!(item, Item::Columns { .. }) { ROWS } else { usize::MAX };
                    let inner = build(items, values, rows)?;
                    AppendMenuW(menu, MF_POPUP, inner.0 as usize, &escaped(label))?;
                }
                Item::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?,
            }
        }
        Ok(menu)
    }
}

/// `&` would underline the next letter.
fn escaped(label: &str) -> HSTRING {
    HSTRING::from(label.replace('&', "&&"))
}

/// Copies as much as fits, always leaving the end marker.
fn copy(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    for (slot, unit) in to[..room].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

fn make_icon() -> Result<HICON> {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
        let pixels = icon(size);
        let (color, bits) = bitmap(size, size)?;
        // SAFETY: both are size x size pixels of 4 bytes.
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits, pixels.len());
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let made =
            CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() });
        let _ = DeleteObject(mask.into());
        let _ = DeleteObject(color.into());
        made
    }
}
