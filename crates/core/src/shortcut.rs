//! Hold-to-talk and double-tap detection from raw key events. Key codes are Windows virtual keys.
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Every key a shortcut can be made of.
pub const SHORTCUT_KEYS: [u32; 5] = [L_CTRL, R_CTRL, L_ALT, L_WIN, R_WIN];

/// Let go within this many milliseconds, it was a tap. No longer than any [`Shortcut::hold`] that is not zero, so a
/// tap never starts listening by itself.
const TAP_MS: u32 = 200;
/// The second tap of a double tap begins within this many milliseconds of the first one's end.
pub const BETWEEN_TAPS_MS: u32 = 350;

const L_CTRL: u32 = 0xA2;
const R_CTRL: u32 = 0xA3;
const L_ALT: u32 = 0xA4;
const L_WIN: u32 = 0x5B;
const R_WIN: u32 = 0x5C;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shortcut {
    /// Only the left one: on many keyboards the right one is AltGr, which types characters.
    #[default]
    LeftAlt,
    CtrlWin,
    RightCtrl,
}

impl Shortcut {
    pub const ALL: [Shortcut; 3] = [Shortcut::LeftAlt, Shortcut::CtrlWin, Shortcut::RightCtrl];

    pub fn label(self) -> &'static str {
        match self {
            Shortcut::LeftAlt => "Left Alt",
            Shortcut::CtrlWin => "Ctrl + Win",
            Shortcut::RightCtrl => "Right Ctrl",
        }
    }

    /// How long it must be held before listening starts. Alt alone also begins Alt+Tab, and a tap opens menus.
    pub fn hold(self) -> Duration {
        match self {
            Shortcut::LeftAlt => Duration::from_millis(200),
            Shortcut::CtrlWin | Shortcut::RightCtrl => Duration::ZERO,
        }
    }

    pub fn uses(self, key: u32) -> bool {
        match self {
            Shortcut::LeftAlt => key == L_ALT,
            Shortcut::CtrlWin => matches!(key, L_CTRL | R_CTRL | L_WIN | R_WIN),
            Shortcut::RightCtrl => key == R_CTRL,
        }
    }

    fn held(self, down: &[u32]) -> bool {
        let any = |keys: [u32; 2]| keys.iter().any(|k| down.contains(k));
        match self {
            Shortcut::LeftAlt => down.contains(&L_ALT),
            Shortcut::CtrlWin => any([L_CTRL, R_CTRL]) && any([L_WIN, R_WIN]),
            Shortcut::RightCtrl => down.contains(&R_CTRL),
        }
    }
}

/// Which of the preferred languages left Alt and this key switch to: 1, 2 and 3 above the letters.
pub fn language_slot(key: u32) -> Option<usize> {
    matches!(key, 0x31..=0x33).then(|| key as usize - 0x31)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    /// The shortcut is held on its own: start listening.
    Press,
    Release,
    /// Released for the second time in a row after only a tap: listen without holding. Comes instead of `Release`.
    DoubleTap,
    /// Another key joined in, so this was a different shortcut such as Ctrl+Win+Left.
    Cancel,
    /// Left Alt and a number, see [`language_slot`]. Other apps must not see the number.
    Language,
    /// Ordinary typing.
    Input,
}

pub struct Detector {
    shortcut: Shortcut,
    down: Vec<u32>,
    active: bool,
    pressed_at: u32,
    /// When the last tap ended, if nothing was pressed since.
    tapped_at: Option<u32>,
    /// The shortcut was pressed again soon after a tap.
    second: bool,
    /// How many languages there are to switch between.
    pub languages: usize,
}

impl Detector {
    pub fn new(shortcut: Shortcut) -> Detector {
        Detector {
            shortcut,
            down: Vec::new(),
            active: false,
            pressed_at: 0,
            tapped_at: None,
            second: false,
            languages: 0,
        }
    }

    /// Forgets keys whose release was never seen, e.g. because the screen was locked with Win+L.
    pub fn retain_down(&mut self, is_down: impl Fn(u32) -> bool) {
        self.down.retain(|&k| is_down(k));
    }

    pub fn is_down(&self, key: u32) -> bool {
        self.down.contains(&key)
    }

