//! Puts the capsule, and the words above it, on the screen the user is working on.
use holdthealt_core::capsule::{CENTRE_ABOVE_TASKBAR, Capsule, Frame};
use windows::{
    Win32::{
        Foundation::POINT,
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::GetForegroundWindow},
    },
    core::Result,
};

use super::{surface::Surface, words::Words};

pub struct Indicator {
    surface: Surface,
    words: Words,
    frame: Frame,
    scaling: f32,
    centre: POINT,
}

impl Indicator {
    pub fn new() -> Result<Indicator> {
        let (surface, words) = (Surface::new()?, Words::new()?);
        Ok(Indicator { surface, words, frame: Frame::new(1.0), scaling: 1.0, centre: POINT::default() })
    }

    /// Call before the capsule opens.
    pub fn place(&mut self) -> Result<()> {
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(monitor, &mut info).ok()?;
            let (mut dpi, mut same) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same)?;
            self.scaling = dpi as f32 / 96.0;
            self.frame = Frame::new(self.scaling);
            // The work area ends where the taskbar begins, or at the screen's edge if it is hidden.
            let area = info.rcWork;
            self.centre = POINT {
                x: (area.left + area.right) / 2,
                y: area.bottom - (CENTRE_ABOVE_TASKBAR * self.scaling) as i32,
            };
            Ok(())
        }
    }

    pub fn draw(&mut self, capsule: &Capsule) {
        if !capsule.visible() {
            return self.surface.hide();
        }
        self.frame.draw(capsule, self.scaling);
        let (width, height) = (self.frame.width, self.frame.height);
        let Ok((_, pixels)) = self.surface.picture(width, height) else { return };
        pixels.copy_from_slice(&self.frame.pixels);
        self.surface.show(self.centre.x - width as i32 / 2, self.centre.y - height as i32 / 2);
    }

    /// Shows `text` above the capsule; empty text hides it.
    pub fn say(&mut self, text: &str) -> Result<()> {
        self.words.show(text, self.centre, self.scaling)
    }
}
