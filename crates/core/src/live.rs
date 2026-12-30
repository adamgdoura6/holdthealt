//! Words while the user is still speaking.
use tinyasr::{Event, Options, Session, Word};

use crate::engine::{Context, Engine, append};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveText {
    /// Everything heard so far, for showing on screen.
    pub all: String,
    /// Without the newest word and the punctuation after it, which are guesses that usually change.
    /// This is what gets typed into the user's document.
    pub steady: String,
}

pub struct Live<'m> {
    session: Session<'m>,
    done: String,
    text: LiveText,
}

impl<'m> Live<'m> {
    pub fn new(engine: &'m Engine, language: &str, context: &Context, vocabulary: &[String]) -> Result<Self, String> {
        let options = Options { low_cpu: true, ..Default::default() };
        let mut session = Session::new(&engine.models, language, options)?;
        let names = vocabulary.join("\n");
        session.set_context(&context.sources(&names), 0.0);
        Ok(Live { session, done: String::new(), text: LiveText::default() })
    }

    /// The new text, if these samples changed it.
    pub fn push(&mut self, samples: &[f32]) -> Option<LiveText> {
        let mut text = self.text.clone();
        for event in self.session.push(samples) {
            match event {
                Event::Commit(words) => {
                    append(&mut self.done, &words);
                    text = LiveText { all: self.done.clone(), steady: self.done.clone() };
                }
                Event::Partial { mut open, tail } => {
                    open.extend(tail);
                    text = shown(&self.done, &open);
                }
                Event::Replace(_) | Event::Eou { .. } => {}
            }
        }
        (text != self.text).then(|| {
            self.text = text.clone();
            text
        })
    }
}

fn shown(done: &str, open: &[Word]) -> LiveText {
    let mut all = done.to_string();
    append(&mut all, open);
    let mut steady = done.to_string();
    let settled = &open[..open.len().saturating_sub(1)];
    if !settled.is_empty() {
        append(&mut steady, settled);
        steady.truncate(
            steady
                .trim_end_matches([
                    '.', '…', '!', '?', ',', ':', ';', '。', '，', '？', '！', '、', '،', '؟', '۔', '।', ' ',
                ])
                .len(),
        );
    }
    LiveText { all, steady }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_back_the_guess() {
        let words = |s: &str| {
            s.split(' ').map(|w| Word { text: w.into(), start: 0.0, end: 0.0, join: false }).collect::<Vec<_>>()
        };
        let text = shown("So.", &words("Ask not what you are."));
        assert_eq!(text, LiveText { all: "So. Ask not what you are.".into(), steady: "So. Ask not what you".into() });
        assert_eq!(shown("So.", &words("Ask")).steady, "So.");
        assert_eq!(shown("", &[]), LiveText::default());
    }
}
