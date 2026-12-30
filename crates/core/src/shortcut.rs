//! Hold-to-talk detection from raw key events. Key codes are Windows virtual keys.
use serde::{Deserialize, Serialize};

const L_CTRL: u32 = 0xA2;
const R_CTRL: u32 = 0xA3;
const L_WIN: u32 = 0x5B;
const R_WIN: u32 = 0x5C;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shortcut {
    #[default]
    CtrlWin,
    RightCtrl,
}

impl Shortcut {
    pub const ALL: [Shortcut; 2] = [Shortcut::CtrlWin, Shortcut::RightCtrl];

    pub fn label(self) -> &'static str {
        match self {
            Shortcut::CtrlWin => "Ctrl + Win",
            Shortcut::RightCtrl => "Right Ctrl",
        }
    }

    fn uses(self, key: u32) -> bool {
        match self {
            Shortcut::CtrlWin => matches!(key, L_CTRL | R_CTRL | L_WIN | R_WIN),
            Shortcut::RightCtrl => key == R_CTRL,
        }
    }

    fn held(self, down: &[u32]) -> bool {
        let any = |keys: [u32; 2]| keys.iter().any(|k| down.contains(k));
        match self {
            Shortcut::CtrlWin => any([L_CTRL, R_CTRL]) && any([L_WIN, R_WIN]),
            Shortcut::RightCtrl => down.contains(&R_CTRL),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    /// The shortcut is held on its own: start listening.
    Press,
    Release,
    /// Another key joined in, so this was a different shortcut such as Ctrl+Win+Left.
    Cancel,
    /// Ordinary typing.
    Input,
}

pub struct Detector {
    shortcut: Shortcut,
    down: Vec<u32>,
    active: bool,
}

impl Detector {
    pub fn new(shortcut: Shortcut) -> Detector {
        Detector { shortcut, down: Vec::new(), active: false }
    }

    /// Forgets keys whose release was never seen, e.g. because the screen was locked with Win+L.
    pub fn retain_down(&mut self, is_down: impl Fn(u32) -> bool) {
        self.down.retain(|&k| is_down(k));
    }

    pub fn key(&mut self, key: u32, pressed: bool) -> Option<KeyEvent> {
        if !pressed {
            self.down.retain(|&k| k != key);
            if self.active && !self.shortcut.held(&self.down) {
                self.active = false;
                return Some(KeyEvent::Release);
            }
            return None;
        }
        if self.down.contains(&key) {
            // Auto-repeat of a shortcut key means nothing; of a letter, it is still typing.
            return (!self.shortcut.uses(key) && !self.active).then_some(KeyEvent::Input);
        }
        self.down.push(key);
        if !self.shortcut.uses(key) {
            let was_active = std::mem::take(&mut self.active);
            return Some(if was_active { KeyEvent::Cancel } else { KeyEvent::Input });
        }
        if !self.active && self.shortcut.held(&self.down) && self.down.iter().all(|&k| self.shortcut.uses(k)) {
            self.active = true;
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
        keys.iter().filter_map(|&(k, p)| d.key(k, p)).collect()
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
    fn left_ctrl_is_ordinary_for_right_ctrl() {
        let keys = [(L_CTRL, true), (L_CTRL, false), (R_CTRL, true), (R_CTRL, false)];
        assert_eq!(run(Shortcut::RightCtrl, &keys), [Input, Press, Release]);
    }

    #[test]
    fn a_missed_release_does_not_block_the_shortcut() {
        let mut d = Detector::new(Shortcut::CtrlWin);
        d.key(0x4C, true);
        d.retain_down(|_| false);
        d.key(L_CTRL, true);
        assert_eq!(d.key(L_WIN, true), Some(Press));
    }
}
