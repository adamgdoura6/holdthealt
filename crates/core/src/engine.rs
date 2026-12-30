//! Speech recognition with tinyasr.
use std::path::Path;

use tinyasr::{Models, Transcription, Word};

pub const SAMPLE_RATE: usize = tinyasr::SAMPLE_RATE as usize;
/// Wider than tinyasr's default of 4: dictations are short, so accuracy is worth the time.
pub const DEFAULT_BEAM: usize = 16;

/// What is on screen where the text will land. It nudges recognition towards the names used there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Context {
    pub title: String,
    pub before_caret: String,
}

pub struct Engine {
    pub(crate) models: Models,
    beam: usize,
}

impl Engine {
    pub fn load(model: &Path, vad: &Path, threads: usize, beam: usize) -> Result<Engine, String> {
        let mut models =
            Models::load_file(model, vad).map_err(|e| format!("{e} ({}, {})", model.display(), vad.display()))?;
        models.set_threads(threads.max(1));
        Ok(Engine { models, beam })
    }

    pub fn languages(&self) -> Vec<String> {
        self.models.langs().into_iter().map(String::from).collect()
    }

    /// Recognizes a finished recording of 16 kHz mono samples.
    pub fn transcribe(
        &self,
        samples: &[f32],
        language: &str,
        context: &Context,
        vocabulary: &[String],
    ) -> Result<String, String> {
        if samples.is_empty() {
            return Ok(String::new());
        }
        let mut pass = Transcription::new(&self.models, language, self.beam)?;
        let names = vocabulary.join("\n");
        pass.set_context(&context.sources(&names), 0.0);
        // Voice detection needs a little silence around a very short utterance, and a trailing
        // pause lets the last sentence end with a full stop.
        pass.push(&[0.0; SAMPLE_RATE * 3 / 10]);
        pass.push(samples);
        pass.push(&[0.0; SAMPLE_RATE * 6 / 10]);
        pass.finish();
        let mut text = String::new();
        for words in pass {
            append(&mut text, &words);
        }
        if text.trim_end_matches('.').ends_with(thai_or_lao) {
            text.truncate(text.trim_end_matches('.').len());
        }
        Ok(text)
    }
}

impl Context {
    /// What to listen for, with how much each part counts.
    pub(crate) fn sources<'a>(&'a self, names: &'a str) -> [(&'a str, f32); 3] {
        [(&self.title, 2.0), (names, 1.3), (&self.before_caret, 1.0)]
    }
}

/// `join` marks words written without a space before them, such as Chinese characters.
pub(crate) fn append(to: &mut String, words: &[Word]) {
    for word in words {
        // A line break in a terminal would run the command, so a dictation is always one line.
        let text = word.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            continue;
        }
        if !to.is_empty() && !word.join {
            to.push(' ');
        }
        to.push_str(&text);
        // tinyasr closes every sentence with a Latin full stop, even after another script's own.
        let end = to.trim_end_matches('.').len();
        if to[..end].ends_with(['。', '？', '！', '؟', '۔', '։', '।', '॥', '။', '៕']) {
            to.truncate(end);
        }
    }
}

/// These scripts end sentences with a space, not a full stop.
fn thai_or_lao(c: char) -> bool {
    matches!(c, '\u{E00}'..='\u{EFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, join: bool) -> Word {
        Word { text: text.into(), start: 0.0, end: 0.0, join }
    }

    #[test]
    fn words_become_one_line() {
        let words = [word("Hello\n", false), word("", false), word("there", false), word(".", true)];
        let mut text = String::new();
        append(&mut text, &words);
        assert_eq!(text, "Hello there.");
    }

    #[test]
    fn one_full_stop_is_enough() {
        for (words, want) in [
            (vec![word("です。", false), word(".", true), word("はい。.", true)], "です。はい。"),
            (vec![word("है।", false), word("...", true)], "है।"),
            (vec![word("Wait", false), word("...", true)], "Wait..."),
        ] {
            let mut text = String::new();
            append(&mut text, &words);
            assert_eq!(text, want);
        }
    }
}
