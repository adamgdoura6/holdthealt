//! The window the capsule is drawn in: above everything, clicks pass through, never takes focus.
use undertone_core::capsule::{CENTRE_ABOVE_TASKBAR, Capsule, Frame};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

pub struct Indicator {
    window: HWND,
    canvas: Option<Canvas>,
    shown: bool,
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    frame: Frame,
    scaling: f32,
    position: POINT,
}

impl Indicator {
    pub fn new() -> Result<Indicator> {
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: w!("UndertoneIndicator"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.lpszClassName,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(class.hInstance),
                None,
            )?;
            Ok(Indicator { window, canvas: None, shown: false })
        }
    }

    /// Moves to the screen the user is working on. Call before the capsule opens.
    pub fn place(&mut self) -> Result<()> {
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(monitor, &mut info).ok()?;
            let (mut dpi, mut same) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same)?;
            let scaling = dpi as f32 / 96.0;
            if self.canvas.as_ref().is_none_or(|c| c.scaling != scaling) {
                self.canvas = Some(Canvas::new(scaling)?);
            }
            if let Some(canvas) = &mut self.canvas {
                // The work area ends where the taskbar begins, or at the screen's edge if it is hidden.
                let area = info.rcWork;
                let (width, height) = (canvas.frame.width as i32, canvas.frame.height as i32);
                canvas.position = POINT {
                    x: (area.left + area.right - width) / 2,
                    y: area.bottom - (CENTRE_ABOVE_TASKBAR * scaling) as i32 - height / 2,
                };
            }
            Ok(())
        }
    }

    pub fn draw(&mut self, capsule: &Capsule) {
        let Some(canvas) = &mut self.canvas else { return };
        if !capsule.visible() {
            if self.shown {
                self.shown = false;
                let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
            }
            return;
        }
        canvas.frame.draw(capsule, canvas.scaling);
        unsafe {
            let _ = GdiFlush();
            // SAFETY: the bitmap was made with exactly the frame's size at 4 bytes per pixel.
            std::ptr::copy_nonoverlapping(canvas.frame.pixels.as_ptr(), canvas.bits, canvas.frame.pixels.len());
            let size = SIZE { cx: canvas.frame.width as i32, cy: canvas.frame.height as i32 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&canvas.position),
                Some(&size),
                Some(canvas.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            if !self.shown {
                self.shown = true;
                let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            }
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

impl Canvas {
    fn new(scaling: f32) -> Result<Canvas> {
        let frame = Frame::new(scaling);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let (bitmap, bits) = match bitmap(frame.width, frame.height) {
                Ok(made) => made,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bitmap.into());
            Ok(Canvas { dc, bitmap, old, bits, frame, scaling, position: POINT::default() })
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// A 32-bit bitmap, rows from the top, and its pixels.
pub(super) fn bitmap(width: usize, height: usize) -> Result<(HBITMAP, *mut u8)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
    Ok((bitmap, bits as *mut u8))
}
