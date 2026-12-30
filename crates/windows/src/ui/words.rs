//! One line of live words above the capsule. When it gets too long, the oldest words slide off to the left.
use holdthealt_core::capsule::bubble;
use windows::{
    Win32::{
        Foundation::{COLORREF, POINT, RECT, SIZE},
        Graphics::Gdi::*,
    },
    core::{Result, w},
};

use super::surface::Surface;

// Units at 100% display scaling.
const WIDEST: f32 = 460.0;
const HEIGHT: f32 = 30.0;
const PADDING: f32 = 15.0;
const LETTERS: f32 = 15.0;
/// From the capsule's centre up to the bottom of the words.
const ABOVE: f32 = 21.0;

pub(super) struct Words(Surface);

impl Words {
    pub fn new() -> Result<Words> {
        Surface::new().map(Words)
    }

    pub fn show(&mut self, text: &str, capsule: POINT, scaling: f32) -> Result<()> {
        if text.is_empty() {
            self.0.hide();
            return Ok(());
        }
        let size = |units: f32| (units * scaling).round() as i32;
        let mut letters: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let font = CreateFontW(
                -size(LETTERS),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0).into(),
                w!("Segoe UI"),
            );
            let drawn = self.draw(font, &mut letters, size);
            let _ = DeleteObject(font.into());
            let (width, height) = drawn?;
            let (_, pixels) = self.0.picture(width as usize, height as usize)?;
            bubble(pixels, width as usize, height as usize, scaling);
            self.0.show(capsule.x - width / 2, capsule.y - size(ABOVE) - height);
        }
        Ok(())
    }

    /// Draws white on black and returns the size.
    fn draw(&mut self, font: HFONT, letters: &mut [u16], size: impl Fn(f32) -> i32) -> Result<(i32, i32)> {
        unsafe {
            let screen = CreateCompatibleDC(None);
            let old = SelectObject(screen, font.into());
            let mut extent = SIZE::default();
            let measured = GetTextExtentPoint32W(screen, letters, &mut extent).ok();
            SelectObject(screen, old);
            let _ = DeleteDC(screen);
            measured?;

            let width = (extent.cx + 2 * size(PADDING)).min(size(WIDEST));
            let height = size(HEIGHT);
            let (dc, pixels) = self.0.picture(width as usize, height as usize)?;
            pixels.fill(0);
            let old = SelectObject(dc, font.into());
            SetTextColor(dc, COLORREF(0xFFFFFF));
            SetBkMode(dc, TRANSPARENT);
            let mut inside = RECT { left: size(PADDING), top: 0, right: width - size(PADDING), bottom: height };
            // Right-aligned, so the newest words are the ones that fit.
            DrawTextW(dc, letters, &mut inside, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
            Ok((width, height))
        }
    }
}
