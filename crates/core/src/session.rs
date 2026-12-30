//! What happens to a dictation: when it starts, when it is dropped and where its text may go.
use crate::text::{joining, spacing};

/// Shorter presses are accidental.
const SHORTEST_SECONDS: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Recording,
    Transcribing,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Put this text at the caret.
    Paste(String),
    /// The user moved on while we were transcribing. Only offer the text from the menu.
    Keep,
    /// Nothing was heard, or the dictation was cancelled.
    Nothing,
}

struct Pasted {
    revision: u64,
    window: isize,
    text: String,
}

/// `window` identifies the window that had focus when the dictation began.
pub struct Session {
    state: State,
    id: u64,
    revision: u64,
    started_at_revision: u64,
    window: isize,
    previous: Option<Pasted>,
    last: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            state: State::Idle,
            id: 0,
            revision: 0,
            started_at_revision: 0,
            window: 0,
            previous: None,
            last: None,
        }
    }
}

impl Session {
    pub fn state(&self) -> State {
        self.state
    }

    pub fn last_transcript(&self) -> Option<&str> {
        self.last.as_deref()
    }

    /// Whether listening should begin.
    pub fn press(&mut self, window: isize) -> bool {
        if self.state != State::Idle {
            return false;
        }
        self.state = State::Recording;
        self.id += 1;
        self.window = window;
        self.started_at_revision = self.revision;
        true
    }

    /// The id to hand back with the transcript, or `None` when there is nothing to transcribe.
    pub fn release(&mut self, seconds: f32) -> Option<u64> {
        if self.state != State::Recording {
            return None;
        }
        if seconds < SHORTEST_SECONDS {
            self.state = State::Idle;
            return None;
        }
        self.state = State::Transcribing;
        Some(self.id)
    }

    /// Whether a recording was dropped.
    pub fn cancel(&mut self) -> bool {
        self.input();
        let recording = self.state == State::Recording;
        if recording {
            self.state = State::Idle;
        }
        recording
    }

    /// The user typed or clicked.
    pub fn input(&mut self) {
        self.revision += 1;
        self.previous = None;
    }

    /// Stop joining the next dictation to the previous one.
    pub fn forget_previous(&mut self) {
        self.previous = None;
    }

    /// Whether the caret should still be where it was when the dictation began.
    pub fn undisturbed(&self, window: isize) -> bool {
        self.state != State::Idle && self.revision == self.started_at_revision && self.window == window
    }

    /// `text` with the space and capital that suit what is before it.
    pub fn fit(&self, text: &str, before_caret: &str) -> String {
        match &self.previous {
            Some(p) if p.revision == self.revision && p.window == self.window => joining::join(&p.text, text),
            _ => spacing::after(before_caret, text),
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn transcript(&mut self, id: u64, text: &str, window: isize, before_caret: &str) -> Outcome {
        if self.state != State::Transcribing || id != self.id {
            return Outcome::Nothing;
        }
        self.state = State::Idle;
        let text = text.trim();
        if text.is_empty() {
            return Outcome::Nothing;
        }
        self.last = Some(text.into());
        if self.revision != self.started_at_revision || window != self.window {
            return Outcome::Keep;
        }
        let text = self.fit(text, before_caret);
        self.previous = Some(Pasted { revision: self.revision, window, text: text.clone() });
        Outcome::Paste(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictate(s: &mut Session, window: isize, text: &str) -> Outcome {
        assert!(s.press(window));
        let id = s.release(1.0).unwrap();
        s.transcript(id, text, window, "")
    }

    #[test]
    fn back_to_back_dictations_join() {
        let mut s = Session::default();
        assert_eq!(dictate(&mut s, 1, "Hello."), Outcome::Paste("Hello.".into()));
        s.press(1);
        assert_eq!((s.fit("how", ""), s.undisturbed(1), s.undisturbed(2)), (" How".into(), true, false));
        s.release(0.0);
        assert_eq!(dictate(&mut s, 1, "how are you"), Outcome::Paste(" How are you".into()));
        s.input();
        assert_eq!(dictate(&mut s, 1, "again"), Outcome::Paste("again".into()));
        assert_eq!(dictate(&mut s, 2, "elsewhere"), Outcome::Paste("elsewhere".into()));
    }

    #[test]
    fn moving_on_keeps_the_text_for_the_menu() {
        let mut s = Session::default();
        s.press(1);
        let id = s.release(1.0).unwrap();
        s.input();
        assert_eq!(s.transcript(id, "late", 1, ""), Outcome::Keep);
        assert_eq!(s.last_transcript(), Some("late"));
        s.press(1);
        let id = s.release(1.0).unwrap();
        assert_eq!(s.transcript(id, "other window", 2, ""), Outcome::Keep);
    }

    #[test]
    fn short_cancelled_and_stale() {
        let mut s = Session::default();
        s.press(1);
        assert_eq!(s.release(0.1), None);
        assert_eq!(s.state(), State::Idle);
        s.press(1);
        assert!(s.cancel());
        assert_eq!(s.release(1.0), None);
        s.press(1);
        let id = s.release(1.0).unwrap();
        assert!(!s.press(1), "one dictation at a time");
        assert_eq!(s.transcript(id - 1, "stale", 1, ""), Outcome::Nothing);
        assert_eq!(s.transcript(id, "  ", 1, ""), Outcome::Nothing);
        assert_eq!(s.state(), State::Idle);
    }
}
