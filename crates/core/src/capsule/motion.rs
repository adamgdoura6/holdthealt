//! What the capsule looks like at each moment. Times in seconds.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hidden,
    Listening,
    Transcribing,
}

/// How fast level and state changes settle, per second.
const SETTLE: f32 = 14.0;

pub struct Capsule {
    mode: Mode,
    still: bool,
    time: f32,
    /// Since it began to open or close.
    since: f32,
    level: f32,
    working: f32,
}

/// Everything the painter needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub time: f32,
    pub scale: f32,
    pub open: f32,
    pub level: f32,
    pub working: f32,
    pub line_alpha: f32,
    pub highlight: Option<f32>,
}

impl Capsule {
    /// `still`: the user has turned animations off in Windows.
    pub fn new(still: bool) -> Capsule {
        Capsule { mode: Mode::Hidden, still, time: 0.0, since: f32::MAX, level: 0.0, working: 0.0 }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if (mode == Mode::Hidden) != (self.mode == Mode::Hidden) {
            self.since = 0.0;
        }
        if self.mode == Mode::Hidden && mode != Mode::Hidden {
            self.level = 0.0;
            self.working = if mode == Mode::Transcribing { 1.0 } else { 0.0 };
        }
        self.mode = mode;
    }

    pub fn advance(&mut self, seconds: f32, level: f32) {
        self.time += seconds;
        self.since += seconds;
        let settle = 1.0 - (-SETTLE * seconds).exp();
        let heard = if self.mode == Mode::Listening { level } else { 0.0 };
        self.level += (heard - self.level) * settle;
        // While closing, keep the width it had.
        if self.mode != Mode::Hidden {
            let working = if self.mode == Mode::Transcribing { 1.0 } else { 0.0 };
            self.working = if self.still { working } else { self.working + (working - self.working) * settle };
        }
    }

    pub fn visible(&self) -> bool {
        self.mode != Mode::Hidden || (!self.still && self.since < 0.42)
    }

    pub(super) fn pose(&self) -> Pose {
        let ease = |v: f32| 1.0 - (1.0 - v.clamp(0.0, 1.0)).powi(3);
        let closing = self.mode == Mode::Hidden;
        let (scale, open) = match (self.still, closing) {
            (true, closing) => (if closing { 0.0 } else { 1.0 }, 1.0),
            (false, false) => (ease(self.since / 0.125), ease((self.since - 0.05) / 0.3)),
            (false, true) => (1.0 - ((self.since - 0.245) / 0.175).clamp(0.0, 1.0), 1.0 - ease(self.since / 0.315)),
        };
        let heard = 0.5 + 0.5 * (self.level * 6.0).clamp(0.0, 1.0);
        Pose {
            time: self.time,
            scale,
            open,
            // With animations off the line stays straight and only its brightness answers the voice.
            level: if self.still { 0.0 } else { self.level },
            working: self.working,
            line_alpha: if closing { 1.0 } else { heard * (1.0 - 0.5 * self.working) },
            highlight: (self.working > 0.05 && !closing)
                .then(|| if self.still { 0.0 } else { (self.time * 4.2).sin() }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Capsule, seconds: f32, level: f32) {
        for _ in 0..(seconds * 60.0).round() as usize {
            c.advance(1.0 / 60.0, level);
        }
    }

    #[test]
    fn opens_listens_works_and_closes() {
        let mut c = Capsule::new(false);
        assert!(!c.visible());
        c.set_mode(Mode::Listening);
        assert_eq!(c.pose().scale, 0.0);
        run(&mut c, 0.5, 1.0);
        let p = c.pose();
        assert_eq!((p.scale, p.open), (1.0, 1.0));
        assert!(p.level > 0.99 && p.line_alpha > 0.99 && p.highlight.is_none());
        run(&mut c, 0.5, 0.0);
        assert!((c.pose().line_alpha - 0.5).abs() < 0.02, "dims in silence");
        c.set_mode(Mode::Transcribing);
        run(&mut c, 0.5, 1.0);
        assert!(c.pose().level < 0.01 && c.pose().highlight.is_some());
        c.set_mode(Mode::Hidden);
        assert!(c.visible());
        run(&mut c, 0.45, 0.0);
        assert!(!c.visible());
    }

    #[test]
    fn stays_still_when_asked() {
        let mut c = Capsule::new(true);
        c.set_mode(Mode::Listening);
        assert_eq!((c.pose().scale, c.pose().open), (1.0, 1.0));
        run(&mut c, 0.3, 1.0);
        assert_eq!(c.pose().level, 0.0);
        c.set_mode(Mode::Hidden);
        assert!(!c.visible());
    }
}
