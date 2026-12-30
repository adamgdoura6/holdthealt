//! The recording indicator: a slim black capsule holding a line that bends with the voice.
mod motion;
mod paint;

pub use motion::{Capsule, Mode};
pub use paint::{Frame, bubble, icon};

/// Room for the open capsule and its edge, in units at 100% display scaling.
pub const WIDTH: f32 = 112.0;
pub const HEIGHT: f32 = 30.0;
/// From the capsule's centre down to the top edge of the taskbar.
pub const CENTRE_ABOVE_TASKBAR: f32 = 26.0;

/// Microphone loudness (RMS of samples in -1..1) as 0..1, on a scale that matches hearing.
pub fn level(rms: f32) -> f32 {
    const QUIET_DB: f32 = -52.0;
    const LOUD_DB: f32 = -16.0;
    ((20.0 * rms.max(1e-6).log10() - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0.0, 1.0)
}
