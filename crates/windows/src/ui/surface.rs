//! A see-through window that is only a picture: above everything, clicks pass through, never takes focus.
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Result, w},
};

pub(super) struct Surface {
    window: HWND,
    picture: Option<Picture>,
    shown: bool,
}

struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: usize,
    height: usize,
}

impl Surface {
    pub fn new() -> Result<Surface> {
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: w!("HoldTheAltSurface"),
                ..Default::default()
            };
            RegisterClassW(&class); // fails harmlessly the second time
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
            Ok(Surface { window, picture: None, shown: false })
        }
    }

    /// The picture to draw into, premultiplied BGRA rows from the top, with a device context for GDI.
    pub fn picture(&mut self, width: usize, height: usize) -> Result<(HDC, &mut [u8])> {
        if self.picture.as_ref().is_none_or(|p| (p.width, p.height) != (width, height)) {
            self.picture = Some(Picture::new(width, height)?);
        }
        let picture = self.picture.as_mut().expect("just made");
        unsafe {
            let _ = GdiFlush();
            // SAFETY: the bitmap has this many pixels of 4 bytes, and `self` stays borrowed meanwhile.
            Ok((picture.dc, std::slice::from_raw_parts_mut(picture.bits, width * height * 4)))
        }
    }

    pub fn show(&mut self, x: i32, y: i32) {
        let Some(picture) = &self.picture else { return };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: picture.width as i32, cy: picture.height as i32 }),
                Some(picture.dc),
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

    pub fn hide(&mut self) {
        if std::mem::take(&mut self.shown) {
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

impl Picture {
    fn new(width: usize, height: usize) -> Result<Picture> {
        let (bitmap, bits) = bitmap(width, height)?;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            Ok(Picture { dc, bitmap, old, bits, width, height })
        }
    }
}

impl Drop for Picture {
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
