//! What both settings windows have in common: a title bar, and a place in the middle of the screen.
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, Result, w},
};

/// A hidden window whose inside is `width` x `height` at 100% scale, on the screen with the pointer.
pub fn window(class: PCWSTR, procedure: WNDPROC, background: HBRUSH, width: i32, height: i32) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: instance.into(),
            hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: background,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&class); // fails harmlessly the second time
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut screen);
        let area = screen.rcWork;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let window = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.lpszClassName,
            w!("HoldTheAlt"),
            style,
            area.left,
            area.top,
            width,
            height,
            None,
            None,
            Some(class.hInstance),
            None,
        )?;
        let dpi = GetDpiForWindow(window);
        let mut outer = RECT { right: scaled(width, dpi), bottom: scaled(height, dpi), ..Default::default() };
        AdjustWindowRectExForDpi(&mut outer, style, false, WS_EX_CONTROLPARENT, dpi)?;
        let width = (outer.right - outer.left).min(area.right - area.left);
        let height = (outer.bottom - outer.top).min(area.bottom - area.top);
        let x = area.left + (area.right - area.left - width) / 2;
        let y = area.top + (area.bottom - area.top - height) / 2;
        SetWindowPos(window, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE)?;
        Ok(window)
    }
}

pub fn scaled(size: i32, dpi: u32) -> i32 {
    size * dpi as i32 / 96
}

pub fn bring_to_front(window: HWND) {
    unsafe {
        let _ = ShowWindow(window, if IsIconic(window).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(window);
    }
}

/// For `WM_DPICHANGED`: takes the size Windows suggests and returns the new scale.
///
/// # Safety
/// The parameters must be those of the message.
pub unsafe fn moved_to_other_scale(window: HWND, wparam: usize, lparam: isize) -> u32 {
    unsafe {
        let to = &*(lparam as *const RECT);
        let (width, height) = (to.right - to.left, to.bottom - to.top);
        let _ = SetWindowPos(window, None, to.left, to.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    (wparam & 0xFFFF) as u32
}