    /// `at` is Windows' clock in milliseconds, which starts again at zero every 49 days.
    pub fn key(&mut self, key: u32, pressed: bool, at: u32) -> Option<KeyEvent> {
        if !pressed {
            self.down.retain(|&k| k != key);
            if self.active && !self.shortcut.held(&self.down) {
                self.active = false;
                let tap = at.wrapping_sub(self.pressed_at) < TAP_MS;
                if tap && self.second {
                    return Some(KeyEvent::DoubleTap);
                }
                self.tapped_at = tap.then_some(at);
                return Some(KeyEvent::Release);
            }
            return None;
        }
        let others = |&k: &u32| k == L_ALT || k == key;
        if self.languages > 1
            && language_slot(key).is_some_and(|slot| slot < self.languages)
            && self.down.contains(&L_ALT)
            && self.down.iter().all(others)
        {
            if !self.down.contains(&key) {
                self.down.push(key);
            }
            self.active = false;
            self.tapped_at = None;
            return Some(KeyEvent::Language);
        }
        if self.down.contains(&key) {
            // Auto-repeat of a shortcut key means nothing; of a letter, it is still typing.
            return (!self.shortcut.uses(key) && !self.active).then_some(KeyEvent::Input);
        }
        self.down.push(key);
        if !self.shortcut.uses(key) {
            self.tapped_at = None;
            let was_active = std::mem::take(&mut self.active);
            return Some(if was_active { KeyEvent::Cancel } else { KeyEvent::Input });
        }
        if !self.active && self.shortcut.held(&self.down) && self.down.iter().all(|&k| self.shortcut.uses(k)) {
            self.active = true;
            self.pressed_at = at;
            self.second = self.tapped_at.take().is_some_and(|t| at.wrapping_sub(t) < BETWEEN_TAPS_MS);
            return Some(KeyEvent::Press);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyEvent::*;

    fn run(shortcut: Shortcut, keys: &[(u32, bool)]) -> Vec<KeyEvent> {
        let mut d = Detector::new(shortcut);
        // Slow enough that nothing is a tap.
        keys.iter().zip(1..).filter_map(|(&(k, p), i)| d.key(k, p, i * 1000)).collect()
    }

    /// Like `run`, with the time of each key.
    fn timed(shortcut: Shortcut, keys: &[(u32, bool, u32)]) -> Vec<KeyEvent> {
        let mut d = Detector::new(shortcut);
        keys.iter().filter_map(|&(k, p, at)| d.key(k, p, at)).collect()
    }

    #[test]
    fn double_tap() {
        for (shortcut, key) in [(Shortcut::LeftAlt, L_ALT), (Shortcut::RightCtrl, R_CTRL)] {
            let taps = |times: &[u32]| {
                let keys: Vec<_> = times.iter().enumerate().map(|(i, &at)| (key, i % 2 == 0, at)).collect();
                timed(shortcut, &keys)
            };
            assert_eq!(taps(&[0, 80, 200, 280]), [Press, Release, Press, DoubleTap]);
            assert_eq!(taps(&[0, 80, 200, 280, 400, 480]), [Press, Release, Press, DoubleTap, Press, Release]);
            assert_eq!(taps(&[0, 80, 600, 680]), [Press, Release, Press, Release], "too far apart");
            assert_eq!(taps(&[0, 80, 200, 900]), [Press, Release, Press, Release], "tap, then hold");
            assert_eq!(taps(&[0, 900, 1000, 1080]), [Press, Release, Press, Release], "hold, then tap");
            let wraps = u32::MAX - 100;
            assert_eq!(taps(&[wraps, wraps + 80, 99, 179]), [Press, Release, Press, DoubleTap]);
        }
        let keys = [(L_CTRL, true, 0), (L_WIN, true, 20), (L_WIN, false, 90), (L_CTRL, false, 110)];
        let again = keys.map(|(k, p, at)| (k, p, at + 250));
        assert_eq!(timed(Shortcut::CtrlWin, &[keys, again].concat()), [Press, Release, Press, DoubleTap]);
    }

    #[test]
    fn another_key_spoils_a_double_tap() {
        const TAB: u32 = 0x09;
        let tap = [(L_ALT, true, 0), (L_ALT, false, 80)];
        let between = [(TAB, true, 100), (TAB, false, 120), (L_ALT, true, 200), (L_ALT, false, 280)];
        assert_eq!(timed(Shortcut::LeftAlt, &[&tap[..], &between].concat()), [Press, Release, Input, Press, Release]);
        let switch = [(L_ALT, true, 200), (TAB, true, 240), (TAB, false, 260), (L_ALT, false, 280)];
        assert_eq!(timed(Shortcut::LeftAlt, &[&tap[..], &switch].concat()), [Press, Release, Press, Cancel]);
    }

    #[test]
    fn a_tap_never_starts_listening_by_itself() {
        for shortcut in Shortcut::ALL {
            let hold = shortcut.hold().as_millis() as u32;
            assert!(hold == 0 || TAP_MS <= hold);
        }
    }

    #[test]
    fn either_order_and_auto_repeat() {
        for (a, b) in [(L_CTRL, L_WIN), (R_WIN, R_CTRL)] {
            let keys = [(a, true), (a, true), (b, true), (b, true), (a, false), (b, false)];
            assert_eq!(run(Shortcut::CtrlWin, &keys), [Press, Release]);
        }
    }

    #[test]
    fn another_key_cancels_once() {
        let keys = [(L_CTRL, true), (L_WIN, true), (0x25, true), (0x25, false), (L_WIN, false), (L_CTRL, false)];
        assert_eq!(run(Shortcut::CtrlWin, &keys), [Press, Cancel]);
    }

    #[test]
    fn does_not_start_while_another_key_is_held() {
        assert_eq!(run(Shortcut::CtrlWin, &[(0x10, true), (L_CTRL, true), (L_WIN, true)]), [Input]);
    }

    #[test]
    fn left_alt_leaves_other_shortcuts_alone() {
        const TAB: u32 = 0x09;
        const R_ALT: u32 = 0xA5;
        let run = |keys: &[(u32, bool)]| run(Shortcut::LeftAlt, keys);
        assert_eq!(run(&[(L_ALT, true), (L_ALT, true), (L_ALT, false)]), [Press, Release]);
        assert_eq!(
            run(&[(L_ALT, true), (TAB, true), (TAB, false), (TAB, true), (L_ALT, false)]),
            [Press, Cancel, Input]
        );
        assert_eq!(run(&[(L_CTRL, true), (R_ALT, true), (R_ALT, false), (L_CTRL, false)]), [Input, Input], "AltGr");
        assert_eq!(run(&[(L_CTRL, true), (L_ALT, true)]), [Input], "Ctrl+Alt");
    }

    #[test]
    fn alt_and_a_number_switch_language() {
        const TWO: u32 = 0x32;
        let run = |shortcut, languages, keys: &[(u32, bool)]| {
            let mut d = Detector::new(shortcut);
            d.languages = languages;
            keys.iter().zip(1..).filter_map(|(&(k, p), i)| d.key(k, p, i * 1000)).collect::<Vec<_>>()
        };
        let keys = [(L_ALT, true), (TWO, true), (TWO, true), (TWO, false), (L_ALT, false)];
        assert_eq!(run(Shortcut::LeftAlt, 2, &keys), [Press, Language, Language]);
        assert_eq!(run(Shortcut::RightCtrl, 2, &keys), [Input, Language, Language]);
        assert_eq!(run(Shortcut::LeftAlt, 1, &keys), [Press, Cancel, Input], "nothing to switch to");
        let three = keys.map(|(k, p)| (if k == TWO { 0x33 } else { k }, p));
        assert_eq!(run(Shortcut::LeftAlt, 2, &three), [Press, Cancel, Input], "no third language");
        assert_eq!(run(Shortcut::LeftAlt, 3, &[(TWO, true)]), [Input]);
        let more = [(L_CTRL, true), (L_ALT, true), (TWO, true)];
        assert_eq!(run(Shortcut::LeftAlt, 3, &more), [Input, Input], "Ctrl+Alt+2");
    }

    #[test]
    fn left_ctrl_is_ordinary_for_right_ctrl() {
        let keys = [(L_CTRL, true), (L_CTRL, false), (R_CTRL, true), (R_CTRL, false)];
        assert_eq!(run(Shortcut::RightCtrl, &keys), [Input, Press, Release]);
    }

    #[test]
    fn a_missed_release_does_not_block_the_shortcut() {
        let mut d = Detector::new(Shortcut::CtrlWin);
        d.key(0x4C, true, 0);
        d.retain_down(|_| false);
        d.key(L_CTRL, true, 0);
        assert_eq!(d.key(L_WIN, true, 0), Some(Press));
    }
}
